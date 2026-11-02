//! Global FX: the chain that colours the Master bus and, one instance per voice,
//! the individual outputs whose "FX on Out" toggle is on.
//!
//! Order: Room -> Saturation -> HPF -> LPF -> Master Gain. The stages land one at
//! a time; until then a stage passes the signal through untouched.

use std::f32::consts::PI;

use crate::params::{SackParams, CUTOFF_MAX_HZ, CUTOFF_MIN_HZ};

/// The global FX parameters for one sample. Read once per sample and shared by
/// the Master chain and every per-voice chain, so each smoother advances once.
#[derive(Clone, Copy, Debug)]
pub struct FxControls {
    pub hpf_hz: f32,
    pub lpf_hz: f32,
    pub saturation: f32,
    pub room_amount: f32,
    pub room_size: f32,
    pub gain: f32,
}

impl FxControls {
    pub fn next(params: &SackParams) -> Self {
        Self {
            hpf_hz: params.hpf_cutoff.smoothed.next(),
            lpf_hz: params.lpf_cutoff.smoothed.next(),
            saturation: params.saturation.smoothed.next(),
            room_amount: params.room_amount.smoothed.next(),
            room_size: params.room_size.smoothed.next(),
            gain: params.master_gain.smoothed.next(),
        }
    }
}

/// One stereo instance of the global FX chain.
pub struct FxChain {
    sample_rate: f32,
    hpf: Butterworth4,
    lpf: Butterworth4,
}

impl FxChain {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            hpf: Butterworth4::new(FilterMode::HighPass),
            lpf: Butterworth4::new(FilterMode::LowPass),
        }
    }

    /// Sizes the delay lines (later, for the Room). Called from `initialize()`
    /// only: never on the audio thread.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.reset();
    }

    /// Clears every tail, without reallocating.
    pub fn reset(&mut self) {
        self.hpf.reset();
        self.lpf.reset();
    }

    pub fn process(&mut self, input: [f32; 2], controls: &FxControls) -> [f32; 2] {
        let x = self.hpf.process(input, controls.hpf_hz, self.sample_rate);
        let x = self.lpf.process(x, controls.lpf_hz, self.sample_rate);
        x.map(|x| x * controls.gain)
    }
}

// ---- HPF / LPF ----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum FilterMode {
    HighPass,
    LowPass,
}

/// Damping k = 1/Q of the two 2-pole sections of a 4th-order Butterworth
/// (Q = 0.541 and 1.307): flat passband, no resonant bump, 24 dB/oct.
const BUTTERWORTH4_K: [f32; 2] = [1.847_759, 0.765_367];
/// Keeps tan() far from its pole at Nyquist on low sample rates.
const MAX_CUTOFF_RATIO: f32 = 0.49;

#[derive(Clone, Copy, Default)]
struct SvfCoefs {
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

/// The two integrator states ("capacitor charges") of one 2-pole section.
#[derive(Clone, Copy, Default)]
struct SvfState {
    ic1: f32,
    ic2: f32,
}

/// Stereo 24 dB/oct filter: two cascaded state-variable sections in
/// Zavalishin's TPT form, which stays stable and click-free when the cutoff
/// moves every sample.
///
/// It always runs, but at its end stop (HPF at the minimum cutoff, LPF at the
/// maximum) it outputs the dry signal: the default sound stays untouched, and
/// the state is warm when the cutoff leaves the stop, so there is no jump.
struct Butterworth4 {
    mode: FilterMode,
    /// Cutoff the coefficients were computed for (NaN: never).
    hz: f32,
    coefs: [SvfCoefs; 2],
    /// [section][channel].
    state: [[SvfState; 2]; 2],
}

impl Butterworth4 {
    fn new(mode: FilterMode) -> Self {
        Self {
            mode,
            hz: f32::NAN,
            coefs: [SvfCoefs::default(); 2],
            state: [[SvfState::default(); 2]; 2],
        }
    }

    fn reset(&mut self) {
        self.state = [[SvfState::default(); 2]; 2];
        self.hz = f32::NAN;
    }

