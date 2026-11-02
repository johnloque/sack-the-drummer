//! Room ambience: early reflections plus an 8-line feedback delay network (FDN).
//!
//! Mono in ((L + R) / 2, high-passed so the kick's sub stays out of the room),
//! stereo out, added to the dry signal: `out = dry + Amount * W * room`.
//!
//! - Pre-delay, then 6 reflection taps per side (different on each side, so L and
//!   R decorrelate): the nearby walls.
//! - Diffusion: 4 Schroeder allpasses in series turn each hit into a cloud of
//!   echoes before it enters the tail (an allpass keeps the spectrum, it only
//!   smears time), so the tail is dense from its start instead of fluttering.
//! - Late tail: 8 delay lines of incommensurate lengths, each damped by a one-pole
//!   low-pass whose gain is exactly `g = 10^(-3 d / (RT60 fs))` at DC and the same
//!   for a twice shorter RT60 at Nyquist (walls swallow the highs), then mixed by
//!   an 8x8 Hadamard matrix, which spreads the energy without adding or losing
//!   any, and fed back with the input.
//! - L and R read the lines through two orthogonal sign patterns.
//!
//! Room Size scales every delay (x0.5 to x1.5), the RT60 (0.3 to 1.2 s) and the
//! pre-delay (2 to 8 ms) together. The lines are read with linear interpolation,
//! so turning Size while playing bends the tail's pitch a little, like tape.

use crate::voices::HighPass;

const LINES: usize = 8;
/// Late delay lengths at Size scale 1.
const LINE_MS: [f32; LINES] = [15.3, 18.7, 22.1, 26.9, 31.7, 38.3, 46.1, 57.7];
/// Early reflections at Size scale 1: (delay after the pre-delay, gain).
const EARLY_L: [(f32, f32); 6] = [
    (3.1, 0.9),
    (5.3, -0.75),
    (8.7, 0.6),
    (12.4, -0.5),
    (17.9, 0.4),
    (24.2, -0.3),
];
const EARLY_R: [(f32, f32); 6] = [
    (3.7, 0.85),
    (6.1, -0.7),
    (9.8, 0.6),
    (13.9, -0.45),
    (19.6, 0.38),
    (23.3, -0.3),
];
/// Input diffusers at Size scale 1: (delay, allpass gain).
const DIFFUSERS: [(f32, f32); 4] = [(1.3, 0.6), (2.9, 0.6), (4.7, 0.6), (7.1, 0.6)];
/// Level of the early reflections against the late tail.
const EARLY_LEVEL: f32 = 0.5;
/// Sign patterns: how the input enters the lines and how L and R read them
/// (rows of the Hadamard matrix, so mutually orthogonal).
const INPUT_SIGNS: [f32; LINES] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
const OUT_L_SIGNS: [f32; LINES] = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
const OUT_R_SIGNS: [f32; LINES] = [1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0];

const SCALE_MIN: f32 = 0.5;
const SCALE_MAX: f32 = 1.5;
const RT60_MIN_S: f32 = 0.3;
const RT60_MAX_S: f32 = 1.2;
/// RT60 at Nyquist against the RT60 at DC.
const HF_RT60_RATIO: f32 = 0.5;
const PREDELAY_MIN_MS: f32 = 2.0;
const PREDELAY_MAX_MS: f32 = 8.0;
const INPUT_HP_HZ: f32 = 150.0;
/// `W`: at 100% Amount the room is about as loud (RMS) as the dry kit, measured
/// on the rock beat of `render_patterns`.
const WET_LEVEL: f32 = 0.67;

/// Fixed-size ring buffer, allocated once in `set_sample_rate()`.
#[derive(Default)]
struct DelayLine {
    buffer: Vec<f32>,
    write: usize,
}

impl DelayLine {
    fn allocate(&mut self, max_delay_samples: usize) {
        // +2: the linear interpolation reads one sample past the delay.
        self.buffer = vec![0.0; max_delay_samples + 2];
        self.write = 0;
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.write = 0;
    }

    fn push(&mut self, x: f32) {
        self.write = (self.write + 1) % self.buffer.len();
        self.buffer[self.write] = x;
    }

    /// The sample written `delay` pushes ago (fractional, `1.0..=max`).
    fn read(&self, delay: f32) -> f32 {
        let len = self.buffer.len();
        let delay = delay.clamp(1.0, (len - 2) as f32);
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let a = self.buffer[(self.write + len - whole) % len];
        let b = self.buffer[(self.write + len - whole - 1) % len];
        a + (b - a) * frac
    }
}

