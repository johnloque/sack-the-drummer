//! Tambourine / shaker hybrid: a stochastic particle model (after Perry Cook's
//! PhISEM). A hit pours energy into the instrument (swelling over the hand's
//! gesture), the energy decays, and random collisions happen at a rate
//! proportional to it. Each collision feeds two voices that `Jangle` crossfades:
//! "sand" (noise gated by the micro-impacts, shaped towards 4 and 10 kHz) for
//! the shaker, and pairs of slightly detuned jingle resonators struck at random
//! plus a high sizzle for the tambourine. `Rattle-Rust` ring-modulates the
//! result at a frequency that jumps on collisions and drifts, then clips it.

use std::f32::consts::TAU;

use super::{asym_tanh, BandPass, HighPass, Noise, Resonator, Variation};

// ---- Energy and collisions -----------------------------------------------------------

/// Energy decay time constant mapped by `Decay` (shaker shake ~25 ms, tambourine
/// ring ~110 ms on the references).
const DECAY_S: (f32, f32) = (0.015, 0.5);
/// The gesture: energy swells over this time, shaker (Jangle 0) to tambourine.
const SWELL_S: (f32, f32) = (0.030, 0.001);
/// Collisions per second at full energy: countless grains of sand, a few dozen jingles.
const RATE_HZ: (f32, f32) = (20_000.0, 4_000.0);

// ---- Shaker: sand --------------------------------------------------------------------

/// Each impact opens the noise for about a ms; dense enough that the grains fuse
/// into a smooth hiss, as on the reference (~2.2 dB of 1 ms envelope roughness).
const SAND_IMPACT_TAU_S: f32 = 0.001;
/// (Hz, Q, gain): the reference shaker rises from 1 kHz to a peak at 10-13 kHz.
const SAND_FORMANTS: [(f32, f32, f32); 2] = [(4_500.0, 1.5, 0.3), (10_500.0, 1.4, 1.0)];
/// Keeps the formants' skirts out of the 1-2 kHz band (-26 dB at 1 kHz on the reference).
const SAND_HP_HZ: f32 = 2_500.0;
const SAND_LEVEL: f32 = 1.0;

// ---- Tambourine: jingles -------------------------------------------------------------

/// Jingle pairs (Hz of the first disc, gain); the second disc is `JINGLE_DETUNE`
/// higher, so each pair beats. A collision strikes one pair at random. The gains
/// follow the reference's slow rise from 2 kHz up to its 9-13 kHz top.
const JINGLES: [(f32, f32); 8] = [
    (3_300.0, 0.2),
    (4_500.0, 0.3),
    (5_800.0, 0.45),
    (7_100.0, 0.65),
    (8_600.0, 1.0),
    (10_100.0, 1.0),
    (11_800.0, 0.9),
    (13_700.0, 0.6),
];
const JINGLE_DETUNE: f32 = 1.03;
/// Each strike nudges the pair's tuning by up to this much: no two hits ring alike.
const JINGLE_JITTER: f32 = 0.02;
const JINGLE_TAU_S: (f32, f32) = (0.010, 0.060);
const JINGLE_LEVEL: f32 = 1.0;
/// Metal sizzle under the jingles: the sand's noise, high-passed.
const SIZZLE_HZ: f32 = 12_000.0;
const SIZZLE_Q: f32 = 0.7;
const SIZZLE_LEVEL: f32 = 0.5;
/// The frame and the discs' lower modes: the reference keeps the 1-2.5 kHz band
/// only ~24 dB under the top.
const CLANK_HZ: f32 = 1_800.0;
const CLANK_Q: f32 = 1.0;
const CLANK_LEVEL: f32 = 0.35;
/// Brings the struck jingles' peaks down to the shaker's.
const TAMB_GAIN: f32 = 0.35;

// ---- Rattle-Rust ---------------------------------------------------------------------

