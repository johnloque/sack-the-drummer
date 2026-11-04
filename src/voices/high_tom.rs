//! High Tom: the tom core tuned on a rack tom, plus `Dislocate`: a hard-synced
//! triangle running at a non-integer multiple of the fundamental. It restarts on
//! every cycle of the fundamental, so the pitch stays the tom's while the sync
//! ratio sweeps down with the hit and makes the overtones scream.

use super::tom::{decay_coef, exp_map, triangle, Tom, Tuning};
use super::Variation;

pub(super) const TUNING: Tuning = Tuning {
    pitch_hz: 170.0,
    // ~2.3 Hz of beating, heard on the reference as a slow swell around 400 ms.
    head2_ratio: 1.0135,
    head2_gain: 0.35,
    modes: [(1.55, 0.8, 0.12), (2.43, 0.6, 0.35), (3.38, 0.6, 0.25)],
    decay_s: (0.06, 1.2),
    stick_tock_hz: 2_200.0,
    stick_level: 0.12,
    // Shell push centred a little under the note, so the thump stays low.
    shell_hz: 150.0,
    shell_level: 8.0,
    skin_level: 1.0,
    slap_hz: 1_200.0,
    slap_level: 0.35,
    air_level: 0.12,
    drive: 1.5,
    seed: 0x6874_6f6d,
};

/// Sync ratio mapped by `Dislocate` (the internal clock runs this many times
/// faster than the fundamental).
const SYNC_RATIO: (f32, f32) = (1.5, 7.0);
/// The ratio starts this much higher and sweeps down to its setting.
const SYNC_SWEEP: f32 = 1.0;
const SYNC_SWEEP_TAU_S: f32 = 0.050;
const SYNC_LEVEL: f32 = 0.7;
/// The clean tom fades this much under the synced one at full Dislocate.
const DRY_DUCK: f32 = 0.5;

const OUTPUT_GAIN: f32 = 0.6;

#[derive(Debug)]
pub struct HighTom {
    tom: Tom,
    sample_rate: f32,
    sweep_coef: f32,
    sweep_env: f32,
    /// Phase of the synced triangle, and its previous sample: the output is one
    /// sample late so the PolyBLEP can correct both sides of a restart.
    sync_phase: f32,
    sync_prev: f32,
}

impl HighTom {
    pub fn new(sample_rate: f32) -> Self {
        let mut tom = Self {
            tom: Tom::new(TUNING, sample_rate),
            sample_rate,
            sweep_coef: 0.0,
            sweep_env: 0.0,
            sync_phase: 0.0,
            sync_prev: 0.0,
        };
        tom.set_sample_rate(sample_rate);
        tom
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.tom.set_sample_rate(sample_rate);
        self.sweep_coef = decay_coef(SYNC_SWEEP_TAU_S, sample_rate);
    }

    pub fn reset(&mut self) {
        self.tom.reset();
        self.sync_phase = 0.0;
        self.sync_prev = 0.0;
    }