/// Schroeder allpass: `v = x + g * d`, `y = d - g * v`, with `d` the delayed `v`.
#[derive(Default)]
struct Diffuser {
    line: DelayLine,
}

impl Diffuser {
    fn process(&mut self, x: f32, delay: f32, g: f32) -> f32 {
        let d = self.line.read(delay);
        let v = x + g * d;
        self.line.push(v);
        d - g * v
    }
}

/// One-pole low-pass with set gains at DC and Nyquist: the per-line damping.
#[derive(Clone, Copy, Default)]
struct Damping {
    b: f32,
    p: f32,
    y1: f32,
}

impl Damping {
    fn set(&mut self, dc_gain: f32, nyquist_gain: f32) {
        // H(z) = b / (1 - p z^-1): H(1) = b / (1 - p), H(-1) = b / (1 + p).
        self.p = (dc_gain - nyquist_gain) / (dc_gain + nyquist_gain);
        self.b = dc_gain * (1.0 - self.p);
    }

    fn process(&mut self, x: f32) -> f32 {
        self.y1 = self.b * x + self.p * self.y1;
        self.y1
    }
}

/// In-place 8-point fast Walsh-Hadamard transform, normalized to stay lossless.
fn hadamard(x: &mut [f32; LINES]) {
    let mut h = 1;
    while h < LINES {
        for i in (0..LINES).step_by(2 * h) {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
        }
        h *= 2;
    }
    let norm = 1.0 / (LINES as f32).sqrt();
    for v in x.iter_mut() {
        *v *= norm;
    }
}

pub struct Room {
    sample_rate: f32,
    input_hp: [HighPass; 2],
    /// Pre-delay and early reflections share one line.
    early: DelayLine,
    diffusers: [Diffuser; 4],
    lines: [DelayLine; LINES],
    damping: [Damping; LINES],
    /// Size the damping was computed for (NaN: never).
    size: f32,
}

impl Room {
    pub fn new(sample_rate: f32) -> Self {
        let mut room = Self {
            sample_rate,
            input_hp: Default::default(),
            early: DelayLine::default(),
            diffusers: Default::default(),
            lines: Default::default(),
            damping: [Damping::default(); LINES],
            size: f32::NAN,
        };
        room.set_sample_rate(sample_rate);
        room
    }