/// Ring-modulation carrier: jumps to a random frequency on some collisions (each
/// rusty cap is different) and drifts in between.
const RUST_HZ: (f32, f32) = (300.0, 1_800.0);
const RUST_JUMP_CHANCE: f32 = 0.05;
const RUST_DRIFT_HZ: f32 = 20.0;
const RUST_DRIFT: f32 = 0.3;
const RUST_CLIP_GAIN: f32 = 3.0;
const RUST_CLIP_BIAS: f32 = 0.3;

// ---- Humanized hits ------------------------------------------------------------------

/// `Variation`, unit deviation at full Randomness: the jingles shift by a few
/// cents, the decay by a few percent, and `tone` is how hard the hand shakes the
/// grains and discs into each other: the collision rate in octaves. The levels
/// are normalized to the rate, so a denser hit is smoother, not louder.
const VAR_PITCH_CENTS: f32 = 15.0;
const VAR_DECAY: f32 = 0.08;
const VAR_DENSITY_OCTAVES: f32 = 0.4;

const OUTPUT_GAIN: f32 = 1.5;
const CONTROL_PERIOD: u32 = 16;
const SILENCE: f32 = 1e-4;

#[derive(Debug)]
pub struct Tambourine {
    sample_rate: f32,
    impact_coef: f32,

    control_counter: u32,
    energy_coef: f32,
    swell_step: f32,
    collision_chance: f32,
    jingle_tau: f32,
    jingle_norm: f32,
    sand_norm: f32,

    /// Per-hit variation: jingle tuning, decay and collision rate factors.
    pitch_ratio: f32,
    decay_scale: f32,
    density: f32,

    active: bool,
    /// Energy when the hit came in, and the hit's own energy it swells up to.
    swell_from: f32,
    swell_to: f32,
    swell: f32,
    energy: f32,
    impact: f32,
    tail_level: f32,

    rust_phase: f32,
    rust_hz: f32,
    rust_drift: [f32; 2],
    rust_drift_a: f32,
    rust_drift_norm: f32,

    noise: Noise,
    rng: Noise,
    sand_hp: HighPass,
    sand: [BandPass; SAND_FORMANTS.len()],
    sizzle: BandPass,
    clank: BandPass,
    jingles: [[Resonator; 2]; JINGLES.len()],
}

impl Tambourine {
    pub fn new(sample_rate: f32) -> Self {
        let mut tambourine = Self {
            sample_rate,
            impact_coef: 0.0,
            control_counter: 0,
            energy_coef: 0.0,
            swell_step: 0.0,
            collision_chance: 0.0,
            jingle_tau: JINGLE_TAU_S.0,
            jingle_norm: 1.0,
            sand_norm: 1.0,
            pitch_ratio: 1.0,
            decay_scale: 1.0,
            density: 1.0,
            active: false,
            swell_from: 0.0,
            swell_to: 0.0,
            swell: 1.0,
            energy: 0.0,
            impact: 0.0,
            tail_level: 0.0,
            rust_phase: 0.0,
            rust_hz: RUST_HZ.0,
            rust_drift: [0.0; 2],
            rust_drift_a: 0.0,
            rust_drift_norm: 0.0,
            noise: Noise::new(0x7461_6d62),
            rng: Noise::new(0x6a6e_676c),
            sand_hp: HighPass::default(),
            sand: Default::default(),
            sizzle: BandPass::default(),
            clank: BandPass::default(),
            jingles: Default::default(),
        };
        tambourine.set_sample_rate(sample_rate);
        tambourine
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.impact_coef = decay_coef(SAND_IMPACT_TAU_S, sample_rate);
        self.sand_hp.set(SAND_HP_HZ, sample_rate);
        for (bp, &(hz, q, _)) in self.sand.iter_mut().zip(&SAND_FORMANTS) {
            bp.set(hz, q, sample_rate);
        }
        self.sizzle.set(SIZZLE_HZ, SIZZLE_Q, sample_rate);
        self.clank.set(CLANK_HZ, CLANK_Q, sample_rate);
        self.tune_jingles();
        self.rust_drift_a = 1.0 - (-TAU * RUST_DRIFT_HZ / sample_rate).exp();
        // Two one-poles (pole p = 1 - a) pass a fraction a^4 (1 + p^2) / (1 - p^2)^3
        // of the noise power; uniform noise has a variance of 1/3.
        let a = self.rust_drift_a;
        let p2 = (1.0 - a) * (1.0 - a);
        let power = a.powi(4) * (1.0 + p2) / (1.0 - p2).powi(3);
        self.rust_drift_norm = (3.0 / power).sqrt();
        self.control_counter = 0;
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.energy = 0.0;
        self.swell_from = 0.0;
        self.swell_to = 0.0;
        self.swell = 1.0;
        self.impact = 0.0;
        self.tail_level = 0.0;
        self.sand_hp.reset();
        self.sand.iter_mut().for_each(BandPass::reset);
        self.sizzle.reset();
        self.clank.reset();
        for pair in self.jingles.iter_mut() {
            pair.iter_mut().for_each(Resonator::reset);
        }
    }

