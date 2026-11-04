//! Low Tom: the tom core tuned on a floor tom. `Tension` also focuses the low end
//! by damping the membrane modes; `Sub-Mutate` drives a sub-octave square and the
//! tom into an asymmetrical hard clipper; `Decay` also opens a small room.

use super::{blep_square, Variation};
use super::tom::{exp_map, Tom, Tuning};

const TUNING: Tuning = Tuning {
    pitch_hz: 114.0,
    head2_ratio: 1.013,
    head2_gain: 0.15,
    modes: [(1.93, 0.75, 0.13), (2.45, 0.3, 0.12), (3.05, 0.1, 0.15)],
    decay_s: (0.12, 1.8),
    stick_tock_hz: 1_600.0,
    stick_level: 0.08,
    shell_hz: 105.0,
    shell_level: 6.0,
    skin_level: 1.0,
    slap_hz: 1_200.0,
    slap_level: 0.7,
    air_level: 0.2,
    drive: 3.0,
    seed: 0x6c74_6f6d,
};

/// Mode gain = `FOCUS.0 - FOCUS.1 * tension`: 1 at the default tension, the
/// fundamental alone dominates near the top.
const FOCUS: (f32, f32) = (1.6, 1.2);

/// Sub-Mutate: the square sits an octave under the fundamental, follows its
/// pitch drop and envelope, and goes into the clipper with the tom.
const SUB_LEVEL: f32 = 1.0;
const CLIP_MAX_GAIN: f32 = 24.0;
const CLIP_MAX_BIAS: f32 = 0.3;
/// Two one-poles after the clipper keep the blocks, not the fizz.
const CLIP_LP_HZ: f32 = 1_200.0;
const CLIP_LEVEL: f32 = 0.4;
/// The clipped tom holds at full level then drops: the shorter ring makes it choke.
const CHOKE: f32 = 0.75;

/// Room: early reflections off the floor and walls, then two damped combs.
const ROOM_TAPS_S: [f32; 5] = [0.0073, 0.0119, 0.0171, 0.0237, 0.0313];
const ROOM_TAP_GAINS: [f32; 5] = [0.45, 0.38, 0.32, 0.26, 0.2];
const ROOM_COMBS_S: [f32; 2] = [0.0371, 0.0433];
const ROOM_COMB_MIX: f32 = 0.3;
const ROOM_DAMP_HZ: f32 = 3_000.0;
/// Reverb time (-60 dB) and wet level, both opened by `Decay`.
const ROOM_RT_S: (f32, f32) = (0.2, 0.9);
const ROOM_MIX: (f32, f32) = (0.05, 0.3);
/// Power of two, long enough for the longest comb at 192 kHz.
const ROOM_LEN: usize = 16_384;

const OUTPUT_GAIN: f32 = 1.05;
const CONTROL_PERIOD: u32 = 16;
const SILENCE: f32 = 1e-4;

#[derive(Debug)]
pub struct LowTom {
    tom: Tom,
    sample_rate: f32,
    clip_lp_a: f32,
    damp_a: f32,
    tap_delays: [usize; 5],
    comb_delays: [usize; 2],

    control_counter: u32,
    comb_feedback: [f32; 2],
    room_mix: f32,

    /// Counts the fundamental's cycles: the sub-octave square flips every cycle.
    odd_cycle: bool,
    clip_lp: [f32; 2],
    room: Box<[f32]>,
    combs: Box<[[f32; ROOM_LEN]; 2]>,
    comb_damp: [f32; 2],
    room_pos: usize,
    out_level: f32,
}

