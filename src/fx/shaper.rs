//! Master waveshaping at 4x the sample rate: the saturation, then the clipper.
//!
//! Saturation: `y = M * s(G*x)`, with `s` the biased tanh of `asym_tanh`, `G` the drive
//! and `M` the makeup gain. The bias adds even harmonics (and a DC offset, removed
//! afterwards). `M` first undoes the slope of `G*s` at 0, so quiet signals pass at
//! unity gain, then rises with the drive to give back what the curve squashes:
//! the RMS level stays put while the peaks get crushed.
//!
//! Clipper: `y = M * clamp(x, -T, T)`. Transparent below the threshold `T`, it
//! shaves the peaks flat above it (the digital edge the tanh rounds off). `M`
//! again holds the RMS level.
//!
//! The harmonics of a hard-driven curve reach far above Nyquist and would fold back
//! as inharmonic hash, so the curve runs at 4x through two 2x stages of polyphase
//! IIR half-band filters. Unlike linear-phase FIRs they add no latency to report,
//! so the saturated Master stays aligned with the dry individual outputs (about
//! 4 samples of group delay, low frequencies included).

use crate::voices::{asym_tanh, DcBlocker};

/// Drive `G` from the knob, exponential: near-linear at 0+, crushed at 100%.
const DRIVE_MIN: f32 = 0.3;
const DRIVE_MAX: f32 = 30.0;
const BIAS: f32 = 0.3;
/// Extra makeup `sqrt(1 + (G / G0)^P)` on top of the unity-slope one: fitted on
/// the rock beat of `render_patterns` so its RMS level holds from 0 to 100%.
const MAKEUP_DRIVE: f32 = 6.6;
const MAKEUP_POWER: f32 = 1.575;
/// Clipper threshold from the knob, in dBFS: from 0 (only overs) down to -24.
const CLIP_RANGE_DB: f32 = 24.0;
/// RMS-holding makeup of the clipper (dB) against its threshold depth (dB), measured
/// on the rock beat of `render_patterns`: a kit is mostly peaks over quiet tails,
/// so shaving the peaks costs little level until the threshold digs deep.
const CLIP_MAKEUP_DB: [(f32, f32); 8] = [
    (0.0, 0.0),
    (6.0, 0.0),
    (9.0, 0.25),
    (12.0, 0.9),
    (15.0, 1.9),
    (18.0, 3.25),
    (21.0, 4.9),
    (24.0, 6.85),
];
/// Fade of each curve (and of the whole oversampled path) when its knob leaves or
/// reaches 0.
const BYPASS_FADE_S: f32 = 0.01;

/// Allpass coefficients of the half-band filters (de Soras' elliptic polyphase
/// design: `(1 - x) / (1 + x)` over the Jacobi theta series).
/// 1x <-> 2x: transition 0.042 (passband to 20 kHz at 48 kHz), -100 dB.
const HALF_BAND_1X: [f32; 8] = [
    0.039_556_19,
    0.146_847_32,
    0.294_424_02,
    0.452_834_23,
    0.601_465_8,
    0.731_659,
    0.844_577_7,
    0.948_025_7,
];
/// 2x <-> 4x: only the 0-24 kHz band is left to protect, transition 0.13, -79 dB.
const HALF_BAND_2X: [f32; 4] = [0.067_013_49, 0.246_876_76, 0.499_129_13, 0.809_598_4];

/// First-order allpass in z^2 at the high rate, i.e. `(c + z^-1) / (1 + c*z^-1)`
/// at the low rate: `y = c * (x - y[n-1]) + x[n-1]`.
#[derive(Clone, Copy, Default)]
struct Allpass {
    x1: f32,
    y1: f32,
}