    /// Allocates the delay lines for the largest Size. Called from `initialize()`
    /// only: never on the audio thread.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        let samples = |ms: f32| (ms * 0.001 * sample_rate).ceil() as usize;
        let early_ms = EARLY_L.iter().chain(&EARLY_R).fold(0.0f32, |m, &(ms, _)| m.max(ms));
        self.early.allocate(samples(PREDELAY_MAX_MS + early_ms * SCALE_MAX));
        for (diffuser, &(ms, _)) in self.diffusers.iter_mut().zip(&DIFFUSERS) {
            diffuser.line.allocate(samples(ms * SCALE_MAX));
        }
        for (line, &ms) in self.lines.iter_mut().zip(&LINE_MS) {
            line.allocate(samples(ms * SCALE_MAX));
        }
        for hp in &mut self.input_hp {
            hp.set(INPUT_HP_HZ, sample_rate);
        }
        self.reset();
    }

    /// Clears the tail, without reallocating.
    pub fn reset(&mut self) {
        for hp in &mut self.input_hp {
            hp.reset();
        }
        self.early.clear();
        for diffuser in &mut self.diffusers {
            diffuser.line.clear();
        }
        for line in &mut self.lines {
            line.clear();
        }
        for damping in &mut self.damping {
            damping.y1 = 0.0;
        }
        self.size = f32::NAN;
    }

    fn set_size(&mut self, size: f32) {
        let scale = SCALE_MIN + (SCALE_MAX - SCALE_MIN) * size;
        let rt60 = RT60_MIN_S * (RT60_MAX_S / RT60_MIN_S).powf(size);
        for (damping, &ms) in self.damping.iter_mut().zip(&LINE_MS) {
            let delay_s = ms * 0.001 * scale;
            let gain = |rt60: f32| 10f32.powf(-3.0 * delay_s / rt60);
            damping.set(gain(rt60), gain(rt60 * HF_RT60_RATIO));
        }
        self.size = size;
    }

    pub fn process(&mut self, input: [f32; 2], amount: f32, size: f32) -> [f32; 2] {
        if size != self.size {
            self.set_size(size);
        }
        let scale = SCALE_MIN + (SCALE_MAX - SCALE_MIN) * size;
        let ms = 0.001 * self.sample_rate;

        let mono = 0.5 * (input[0] + input[1]);
        let x = self.input_hp.iter_mut().fold(mono, |x, hp| hp.process(x));
        self.early.push(x);
        let predelay = (PREDELAY_MIN_MS + (PREDELAY_MAX_MS - PREDELAY_MIN_MS) * size) * ms;
        let taps = |taps: &[(f32, f32)]| -> f32 {
            taps.iter()
                .map(|&(t, g)| g * self.early.read(predelay + t * scale * ms))
                .sum()
        };
        let early = [taps(&EARLY_L), taps(&EARLY_R)];
        let late_in = self
            .diffusers
            .iter_mut()
            .zip(&DIFFUSERS)
            .fold(self.early.read(predelay), |x, (diffuser, &(t, g))| {
                diffuser.process(x, t * scale * ms, g)
            });

        let mut taps = [0.0; LINES];
        for ((tap, line), (damping, &line_ms)) in taps
            .iter_mut()
            .zip(&self.lines)
            .zip(self.damping.iter_mut().zip(&LINE_MS))
        {
            *tap = damping.process(line.read(line_ms * scale * ms));
        }
        let late = [OUT_L_SIGNS, OUT_R_SIGNS]
            .map(|signs| signs.iter().zip(&taps).map(|(s, t)| s * t).sum::<f32>());
        hadamard(&mut taps);
        for ((line, tap), sign) in self.lines.iter_mut().zip(&taps).zip(&INPUT_SIGNS) {
            line.push(tap + sign * late_in);
        }

        if amount <= 0.0 {
            return input;
        }
        let wet = amount * WET_LEVEL;
        [0, 1].map(|c| input[c] + wet * (EARLY_LEVEL * early[c] + late[c]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Impulse response of the room alone (dry removed), left channel.
    fn impulse_response(size: f32, seconds: f32) -> Vec<f32> {
        let mut room = Room::new(SR);
        (0..(seconds * SR) as usize)
            .map(|i| {
                let x = if i == 0 { 1.0 } else { 0.0 };
                room.process([x; 2], 1.0, size)[0] - x
            })
            .collect()
    }

    /// Time for the backward-integrated energy to fall from -5 to -25 dB, x3.
    fn rt60(ir: &[f32]) -> f32 {
        let mut edc: Vec<f32> = ir.iter().rev().scan(0.0, |e, v| {
            *e += v * v;
            Some(*e)
        }).collect();
        edc.reverse();
        let total = edc[0];
        let time = |db: f32| {
            edc.iter().position(|&e| 10.0 * (e / total).log10() < db).unwrap() as f32 / SR
        };
        3.0 * (time(-25.0) - time(-5.0))
    }

    #[test]
    fn hadamard_is_lossless() {
        let mut x = [0.3, -1.0, 0.5, 0.25, 0.0, 2.0, -0.7, 0.1];
        let energy = |x: &[f32; LINES]| x.iter().map(|v| v * v).sum::<f32>();
        let before = energy(&x);
        hadamard(&mut x);
        assert!((energy(&x) - before).abs() < 1e-5);
    }

    #[test]
    fn damping_gains_are_exact() {
        let mut d = Damping::default();
        d.set(0.9, 0.6);
        assert!((d.b / (1.0 - d.p) - 0.9).abs() < 1e-6);
        assert!((d.b / (1.0 + d.p) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn size_sets_the_decay_time() {
        // Broadband RT60 sits between the DC and the (twice shorter) HF ones.
        for (size, rt) in [(0.0, RT60_MIN_S), (1.0, RT60_MAX_S)] {
            let measured = rt60(&impulse_response(size, 3.0));
            assert!(
                measured < rt && measured > rt * HF_RT60_RATIO * 0.8,
                "size {size}: RT60 {measured:.2} s, DC target {rt} s"
            );
        }
    }

    #[test]
    fn zero_amount_is_bit_transparent() {
        let mut room = Room::new(SR);
        for i in 0..5000 {
            let x = [(i as f32 * 0.37).sin(), (i as f32 * 0.11).cos()];
            assert_eq!(room.process(x, 0.0, 0.3), x);
        }
    }

    #[test]
    fn left_and_right_are_decorrelated() {
        let mut room = Room::new(SR);
        let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..SR as usize {
            let x = if i % 12_000 == 0 { 1.0 } else { 0.0 };
            let [l, r] = room.process([x; 2], 1.0, 0.5);
            let (l, r) = ((l - x) as f64, (r - x) as f64);
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        let correlation = lr / (ll * rr).sqrt();
        assert!(correlation.abs() < 0.3, "correlation {correlation:.2}");
    }
}