    /// A machine hit.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// A humanized hit.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        if !self.tom.is_active() {
            self.sync_phase = 0.0;
            self.sync_prev = 0.0;
        }
        self.tom.trigger_with(velocity, variation);
        self.sweep_env = 1.0;
    }

    /// Renders one sample. `decay`, `tension` and `dislocate` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, tension: f32, dislocate: f32) -> f32 {
        if !self.tom.is_active() {
            return 0.0;
        }
        let hit = self.tom.next_hit(decay, tension, 1.0, 1.0);

        let ratio = exp_map(SYNC_RATIO, dislocate) * (1.0 + SYNC_SWEEP * self.sweep_env);
        self.sweep_env *= self.sweep_coef;
        let sync = self.synced_triangle(hit.inc * ratio, hit.wrapped, hit.phase / hit.inc);

        let d = dislocate;
        let out = hit.tonal * (1.0 - DRY_DUCK * d) + sync * hit.amp * SYNC_LEVEL * d + hit.attack;
        out * OUTPUT_GAIN
    }

    /// Hard-synced triangle. On a restart, `since` is how long ago the
    /// fundamental wrapped, in samples (0..1); the step it causes is smoothed
    /// with a two-sample PolyBLEP, which is why the output is one sample late.
    fn synced_triangle(&mut self, inc: f32, wrapped: bool, since: f32) -> f32 {
        let current = if wrapped {
            let since = since.clamp(0.0, 1.0);
            // Where the triangle was when the fundamental wrapped, and the jump to 0.
            let before = triangle((self.sync_phase + inc * (1.0 - since)).fract());
            let step = -before;
            self.sync_phase = (inc * since).fract();
            self.sync_prev += 0.5 * step * since * since;
            triangle(self.sync_phase) - 0.5 * step * (1.0 - since) * (1.0 - since)
        } else {
            self.sync_phase = (self.sync_phase + inc).fract();
            triangle(self.sync_phase)
        };
        let out = self.sync_prev;
        self.sync_prev = current;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(tom: &mut HighTom, n: usize, decay: f32, tension: f32, dislocate: f32) -> Vec<f32> {
        (0..n)
            .map(|_| tom.next_sample(decay, tension, dislocate))
            .collect()
    }

    fn energy(x: &[f32]) -> f32 {
        x.iter().map(|s| s * s).sum()
    }

    #[test]
    fn silent_until_triggered() {
        let mut tom = HighTom::new(SR);
        assert!(render(&mut tom, 512, 0.5, 0.5, 0.5)
            .iter()
            .all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(tension, dislocate) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let mut tom = HighTom::new(SR);
            tom.trigger(1.0);
            let out = render(&mut tom, SR as usize, 1.0, tension, dislocate);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            println!("tension {tension} dislocate {dislocate}: peak {peak:.2}");
            assert!(peak > 0.1 && peak <= 1.5);
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn short_decay_goes_idle() {
        let mut tom = HighTom::new(SR);
        tom.trigger(1.0);
        render(&mut tom, SR as usize, 0.0, 0.5, 0.0);
        assert!(!tom.tom.is_active());
    }

    #[test]
    fn longer_decay_keeps_more_tail() {
        let tail = |decay: f32| {
            let mut tom = HighTom::new(SR);
            tom.trigger(1.0);
            energy(&render(&mut tom, SR as usize, decay, 0.5, 0.0)[SR as usize / 2..])
        };
        assert!(tail(1.0) > 10.0 * tail(0.4));
    }

    #[test]
    fn tension_drops_the_pitch() {
        // Instantaneous fundamental 5 ms into the hit, relative to the settled pitch.
        let bend = |tension: f32| {
            let mut tom = HighTom::new(SR);
            tom.trigger(1.0);
            let hits: Vec<f32> = (0..SR as usize / 2)
                .map(|_| tom.tom.next_hit(1.0, tension, 1.0, 1.0).inc)
                .collect();
            hits[240] / hits[hits.len() - 1]
        };
        assert!(bend(0.0) < 1.05, "slack {}", bend(0.0));
        assert!(bend(1.0) > 1.6, "tight {}", bend(1.0));
    }

    #[test]
    fn dislocate_adds_overtones_but_keeps_the_pitch() {
        let zero_crossings = |dislocate: f32| {
            let mut tom = HighTom::new(SR);
            tom.trigger(1.0);
            let out = render(&mut tom, SR as usize / 2, 1.0, 0.0, dislocate);
            out.windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count()
        };
        assert!(zero_crossings(1.0) > 3 * zero_crossings(0.0));
        // The note itself still repeats at the fundamental: the synced triangle
        // restarts on every cycle.
        let mut tom = HighTom::new(SR);
        tom.trigger(1.0);
        let out = render(&mut tom, SR as usize / 2, 1.0, 0.0, 1.0);
        let period = (SR / TUNING.pitch_hz) as usize;
        let tail = &out[SR as usize / 4..];
        let lagged: f32 = tail[period..].iter().zip(tail).map(|(a, b)| a * b).sum();
        assert!(lagged > 0.6 * energy(tail), "{lagged} vs {}", energy(tail));
    }

    /// RMS frequency (the spectrum's second moment): independent of the gain.
    fn brightness(x: &[f32]) -> f32 {
        let power: f32 = x.iter().map(|s| s * s).sum();
        let diff: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        SR / std::f32::consts::TAU * (diff / power).sqrt()
    }

    fn hit(velocity: f32) -> Vec<f32> {
        let mut tom = HighTom::new(SR);
        tom.trigger(velocity);
        render(&mut tom, SR as usize / 2, 0.4, 0.5, 0.0)
    }

    #[test]
    fn harder_hits_brighten_the_body() {
        // After the stick: the membrane modes, not the attack noise.
        let body = |velocity: f32| brightness(&hit(velocity)[(0.030 * SR) as usize..]);
        let [soft, normal, hard] = [0.25, 0.7, 1.0].map(body);
        println!("body: {soft:.0} < {normal:.0} < {hard:.0} Hz");
        assert!(soft < normal && normal < hard);
    }

    #[test]
    fn accent_stands_out_through_the_tanh() {
        // RMS over the first 100 ms: the peak depends on how attack and note line up.
        let level = |v: f32| energy(&hit(v)[..(0.1 * SR) as usize]).sqrt();
        let db = 20.0 * (level(1.0) / level(0.7)).log10();
        println!("accent +{db:.1} dB");
        assert!(db > 2.0);
    }
}