impl Allpass {
    fn process(&mut self, c: f32, x: f32) -> f32 {
        let y = c * (x - self.y1) + self.x1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// Half-band lowpass `H(z) = (A(z^2) + z^-1 * B(z^2)) / 2` split into its two
/// polyphase allpass paths: even coefficients in A, odd ones in B.
#[derive(Clone, Copy)]
struct HalfBand<const N: usize> {
    a: [Allpass; N],
    b: [Allpass; N],
}

impl<const N: usize> Default for HalfBand<N> {
    fn default() -> Self {
        Self {
            a: [Allpass::default(); N],
            b: [Allpass::default(); N],
        }
    }
}

impl<const N: usize> HalfBand<N> {
    fn path(stages: &mut [Allpass; N], coefs: &[f32], odd: usize, x: f32) -> f32 {
        stages
            .iter_mut()
            .zip(coefs.iter().skip(odd).step_by(2))
            .fold(x, |x, (stage, &c)| stage.process(c, x))
    }

    /// One low-rate sample in, two high-rate samples out (images removed).
    fn upsample(&mut self, coefs: &[f32], x: f32) -> [f32; 2] {
        [
            Self::path(&mut self.a, coefs, 0, x),
            Self::path(&mut self.b, coefs, 1, x),
        ]
    }

    /// Two high-rate samples in, one low-rate sample out (aliases removed).
    /// Fed by `upsample`, the round trip is an allpass.
    fn downsample(&mut self, coefs: &[f32], x: [f32; 2]) -> f32 {
        0.5 * (Self::path(&mut self.a, coefs, 0, x[1]) + Self::path(&mut self.b, coefs, 1, x[0]))
    }
}

/// One channel of the 4x oversampled curve.
#[derive(Default)]
struct Channel {
    up_1x: HalfBand<4>,
    up_2x: HalfBand<2>,
    down_2x: HalfBand<2>,
    down_1x: HalfBand<4>,
    dc: DcBlocker,
}

impl Channel {
    fn reset(&mut self) {
        self.up_1x = HalfBand::default();
        self.up_2x = HalfBand::default();
        self.down_2x = HalfBand::default();
        self.down_1x = HalfBand::default();
        self.dc.reset();
    }

    fn process(&mut self, x: f32, curves: &Curves) -> f32 {
        let half = self.up_1x.upsample(&HALF_BAND_1X, x);
        let back = half.map(|h| {
            let quarter = self.up_2x.upsample(&HALF_BAND_2X, h).map(|x| curves.apply(x));
            self.down_2x.downsample(&HALF_BAND_2X, quarter)
        });
        self.dc.process(self.down_1x.downsample(&HALF_BAND_1X, back))
    }
}

/// Settings of both curves for one sample. Each crossfades from its input
/// (`mix` 0) to its output (`mix` 1) inside the 4x domain, so either can come and
/// go while the other runs.
struct Curves {
    drive: f32,
    sat_makeup: f32,
    sat_mix: f32,
    threshold: f32,
    clip_makeup: f32,
    clip_mix: f32,
}

impl Curves {
    fn apply(&self, x: f32) -> f32 {
        let saturated = asym_tanh(x, self.drive, BIAS) * self.sat_makeup;
        let x = x + (saturated - x) * self.sat_mix;
        let clipped = x.clamp(-self.threshold, self.threshold) * self.clip_makeup;
        x + (clipped - x) * self.clip_mix
    }
}

/// Moves `mix` one fade step towards 1 if `on`, else towards 0.
fn fade(mix: &mut f32, on: bool, step: f32) {
    *mix = if on {
        (*mix + step).min(1.0)
    } else {
        (*mix - step).max(0.0)
    };
}

/// Linear interpolation in a table sorted by `x`, held flat past both ends.
fn interp(table: &[(f32, f32)], x: f32) -> f32 {
    let i = table.partition_point(|&(tx, _)| tx < x).clamp(1, table.len() - 1);
    let ((x0, y0), (x1, y1)) = (table[i - 1], table[i]);
    y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0)
}

pub struct Shaper {
    channels: [Channel; 2],
    /// 0 = dry, 1 = through the oversampled path.
    mix: f32,
    sat_mix: f32,
    clip_mix: f32,
    mix_step: f32,
    /// False after `reset()`: nothing is ringing yet, so the first sample jumps
    /// straight to the knobs instead of fading (which would let the first hit
    /// through dry).
    primed: bool,
}

impl Shaper {
    pub fn new(sample_rate: f32) -> Self {
        let mut shaper = Self {
            channels: Default::default(),
            mix: 0.0,
            sat_mix: 0.0,
            clip_mix: 0.0,
            mix_step: 0.0,
            primed: false,
        };
        shaper.set_sample_rate(sample_rate);
        shaper
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        for channel in &mut self.channels {
            channel.dc.set_sample_rate(sample_rate);
        }
        self.mix_step = 1.0 / (BYPASS_FADE_S * sample_rate);
    }