    /// Tunes every jingle pair to `pitch_ratio` and `jingle_tau`, without clearing
    /// their state: the discs still ringing are retuned, not cut.
    fn tune_jingles(&mut self) {
        let (sr, tau) = (self.sample_rate, self.jingle_tau);
        for (pair, &(hz, _)) in self.jingles.iter_mut().zip(&JINGLES) {
            let hz = hz * self.pitch_ratio;
            pair[0].set(hz, tau, sr);
            pair[1].set(hz * JINGLE_DETUNE, tau, sr);
        }
    }

    /// A machine shake.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// A new shake: the energy swells from where it is up to the hit's.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        self.decay_scale = (1.0 + VAR_DECAY * variation.decay).max(0.5);
        self.density = (VAR_DENSITY_OCTAVES * variation.tone).exp2();
        let ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        if ratio != self.pitch_ratio {
            self.pitch_ratio = ratio;
            self.tune_jingles();
        }
        self.active = true;
        self.swell_from = self.energy;
        self.swell_to = velocity.max(self.energy);
        self.swell = 0.0;
        self.control_counter = 0;
    }

    /// Renders one sample. `decay`, `jangle` and `rust` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, jangle: f32, rust: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let sr = self.sample_rate;
        let j = jangle;
        if self.control_counter == 0 {
            let decay_s = exp_map(DECAY_S, decay) * self.decay_scale;
            self.energy_coef = decay_coef(decay_s, sr);
            self.swell_step = 1.0 / (exp_map(SWELL_S, j) * sr);
            let rate = exp_map(RATE_HZ, j) * self.density;
            self.collision_chance = rate / sr;
            // Impacts overlap rate * tau times on average, each of mean strength 0.65.
            self.sand_norm = 1.0 / (1.0 + 0.65 * rate * SAND_IMPACT_TAU_S);
            let tau = exp_map(JINGLE_TAU_S, decay) * self.decay_scale;
            // Strikes pile up in the ringing discs: two unit sines per strike, of
            // mean square strength ~0.46, decaying with `tau`, add up to a power
            // of about rate * tau / 4 at full energy.
            self.jingle_norm = 1.0 / (1.0 + 0.25 * rate * tau).sqrt();
            if tau != self.jingle_tau {
                self.jingle_tau = tau;
                self.tune_jingles();
            }
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        // ---- Energy: swell over the gesture, then decay --------------------------
        if self.swell < 1.0 {
            self.swell = (self.swell + self.swell_step).min(1.0);
            // Smoothstep: the hand accelerates then stops.
            let s = self.swell * self.swell * (3.0 - 2.0 * self.swell);
            self.energy = self.swell_from + (self.swell_to - self.swell_from) * s;
        } else {
            self.energy *= self.energy_coef;
        }

        // ---- Collisions ------------------------------------------------------------
        let mut strike = 0.0;
        let mut struck = None;
        if self.unit() < self.collision_chance * self.energy.min(1.0) {
            strike = self.energy * (0.3 + 0.7 * self.unit());
            struck = Some(((self.unit() * JINGLES.len() as f32) as usize).min(JINGLES.len() - 1));
        }

        // ---- Shaker: sand ------------------------------------------------------------
        let white = self.noise.next_sample();
        self.impact = self.impact * self.impact_coef + strike;
        let grit = white * self.impact * self.sand_norm;
        let fine = self.sand_hp.process(grit);
        let mut sand = 0.0;
        for (bp, &(_, _, gain)) in self.sand.iter_mut().zip(&SAND_FORMANTS) {
            sand += bp.process(fine) * gain;
        }

        // ---- Tambourine: jingles -----------------------------------------------------
        if let Some(k) = struck {
            if j > 0.0 {
                let jitter = 1.0 + JINGLE_JITTER * self.rng.next_sample();
                let hz = JINGLES[k].0 * self.pitch_ratio * jitter;
                self.jingles[k][0].set(hz, self.jingle_tau, sr);
                self.jingles[k][1].set(hz * JINGLE_DETUNE, self.jingle_tau, sr);
            }
        }
        let mut jingle = 0.0;
        for (k, pair) in self.jingles.iter_mut().enumerate() {
            let x = if struck == Some(k) {
                strike * JINGLES[k].1
            } else {
                0.0
            };
            jingle += pair[0].process(x) + pair[1].process(x);
        }
        let sizzle = self.sizzle.process(grit);
        let clank = self.clank.process(grit);

        // Equal-power crossfade, shaker to tambourine.
        let (tamb_gain, shaker_gain) = (j * TAU / 4.0).sin_cos();
        let out = sand * SAND_LEVEL * shaker_gain
            + (jingle * self.jingle_norm * JINGLE_LEVEL
                + sizzle * SIZZLE_LEVEL
                + clank * CLANK_LEVEL)
                * TAMB_GAIN
                * tamb_gain;

        // ---- Rattle-Rust -------------------------------------------------------------
        let out = if rust > 0.0 {
            self.rust(out, rust, struck.is_some())
        } else {
            out
        };

        let out = out * OUTPUT_GAIN;
        self.tail_level = out.abs().max(self.tail_level * 0.999);
        if self.swell >= 1.0 && self.energy < SILENCE && self.tail_level < SILENCE {
            self.active = false;
        }
        out
    }

    fn rust(&mut self, x: f32, rust: f32, collided: bool) -> f32 {
        if collided && self.unit() < RUST_JUMP_CHANCE {
            self.rust_hz = RUST_HZ.0 + (RUST_HZ.1 - RUST_HZ.0) * self.unit();
        }
        let lp = &mut self.rust_drift;
        lp[0] += self.rust_drift_a * (self.rng.next_sample() - lp[0]);
        lp[1] += self.rust_drift_a * (lp[0] - lp[1]);
        let drift = (lp[1] * self.rust_drift_norm).clamp(-2.0, 2.0) * RUST_DRIFT;
        self.rust_phase =
            (self.rust_phase + self.rust_hz * (1.0 + drift) / self.sample_rate).fract();
        let ring = x * (TAU * self.rust_phase).sin();
        let rusty = asym_tanh(ring, 1.0 + RUST_CLIP_GAIN * rust, RUST_CLIP_BIAS * rust);
        x + (rusty - x) * rust
    }

    /// Uniform random number in [0, 1).
    fn unit(&mut self) -> f32 {
        0.5 + 0.5 * self.rng.next_sample()
    }
}

