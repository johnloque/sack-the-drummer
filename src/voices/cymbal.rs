//! Building blocks shared by the Crash and the Ride.

use std::f32::consts::TAU;

use super::Noise;

/// Damping time a hand grabbing the cymbal adds at 1 kHz. Skin damping is
/// viscous, so it grows with the plate's velocity, that is with frequency.
const SKIN_TAU_1K_S: f32 = 0.015;

/// Decay rate (1/s) the hand's skin adds to a mode at `hz`.
pub fn skin_damping(hz: f32) -> f32 {
    hz / (1_000.0 * SKIN_TAU_1K_S)
}

/// Number of oscillators in the FM ring.
pub const CLUSTER_SIZE: usize = 6;

/// Chaotic FM cluster: six inharmonic sines in a ring, each phase-modulated by
/// the previous one's last output (the first by the last). Past an index of ~2
/// the ring turns chaotic and gives a dense metallic spectrum without stable
/// lines. Each oscillator also drifts on its own slow noise, so no partial ever
/// settles into a note.
#[derive(Debug)]
pub struct FmCluster {
    incs: [f32; CLUSTER_SIZE],
    phases: [f32; CLUSTER_SIZE],
    outs: [f32; CLUSTER_SIZE],
    /// Two one-poles of drift noise per oscillator.
    drifts: [[f32; 2]; CLUSTER_SIZE],
    drift_a: f32,
    drift_norm: f32,
    noise: Noise,
}

impl FmCluster {
    pub fn new(seed: u32) -> Self {
        Self {
            incs: [0.0; CLUSTER_SIZE],
            phases: [0.0; CLUSTER_SIZE],
            outs: [0.0; CLUSTER_SIZE],
            drifts: [[0.0; 2]; CLUSTER_SIZE],
            drift_a: 0.0,
            drift_norm: 0.0,
            noise: Noise::new(seed),
        }
    }

    /// `drift_hz` is the bandwidth of the drift noise.
    pub fn set(&mut self, freqs_hz: [f32; CLUSTER_SIZE], drift_hz: f32, sample_rate: f32) {
        self.incs = freqs_hz.map(|f| f / sample_rate);
        self.drift_a = 1.0 - (-TAU * drift_hz / sample_rate).exp();
        // Two one-poles (pole p = 1 - a) pass a fraction a^4 (1 + p^2) / (1 - p^2)^3
        // of the noise power; uniform noise has a variance of 1/3.
        let a = self.drift_a;
        let p2 = (1.0 - a) * (1.0 - a);
        let power = a.powi(4) * (1.0 + p2) / (1.0 - p2).powi(3);
        self.drift_norm = (3.0 / power).sqrt();
    }

    pub fn reset(&mut self) {
        self.phases = [0.0; CLUSTER_SIZE];
        self.outs = [0.0; CLUSTER_SIZE];
    }

    /// One sample, roughly unit deviation. `index` is the FM index, `drift`
    /// the relative frequency deviation of each oscillator.
    pub fn next_sample(&mut self, index: f32, drift: f32) -> f32 {
        let prev = self.outs;
        let mut sum = 0.0;
        for k in 0..CLUSTER_SIZE {
            let lp = &mut self.drifts[k];
            lp[0] += self.drift_a * (self.noise.next_sample() - lp[0]);
            lp[1] += self.drift_a * (lp[0] - lp[1]);
            let wobble = drift * (lp[1] * self.drift_norm).clamp(-2.0, 2.0);
            let modulator = prev[(k + CLUSTER_SIZE - 1) % CLUSTER_SIZE];
            let out = (TAU * self.phases[k] + index * modulator).sin();
            self.outs[k] = out;
            sum += out;
            self.phases[k] = (self.phases[k] + self.incs[k] * (1.0 + wobble)).fract();
        }
        // Six roughly independent unit sines: deviation sqrt(6 / 2).
        sum / (CLUSTER_SIZE as f32 * 0.5).sqrt()
    }
}

/// Random micro-contacts (Poisson, random strength), each starting a tiny decay.
/// Used as an amplitude modulation normalized to its mean, so it mostly changes
/// the texture (grainy sizzle): the ceiling on pile-ups takes ~1 dB off a sparse grain.
#[derive(Debug)]
pub struct Grain {
    rate_hz: f32,
    tau_s: f32,
    chance: f32,
    coef: f32,
    level: f32,
    noise: Noise,
}

/// Soft ceiling: pile-ups of contacts would otherwise spike the peak.
const GRAIN_CEILING: f32 = 2.5;

impl Grain {
    pub fn new(rate_hz: f32, tau_s: f32, seed: u32) -> Self {
        Self {
            rate_hz,
            tau_s,
            chance: 0.0,
            coef: 0.0,
            level: 0.0,
            noise: Noise::new(seed),
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.chance = self.rate_hz / sample_rate;
        self.coef = (-1.0 / (self.tau_s * sample_rate)).exp();
    }

    /// Gain to apply to the signal: about 1 on average, `depth` in 0..1.
    pub fn next_gain(&mut self, depth: f32) -> f32 {
        // Mean of the crackle: rate * tau * mean strength (1/2).
        let mean = self.rate_hz * self.tau_s * 0.5;
        if 0.5 + 0.5 * self.noise.next_sample() < self.chance {
            self.level += 0.5 + 0.5 * self.noise.next_sample();
        }
        self.level *= self.coef;
        let crackle = GRAIN_CEILING * (self.level / mean / GRAIN_CEILING).tanh();
        1.0 - depth + depth * crackle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cluster_is_bounded_and_noisy() {
        let sr = 48_000.0;
        let mut cluster = FmCluster::new(1);
        cluster.set([331.0, 487.0, 709.0, 953.0, 1_279.0, 1_621.0], 8.0, sr);
        let out: Vec<f32> = (0..48_000)
            .map(|_| cluster.next_sample(3.0, 0.02))
            .collect();
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 3.5));
        let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
        assert!((0.7..1.3).contains(&rms), "rms {rms}");
    }

    #[test]
    fn grain_keeps_the_mean_level() {
        let mut grain = Grain::new(800.0, 0.0005, 7);
        grain.set_sample_rate(48_000.0);
        let mean = (0..480_000).map(|_| grain.next_gain(0.5)).sum::<f32>() / 480_000.0;
        assert!((mean - 1.0).abs() < 0.15, "mean {mean}");
    }
}
