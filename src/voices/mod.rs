//! The 8 synthesized drum voices and the DSP building blocks they share.
//!
//! Every voice is preallocated in `Plugin::initialize()`; rendering never allocates.

use std::f32::consts::TAU;

use crate::params::SackParams;
use crate::NUM_VOICES;

pub mod kick;

use kick::Kick;

/// Output-bus index of each voice, matching `VOICE_NAMES`.
pub const KICK: usize = 0;

pub struct Voices {
    pub kick: Kick,
}

impl Voices {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            kick: Kick::new(sample_rate),
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.kick.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        self.kick.reset();
    }

    pub fn trigger(&mut self, voice: usize, velocity: f32) {
        // Remaining voices land one at a time in Phase 3.
        if voice == KICK {
            self.kick.trigger(velocity);
        }
    }

    /// Renders one sample of every voice, already scaled by its Level.
    /// Smoothers are advanced every sample, even for idle voices, so automation
    /// never lags behind.
    pub fn next_frame(&mut self, params: &SackParams) -> [f32; NUM_VOICES] {
        let mut frame = [0.0; NUM_VOICES];

        let p = &params.kick;
        let level = p.level.smoothed.next();
        frame[KICK] = level
            * self.kick.next_sample(
                p.decay.smoothed.next(),
                p.drive.smoothed.next(),
                p.detonate.smoothed.next(),
            );

        frame
    }
}

/// xorshift32 white noise in [-1, 1). Deterministic and allocation-free.
#[derive(Debug, Clone)]
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    pub fn next_sample(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        // Top 24 bits -> [0, 1) -> [-1, 1).
        (x >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }
}

/// One-pole DC blocker: `y[n] = x[n] - x[n-1] + R * y[n-1]`, R = e^(-2*pi*10/sr).
#[derive(Debug, Default)]
pub struct DcBlocker {
    r: f32,
    prev_in: f32,
    prev_out: f32,
}

const DC_CUTOFF_HZ: f32 = 10.0;

impl DcBlocker {
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.r = (-TAU * DC_CUTOFF_HZ / sample_rate).exp();
    }

    pub fn reset(&mut self) {
        self.prev_in = 0.0;
        self.prev_out = 0.0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.prev_in + self.r * self.prev_out;
        self.prev_in = x;
        self.prev_out = y;
        y
    }
}

/// Zero-delay-feedback (TPT) state-variable filter, band-pass output normalized
/// to unity gain at the center frequency.
/// Stable at any cutoff below Nyquist and cheap enough to run per voice.
#[derive(Debug, Default)]
pub struct BandPass {
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    ic1eq: f32,
    ic2eq: f32,
}

impl BandPass {
    pub fn set(&mut self, cutoff_hz: f32, q: f32, sample_rate: f32) {
        let g = (std::f32::consts::PI * cutoff_hz / sample_rate).tan();
        let k = 1.0 / q;
        self.k = k;
        self.a1 = 1.0 / (1.0 + g * (g + k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub fn reset(&mut self) {
        self.ic1eq = 0.0;
        self.ic2eq = 0.0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let v3 = x - self.ic2eq;
        let v1 = self.a1 * self.ic1eq + self.a2 * v3;
        let v2 = self.ic2eq + self.a2 * self.ic1eq + self.a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        // The raw band-pass `v1` peaks at Q; `k = 1/Q` brings it back to unity.
        self.k * v1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_pass_passes_center_and_rejects_far_bands() {
        let sr = 48_000.0;
        let gain_at = |freq: f32| {
            let mut bp = BandPass::default();
            bp.set(2_500.0, 0.7, sr);
            let out: Vec<f32> = (0..9_600)
                .map(|n| bp.process((TAU * freq * n as f32 / sr).sin()))
                .collect();
            out[4_800..].iter().fold(0.0f32, |m, s| m.max(s.abs()))
        };
        let center = gain_at(2_500.0);
        assert!((center - 1.0).abs() < 0.05, "center gain {center}");
        assert!(gain_at(50.0) < 0.05);
        assert!(gain_at(18_000.0) < 0.2);
    }

    #[test]
    fn noise_is_in_range_and_roughly_centered() {
        let mut noise = Noise::new(1234);
        let samples: Vec<f32> = (0..100_000).map(|_| noise.next_sample()).collect();
        assert!(samples.iter().all(|s| (-1.0..1.0).contains(s)));
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        assert!(mean.abs() < 0.01);
    }

    #[test]
    fn dc_blocker_removes_offset() {
        let mut dc = DcBlocker::default();
        dc.set_sample_rate(48_000.0);
        let last = (0..48_000).map(|_| dc.process(0.5)).last().unwrap();
        assert!(last.abs() < 1e-3);
    }
}