    fn set(&mut self, hz: f32, sample_rate: f32) {
        // Pre-warped: the bilinear transform squeezes the whole analog axis into
        // 0..Nyquist, tan() puts the cutoff back where it belongs.
        let g = (PI * hz.min(MAX_CUTOFF_RATIO * sample_rate) / sample_rate).tan();
        for (coefs, &k) in self.coefs.iter_mut().zip(&BUTTERWORTH4_K) {
            let a1 = 1.0 / (1.0 + g * (g + k));
            let a2 = g * a1;
            *coefs = SvfCoefs {
                k,
                a1,
                a2,
                a3: g * a2,
            };
        }
        self.hz = hz;
    }

    fn process(&mut self, input: [f32; 2], hz: f32, sample_rate: f32) -> [f32; 2] {
        if hz != self.hz {
            self.set(hz, sample_rate);
        }
        let mut out = input;
        for (c, states) in self.coefs.iter().zip(&mut self.state) {
            for (x, s) in out.iter_mut().zip(states) {
                let v3 = *x - s.ic2;
                let v1 = c.a1 * s.ic1 + c.a2 * v3;
                let v2 = s.ic2 + c.a2 * s.ic1 + c.a3 * v3;
                s.ic1 = 2.0 * v1 - s.ic1;
                s.ic2 = 2.0 * v2 - s.ic2;
                *x = match self.mode {
                    FilterMode::LowPass => v2,
                    FilterMode::HighPass => *x - c.k * v1 - v2,
                };
            }
        }
        let bypassed = match self.mode {
            FilterMode::HighPass => hz <= CUTOFF_MIN_HZ,
            FilterMode::LowPass => hz >= CUTOFF_MAX_HZ,
        };
        if bypassed {
            input
        } else {
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Steady-state gain in dB of a sine through the filter.
    fn gain_db(mode: FilterMode, cutoff: f32, freq: f32) -> f32 {
        let mut filter = Butterworth4::new(mode);
        let n = SR as usize;
        let mut peak = 0.0f32;
        for i in 0..n {
            let x = (2.0 * PI * freq * i as f32 / SR).sin();
            let y = filter.process([x; 2], cutoff, SR)[0];
            if i > n / 2 {
                peak = peak.max(y.abs());
            }
        }
        20.0 * peak.log10()
    }

    #[test]
    fn butterworth_response() {
        for (mode, octave_away) in [(FilterMode::HighPass, 500.0), (FilterMode::LowPass, 2000.0)] {
            assert!((gain_db(mode, 1000.0, 1000.0) + 3.0).abs() < 0.1);
            assert!((gain_db(mode, 1000.0, octave_away) + 24.1).abs() < 0.5);
        }
        // Flat passband: no resonant bump below the cutoff.
        for freq in [200.0, 400.0, 600.0, 800.0] {
            assert!(gain_db(FilterMode::LowPass, 1000.0, freq) < 0.01);
        }
    }

    #[test]
    fn cutoff_is_right_near_nyquist() {
        assert!((gain_db(FilterMode::LowPass, 15_000.0, 15_000.0) + 3.0).abs() < 0.1);
    }

    #[test]
    fn end_stops_are_bit_transparent() {
        let mut hpf = Butterworth4::new(FilterMode::HighPass);
        let mut lpf = Butterworth4::new(FilterMode::LowPass);
        for i in 0..1000 {
            let x = [(i as f32 * 0.37).sin(), (i as f32 * 0.11).cos()];
            assert_eq!(hpf.process(x, CUTOFF_MIN_HZ, SR), x);
            assert_eq!(lpf.process(x, CUTOFF_MAX_HZ, SR), x);
        }
    }

    #[test]
    fn fast_sweeps_stay_stable() {
        let mut filter = Butterworth4::new(FilterMode::LowPass);
        for i in 0..SR as usize {
            // 20 Hz <-> 20 kHz, 50 times a second.
            let hz = 20.0 * 1000f32.powf(0.5 + 0.5 * (i as f32 * 0.0065).sin());
            let x = if i % 7 == 0 { 1.0 } else { -0.3 };
            let y = filter.process([x; 2], hz, SR);
            assert!(y[0].is_finite() && y[0].abs() < 4.0, "blew up at {i}: {}", y[0]);
        }
    }
}