impl LowTom {
    pub fn new(sample_rate: f32) -> Self {
        let mut tom = Self {
            tom: Tom::new(TUNING, sample_rate),
            sample_rate,
            clip_lp_a: 0.0,
            damp_a: 0.0,
            tap_delays: [0; 5],
            comb_delays: [0; 2],
            control_counter: 0,
            comb_feedback: [0.0; 2],
            room_mix: 0.0,
            odd_cycle: false,
            clip_lp: [0.0; 2],
            room: vec![0.0; ROOM_LEN].into_boxed_slice(),
            combs: Box::new([[0.0; ROOM_LEN]; 2]),
            comb_damp: [0.0; 2],
            room_pos: 0,
            out_level: 0.0,
        };
        tom.set_sample_rate(sample_rate);
        tom
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.tom.set_sample_rate(sample_rate);
        self.clip_lp_a = one_pole(CLIP_LP_HZ, sample_rate);
        self.damp_a = one_pole(ROOM_DAMP_HZ, sample_rate);
        let samples = |s: f32| ((s * sample_rate) as usize).min(ROOM_LEN - 1);
        self.tap_delays = ROOM_TAPS_S.map(samples);
        self.comb_delays = ROOM_COMBS_S.map(samples);
        self.control_counter = 0;
    }

    pub fn reset(&mut self) {
        self.tom.reset();
        self.clip_lp = [0.0; 2];
        self.room.fill(0.0);
        for comb in self.combs.iter_mut() {
            comb.fill(0.0);
        }
        self.comb_damp = [0.0; 2];
        self.out_level = 0.0;
    }

    /// A machine hit.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// A humanized hit.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        if !self.tom.is_active() {
            self.odd_cycle = false;
        }
        self.tom.trigger_with(velocity, variation);
    }

    /// Renders one sample. `decay`, `tension` and `sub_mutate` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, tension: f32, sub_mutate: f32) -> f32 {
        if !self.tom.is_active() && self.out_level < SILENCE {
            return 0.0;
        }
        if self.control_counter == 0 {
            let rt = exp_map(ROOM_RT_S, decay);
            for (fb, &delay) in self.comb_feedback.iter_mut().zip(&self.comb_delays) {
                // -60 dB after `rt`: g = 10^(-3 * delay / rt)
                *fb = 10f32.powf(-3.0 * delay as f32 / (rt * self.sample_rate));
            }
            self.room_mix = ROOM_MIX.0 + (ROOM_MIX.1 - ROOM_MIX.0) * decay;
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        let s = sub_mutate;
        let mode_gain = FOCUS.0 - FOCUS.1 * tension;
        let hit = self
            .tom
            .next_hit(decay, tension, mode_gain, 1.0 - CHOKE * s);
        let mut dry = hit.tonal;

        // ---- Sub-Mutate --------------------------------------------------------
        if hit.wrapped {
            self.odd_cycle = !self.odd_cycle;
        }
        if s > 0.0 {
            let sub_phase = (hit.phase + if self.odd_cycle { 1.0 } else { 0.0 }) * 0.5;
            let sub = blep_square(sub_phase, hit.inc * 0.5) * hit.amp * SUB_LEVEL;
            let gain = 1.0 + s * s * CLIP_MAX_GAIN;
            let bias = s * CLIP_MAX_BIAS;
            let clipped = ((gain * (dry + s * sub) + bias).clamp(-1.0, 1.0) - bias) / (1.0 + bias);
            self.clip_lp[0] += self.clip_lp_a * (clipped - self.clip_lp[0]);
            self.clip_lp[1] += self.clip_lp_a * (self.clip_lp[0] - self.clip_lp[1]);
            dry += (self.clip_lp[1] * CLIP_LEVEL - dry) * s;
        }
        let dry = dry + hit.attack;

        // ---- Room ----------------------------------------------------------------
        let mask = ROOM_LEN - 1;
        let pos = self.room_pos;
        self.room[pos] = dry;
        let mut early = 0.0;
        for (&delay, &gain) in self.tap_delays.iter().zip(&ROOM_TAP_GAINS) {
            early += self.room[(pos + ROOM_LEN - delay) & mask] * gain;
        }
        let mut late = 0.0;
        for k in 0..2 {
            let out = self.combs[k][(pos + ROOM_LEN - self.comb_delays[k]) & mask];
            self.comb_damp[k] += self.damp_a * (out - self.comb_damp[k]);
            self.combs[k][pos] = early + self.comb_damp[k] * self.comb_feedback[k];
            late += out;
        }
        self.room_pos = (pos + 1) & mask;

        let out = (dry + (early + late * ROOM_COMB_MIX) * self.room_mix) * OUTPUT_GAIN;
        self.out_level = out.abs().max(self.out_level * 0.999);
        out
    }
}