    pub fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.reset();
        }
        self.mix = 0.0;
        self.sat_mix = 0.0;
        self.clip_mix = 0.0;
        self.primed = false;
    }

    pub fn process(&mut self, input: [f32; 2], saturation: f32, clipper: f32) -> [f32; 2] {
        let active = saturation > 0.0 || clipper > 0.0;
        let on = |on: bool| if on { 1.0 } else { 0.0 };
        if !self.primed {
            self.primed = true;
            self.mix = on(active);
            self.sat_mix = on(saturation > 0.0);
            self.clip_mix = on(clipper > 0.0);
        } else if self.mix == 0.0 && active {
            // Waking up: no stale filter state from the last time it was on.
            for channel in &mut self.channels {
                channel.reset();
            }
        }
        if self.mix == 0.0 && !active {
            return input;
        }
        fade(&mut self.mix, active, self.mix_step);
        fade(&mut self.sat_mix, saturation > 0.0, self.mix_step);
        fade(&mut self.clip_mix, clipper > 0.0, self.mix_step);

        let drive = DRIVE_MIN * (DRIVE_MAX / DRIVE_MIN).powf(saturation);
        let tb = BIAS.tanh();
        // Slope of `asym_tanh` at 0.
        let slope = drive * (1.0 - tb * tb) / (1.0 + tb);
        let depth_db = clipper * CLIP_RANGE_DB;
        let curves = Curves {
            drive,
            sat_makeup: (1.0 + (drive / MAKEUP_DRIVE).powf(MAKEUP_POWER)).sqrt() / slope,
            sat_mix: self.sat_mix,
            threshold: db_to_gain(-depth_db),
            clip_makeup: db_to_gain(interp(&CLIP_MAKEUP_DB, depth_db)),
            clip_mix: self.clip_mix,
        };
        let mut out = input;
        for (x, channel) in out.iter_mut().zip(&mut self.channels) {
            let wet = channel.process(*x, &curves);
            *x += (wet - *x) * self.mix;
        }
        out
    }
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const SR: f32 = 48_000.0;

    /// Amplitude of `freq` in `x` (single-bin DFT).
    fn amplitude(x: &[f32], freq: f32, sample_rate: f32) -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in x.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * freq as f64 * i as f64 / sample_rate as f64;
            re += v as f64 * w.cos();
            im += v as f64 * w.sin();
        }
        (2.0 * (re * re + im * im).sqrt() / x.len() as f64) as f32
    }

    fn render(saturation: f32, clipper: f32, freq: f32, level: f32) -> Vec<f32> {
        let mut shaper = Shaper::new(SR);
        let n = SR as usize;
        let out: Vec<f32> = (0..n)
            .map(|i| {
                let x = level * (2.0 * PI * freq * i as f32 / SR).sin();
                shaper.process([x; 2], saturation, clipper)[0]
            })
            .collect();
        out[n / 2..].to_vec()
    }

    #[test]
    fn zero_is_bit_transparent() {
        let mut shaper = Shaper::new(SR);
        for i in 0..1000 {
            let x = [(i as f32 * 0.37).sin(), (i as f32 * 0.11).cos()];
            assert_eq!(shaper.process(x, 0.0, 0.0), x);
        }
    }

    #[test]
    fn half_band_round_trip_keeps_the_passband_and_drops_the_images() {
        for freq in [100.0, 1000.0, 10_000.0, 18_000.0] {
            let (mut up, mut down) = (HalfBand::<4>::default(), HalfBand::<4>::default());
            let (mut high, mut back) = (Vec::new(), Vec::new());
            for i in 0..SR as usize {
                let pair = up.upsample(&HALF_BAND_1X, (2.0 * PI * freq * i as f32 / SR).sin());
                high.extend(pair);
                back.push(down.downsample(&HALF_BAND_1X, pair));
            }
            let high = &high[high.len() / 2..];
            let back = &back[back.len() / 2..];
            assert!((amplitude(back, freq, SR) - 1.0).abs() < 1e-3, "{freq} Hz round trip");
            assert!((amplitude(high, freq, 2.0 * SR) - 1.0).abs() < 1e-3, "{freq} Hz at 2x");
            // The image of `freq` mirrors around the old Nyquist.
            assert!(amplitude(high, SR - freq, 2.0 * SR) < 1e-4, "{freq} Hz image");
        }
    }

    #[test]
    fn makeup_keeps_the_level() {
        // A steady sine sits in the curve all the time: it loses more than a kit,
        // whose hits are mostly short peaks over quiet tails (the makeup's target).
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let dry = rms(&render(1e-6, 0.0, 100.0, 0.3));
        for amount in [0.25, 0.5, 0.75, 1.0] {
            let db = 20.0 * (rms(&render(amount, 0.0, 100.0, 0.3)) / dry).log10();
            assert!(db.abs() < 6.0, "{amount}: {db:+.1} dB");
        }
    }

    #[test]
    fn oversampling_keeps_aliases_down() {
        // A 5 kHz crushed into a near-square: without oversampling its harmonics
        // fold onto 1, 3, 7 and 13 kHz at -35..-18 dB. At 4x only the harmonics
        // past 96 kHz still fold back, about 30 dB lower.
        let out = render(1.0, 0.0, 5000.0, 0.5);
        let fundamental = amplitude(&out, 5000.0, SR);
        for alias in [1000.0, 3000.0, 7000.0, 13_000.0] {
            let db = 20.0 * (amplitude(&out, alias, SR) / fundamental).log10();
            assert!(db < -45.0, "alias at {alias} Hz: {db:.1} dB");
        }
    }

    #[test]
    fn clipper_holds_the_threshold() {
        // Alone, after the oversampling round trip: within 1.5 dB of the threshold.
        // Band-limiting a clipped, near-square wave overshoots its flat tops
        // (Gibbs, about 9% = 0.8 dB): an oversampled clipper is no brickwall.
        for clipper in [0.25, 0.5, 1.0] {
            let depth_db = clipper * CLIP_RANGE_DB;
            let makeup = db_to_gain(interp(&CLIP_MAKEUP_DB, depth_db));
            let out = render(0.0, clipper, 100.0, 1.0);
            let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs())) / makeup;
            let db = 20.0 * peak.log10() + depth_db;
            assert!(db.abs() < 1.5, "{clipper}: peak {db:+.2} dB from the threshold");
        }
    }

    #[test]
    fn clipper_is_transparent_below_the_threshold() {
        // -12 dBFS under a -6 dBFS threshold: only the oversampling round trip.
        let out = render(0.0, 0.25, 1000.0, 0.25);
        let gain = amplitude(&out, 1000.0, SR) / 0.25;
        assert!((gain - 1.0).abs() < 1e-3, "gain {gain}");
    }

    #[test]
    fn interp_holds_past_the_ends() {
        assert_eq!(interp(&CLIP_MAKEUP_DB, -1.0), 0.0);
        assert_eq!(interp(&CLIP_MAKEUP_DB, 30.0), 6.85);
        assert!((interp(&CLIP_MAKEUP_DB, 10.5) - 0.575).abs() < 1e-6);
    }
}