/// Exponential knob mapping between `range.0` and `range.1`.
fn exp_map(range: (f32, f32), x: f32) -> f32 {
    range.0 * (range.1 / range.0).powf(x)
}

/// Per-sample multiplier for an exponential decay with time constant `tau_s`.
fn decay_coef(tau_s: f32, sample_rate: f32) -> f32 {
    (-1.0 / (tau_s * sample_rate)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(t: &mut Tambourine, n: usize, decay: f32, jangle: f32, rust: f32) -> Vec<f32> {
        (0..n).map(|_| t.next_sample(decay, jangle, rust)).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn silent_until_triggered() {
        let mut t = Tambourine::new(SR);
        assert!(render(&mut t, 512, 0.5, 0.5, 0.5).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(jangle, rust) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
            let mut t = Tambourine::new(SR);
            t.trigger(1.0);
            let out = render(&mut t, SR as usize, 1.0, jangle, rust);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            println!("jangle {jangle} rust {rust}: peak {peak:.2}");
            assert!(peak > 0.05 && peak <= 1.5);
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn goes_idle() {
        let mut t = Tambourine::new(SR);
        t.trigger(1.0);
        render(&mut t, 2 * SR as usize, 0.3, 1.0, 0.0);
        assert!(!t.active);
    }

    #[test]
    fn longer_decay_keeps_more_tail() {
        let tail = |decay: f32| {
            let mut t = Tambourine::new(SR);
            t.trigger(1.0);
            rms(&render(&mut t, SR as usize / 2, decay, 0.5, 0.0)[SR as usize / 5..])
        };
        assert!(tail(1.0) > 10.0 * tail(0.2));
    }

    #[test]
    fn shaker_swells_and_tambourine_strikes() {
        // Energy-weighted time of the first 50 ms: later for the shaker's gesture.
        let centroid = |jangle: f32| {
            let mut t = Tambourine::new(SR);
            t.trigger(1.0);
            let out = render(&mut t, (0.05 * SR) as usize, 0.3, jangle, 0.0);
            let e: f32 = out.iter().map(|s| s * s).sum();
            out.iter()
                .enumerate()
                .map(|(n, s)| n as f32 * s * s)
                .sum::<f32>()
                / e
        };
        assert!(centroid(0.0) > 1.5 * centroid(1.0));
    }

    #[test]
    fn collisions_are_grainy() {
        let mut t = Tambourine::new(SR);
        t.trigger(1.0);
        let out = render(&mut t, SR as usize / 10, 0.6, 0.0, 0.0);
        let m2 = out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32;
        let m4 = out.iter().map(|s| s.powi(4)).sum::<f32>() / out.len() as f32;
        assert!(m4 / (m2 * m2) > 4.0, "kurtosis {}", m4 / (m2 * m2));
    }

    fn kurtosis(x: &[f32]) -> f32 {
        let m2 = x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32;
        let m4 = x.iter().map(|s| s.powi(4)).sum::<f32>() / x.len() as f32;
        m4 / (m2 * m2)
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = Tambourine::new(SR);
        let mut varied = Tambourine::new(SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        let a = render(&mut plain, 4_800, 0.5, 0.5, 0.3);
        assert_eq!(a, render(&mut varied, 4_800, 0.5, 0.5, 0.3));
    }

    #[test]
    fn sparse_hits_are_grainier_not_quieter() {
        let hit = |tone: f32| {
            let mut t = Tambourine::new(SR);
            t.trigger_with(1.0, Variation { tone, ..Variation::NONE });
            render(&mut t, SR as usize / 10, 0.6, 0.0, 0.0)
        };
        let (sparse, dense) = (hit(-1.0), hit(1.0));
        let (ks, kd) = (kurtosis(&sparse), kurtosis(&dense));
        let db = 20.0 * (rms(&sparse) / rms(&dense)).log10();
        println!("kurtosis sparse {ks:.2} dense {kd:.2}, level {db:+.2} dB");
        assert!(ks > kd);
        assert!(db.abs() < 1.5);
    }

    #[test]
    fn variation_retunes_the_jingles() {
        let mut t = Tambourine::new(SR);
        t.trigger_with(1.0, Variation { pitch: 1.0, decay: 1.0, tone: 0.0 });
        render(&mut t, 1, 0.5, 1.0, 0.0);
        let cents = 1200.0 * t.pitch_ratio.log2();
        assert!((cents - VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        let tau = exp_map(JINGLE_TAU_S, 0.5);
        assert!((t.jingle_tau / tau - (1.0 + VAR_DECAY)).abs() < 1e-4);
        t.trigger(1.0);
        assert_eq!(t.pitch_ratio, 1.0);
    }

    #[test]
    fn rust_off_is_untouched() {
        let mut t = Tambourine::new(SR);
        t.trigger(1.0);
        render(&mut t, SR as usize / 2, 0.5, 0.5, 0.0);
        assert_eq!(t.rust_phase, 0.0);
    }
}