/// Coefficient of `y += a * (x - y)` for a one-pole low-pass at `cutoff_hz`.
fn one_pole(cutoff_hz: f32, sample_rate: f32) -> f32 {
    1.0 - (-std::f32::consts::TAU * cutoff_hz / sample_rate).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(tom: &mut LowTom, n: usize, decay: f32, tension: f32, sub_mutate: f32) -> Vec<f32> {
        (0..n)
            .map(|_| tom.next_sample(decay, tension, sub_mutate))
            .collect()
    }

    fn energy(x: &[f32]) -> f32 {
        x.iter().map(|s| s * s).sum()
    }

    #[test]
    fn silent_until_triggered() {
        let mut tom = LowTom::new(SR);
        assert!(render(&mut tom, 512, 0.5, 0.5, 0.5)
            .iter()
            .all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(tension, sub) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.3)] {
            let mut tom = LowTom::new(SR);
            tom.trigger(1.0);
            let out = render(&mut tom, SR as usize, 1.0, tension, sub);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            println!("tension {tension} sub-mutate {sub}: peak {peak:.2}");
            assert!(peak > 0.1 && peak <= 1.5);
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn short_decay_goes_idle_with_the_room() {
        let mut tom = LowTom::new(SR);
        tom.trigger(1.0);
        render(&mut tom, 2 * SR as usize, 0.0, 0.5, 0.0);
        assert!(!tom.tom.is_active() && tom.out_level < SILENCE);
    }

    #[test]
    fn longer_decay_keeps_more_tail() {
        let tail = |decay: f32| {
            let mut tom = LowTom::new(SR);
            tom.trigger(1.0);
            energy(&render(&mut tom, SR as usize, decay, 0.5, 0.0)[SR as usize / 2..])
        };
        assert!(tail(1.0) > 10.0 * tail(0.2));
    }

    #[test]
    fn sub_mutate_adds_the_octave_below() {
        // Energy of the signal correlated with a square at half the pitch.
        let sub_energy = |s: f32| {
            let mut tom = LowTom::new(SR);
            tom.trigger(1.0);
            let out = render(&mut tom, SR as usize / 2, 0.8, 0.0, s);
            let period = SR / (TUNING.pitch_hz * 0.5);
            // Phase-insensitive: sum of sine and cosine projections at f0 / 2.
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (n, &x) in out[SR as usize / 10..].iter().enumerate() {
                let w = std::f32::consts::TAU * n as f32 / period;
                re += x * w.cos();
                im += x * w.sin();
            }
            re.hypot(im)
        };
        assert!(sub_energy(1.0) > 10.0 * sub_energy(0.0));
    }

    #[test]
    fn accent_stands_out_through_the_tanh() {
        // RMS over the first 100 ms: the peak depends on how attack and note line up.
        let level = |velocity: f32| {
            let mut tom = LowTom::new(SR);
            tom.trigger(velocity);
            energy(&render(&mut tom, (0.1 * SR) as usize, 0.5, 0.5, 0.0)).sqrt()
        };
        // The low tom's tanh runs deep (drive 3) and the louder modes of a hard hit
        // push it further: well under the 3.1 dB of a linear gain, but above the
        // +0.8 dB it gave before the velocity split.
        let db = 20.0 * (level(1.0) / level(0.7)).log10();
        println!("accent +{db:.1} dB");
        assert!(db > 1.3);
    }
}
