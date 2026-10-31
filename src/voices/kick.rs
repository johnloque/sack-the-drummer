//! Kick: acoustic-style bass drum. A pitch-dropped fundamental plus two inharmonic
//! membrane modes, a soft band-passed beater, a low shell-resonance breath, feedback FM (`Detonate`) and an
//! asymmetrical tanh waveshaper (`Drive`).

use std::f32::consts::TAU;

use super::{BandPass, DcBlocker, Noise};

/// Pitch sweep of the fundamental: a few semitones, like a real 22" head.
const PITCH_START_HZ: f32 = 100.0;
const PITCH_END_HZ: f32 = 52.0;
const PITCH_TAU_S: f32 = 0.015;

/// Circular membrane modes (Bessel zeros) above the fundamental:
/// (frequency ratio, amplitude, decay time relative to the fundamental).
const MODES: [(f32, f32, f32); 2] = [(1.59, 0.35, 0.25), (2.14, 0.20, 0.15)];

/// Amplitude decay time constant range mapped by `Decay` (punk thud -> rave 808).
const DECAY_MIN_S: f32 = 0.040;
const DECAY_MAX_S: f32 = 1.5;

/// Beater: band-passed noise with a short attack ramp instead of a hard edge.
const BEATER_HZ: f32 = 2_500.0;
const BEATER_Q: f32 = 0.7;
const BEATER_ATTACK_S: f32 = 0.001;
const BEATER_TAU_S: f32 = 0.004;
const BEATER_LEVEL: f32 = 0.12;

/// Shell breath: resonant low band-passed noise (air in the shell / resonant head).
/// Its decay follows `Decay` but stays short so long 808 settings do not hiss.
const SHELL_HZ: f32 = 95.0;
const SHELL_Q: f32 = 1.5;
const SHELL_ATTACK_S: f32 = 0.003;
const SHELL_DECAY_RATIO: f32 = 0.5;
const SHELL_TAU_MIN_S: f32 = 0.040;
const SHELL_TAU_MAX_S: f32 = 0.150;
/// Compensates the narrow band-pass (~-29 dB of white noise power) so the breath sits
/// around -24 dB under the whole kick over its first 150 ms (measured at default Decay).
const SHELL_LEVEL: f32 = 1.5;

/// Feedback FM index at full `Detonate`. Above ~1.5 the oscillator turns chaotic.
const DETONATE_MAX_INDEX: f32 = 2.5;

/// Drive gain range and the bias that makes the curve asymmetrical.
const DRIVE_MAX_GAIN: f32 = 20.0;
const DRIVE_MAX_BIAS: f32 = 0.3;

/// Below this the envelopes are inaudible (-80 dB) and the voice goes idle.
const SILENCE: f32 = 1e-4;

#[derive(Debug)]
pub struct Kick {
    sample_rate: f32,
    // Per-sample constants for the fixed envelopes.
    pitch_coef: f32,
    beater_coef: f32,
    beater_attack_step: f32,
    shell_attack_step: f32,

    active: bool,
    velocity: f32,
    phase: f32,
    prev_osc: f32,
    mode_phases: [f32; MODES.len()],
    mode_envs: [f32; MODES.len()],
    pitch_env: f32,
    amp_env: f32,
    beater_ramp: f32,
    beater_env: f32,
    shell_ramp: f32,
    shell_env: f32,

    noise: Noise,
    beater_filter: BandPass,
    shell_filter: BandPass,
    dc: DcBlocker,
}

impl Kick {
    pub fn new(sample_rate: f32) -> Self {
        let mut kick = Self {
            sample_rate,
            pitch_coef: 0.0,
            beater_coef: 0.0,
            beater_attack_step: 0.0,
            shell_attack_step: 0.0,
            active: false,
            velocity: 0.0,
            phase: 0.0,
            prev_osc: 0.0,
            mode_phases: [0.0; MODES.len()],
            mode_envs: [0.0; MODES.len()],
            pitch_env: 0.0,
            amp_env: 0.0,
            beater_ramp: 0.0,
            beater_env: 0.0,
            shell_ramp: 0.0,
            shell_env: 0.0,
            noise: Noise::new(0x6b69_636b),
            beater_filter: BandPass::default(),
            shell_filter: BandPass::default(),
            dc: DcBlocker::default(),
        };
        kick.set_sample_rate(sample_rate);
        kick
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.pitch_coef = decay_coef(PITCH_TAU_S, sample_rate);
        self.beater_coef = decay_coef(BEATER_TAU_S, sample_rate);
        self.beater_attack_step = 1.0 / (BEATER_ATTACK_S * sample_rate);
        self.beater_filter.set(BEATER_HZ, BEATER_Q, sample_rate);
        self.shell_attack_step = 1.0 / (SHELL_ATTACK_S * sample_rate);
        self.shell_filter.set(SHELL_HZ, SHELL_Q, sample_rate);
        self.dc.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.amp_env = 0.0;
        self.beater_env = 0.0;
        self.shell_env = 0.0;
        self.beater_filter.reset();
        self.shell_filter.reset();
        self.dc.reset();
    }

    /// Restarts the voice (monophonic, like a hardware channel).
    pub fn trigger(&mut self, velocity: f32) {
        self.active = true;
        self.velocity = velocity;
        self.phase = 0.0;
        self.prev_osc = 0.0;
        self.mode_phases = [0.0; MODES.len()];
        self.mode_envs = [1.0; MODES.len()];
        self.pitch_env = 1.0;
        self.amp_env = 1.0;
        self.beater_ramp = 0.0;
        self.beater_env = 1.0;
        self.shell_ramp = 0.0;
        self.shell_env = 1.0;
        self.beater_filter.reset();
        self.shell_filter.reset();
    }

    /// Renders one sample. `decay`, `drive` and `detonate` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, drive: f32, detonate: f32) -> f32 {
        if !self.active {
            return 0.0;
        }

        // Pitch: f(t) = f_end + (f_start - f_end) * e^(-t / tau_p)
        let freq = PITCH_END_HZ + (PITCH_START_HZ - PITCH_END_HZ) * self.pitch_env;
        self.pitch_env *= self.pitch_coef;
        let phase_inc = TAU * freq / self.sample_rate;

        // Exponential mapping so the knob feels even from 40 ms to 1.5 s.
        let decay_s = DECAY_MIN_S * (DECAY_MAX_S / DECAY_MIN_S).powf(decay);

        // Fundamental with feedback FM: the previous output modulates the phase.
        let beta = detonate * DETONATE_MAX_INDEX;
        let osc = (self.phase + beta * self.prev_osc).sin();
        self.prev_osc = osc;
        self.phase = (self.phase + phase_inc) % TAU;
        let mut body = osc * self.amp_env;
        self.amp_env *= decay_coef(decay_s, self.sample_rate);

        // Higher membrane modes follow the same pitch drop but die out faster.
        for (k, &(ratio, amp, decay_ratio)) in MODES.iter().enumerate() {
            body += self.mode_phases[k].sin() * amp * self.mode_envs[k];
            self.mode_phases[k] = (self.mode_phases[k] + phase_inc * ratio) % TAU;
            self.mode_envs[k] *= decay_coef(decay_s * decay_ratio, self.sample_rate);
        }

        let white = self.noise.next_sample();

        // Shell breath: same ramp-then-decay shape, slower and much lower.
        self.shell_ramp = (self.shell_ramp + self.shell_attack_step).min(1.0);
        body += self.shell_filter.process(white) * self.shell_ramp * self.shell_env * SHELL_LEVEL;
        let shell_tau = (decay_s * SHELL_DECAY_RATIO).clamp(SHELL_TAU_MIN_S, SHELL_TAU_MAX_S);
        self.shell_env *= decay_coef(shell_tau, self.sample_rate);

        // Beater: linear attack ramp into an exponential decay. Harder hits are
        // brighter, so the beater scales with velocity again on top of the body.
        self.beater_ramp = (self.beater_ramp + self.beater_attack_step).min(1.0);
        let beater = self.beater_filter.process(white)
            * self.beater_ramp
            * self.beater_env
            * BEATER_LEVEL
            * self.velocity;
        self.beater_env *= self.beater_coef;

        let out = self.dc.process(drive_shaper((body + beater) * self.velocity, drive));

        if self.amp_env < SILENCE && self.beater_env < SILENCE {
            self.active = false;
        }
        out
    }
}

/// Per-sample multiplier for an exponential decay with time constant `tau_s`.
fn decay_coef(tau_s: f32, sample_rate: f32) -> f32 {
    (-1.0 / (tau_s * sample_rate)).exp()
}

/// `(tanh(g*x + b) - tanh(b)) / (1 + tanh(b))`: the bias adds even harmonics,
/// subtracting `tanh(b)` keeps 0 -> 0, and the divisor bounds the output to [-1, 1].
/// The gain is quadratic in `drive` so low settings stay nearly clean.
fn drive_shaper(x: f32, drive: f32) -> f32 {
    let gain = 1.0 + drive * drive * (DRIVE_MAX_GAIN - 1.0);
    let bias = drive * DRIVE_MAX_BIAS;
    let tb = bias.tanh();
    ((gain * x + bias).tanh() - tb) / (1.0 + tb)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(kick: &mut Kick, n: usize, decay: f32, drive: f32, detonate: f32) -> Vec<f32> {
        (0..n).map(|_| kick.next_sample(decay, drive, detonate)).collect()
    }

    #[test]
    fn silent_until_triggered() {
        let mut kick = Kick::new(SR);
        assert!(render(&mut kick, 512, 0.5, 0.5, 0.5).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(drive, detonate) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let mut kick = Kick::new(SR);
            kick.trigger(1.0);
            let out = render(&mut kick, SR as usize, 1.0, drive, detonate);
            assert!(out.iter().any(|&s| s.abs() > 0.1), "no signal at {drive}/{detonate}");
            // Re-centering a near-square shaped wave makes the DC blocker overshoot
            // the shaper's [-1, 1] a little; the master clipper handles final limiting.
            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.5));
        }
    }

    #[test]
    fn short_decay_goes_idle() {
        let mut kick = Kick::new(SR);
        kick.trigger(1.0);
        render(&mut kick, SR as usize, 0.0, 0.0, 0.0);
        assert!(!kick.active);
    }

    #[test]
    fn longer_decay_keeps_more_tail() {
        let tail_energy = |decay: f32| {
            let mut kick = Kick::new(SR);
            kick.trigger(1.0);
            let out = render(&mut kick, SR as usize / 2, decay, 0.0, 0.0);
            out[SR as usize / 4..].iter().map(|s| s * s).sum::<f32>()
        };
        assert!(tail_energy(1.0) > 10.0 * tail_energy(0.2));
    }

    #[test]
    fn pitch_drops() {
        // Compare the period (downward zero crossing to the next) at the start
        // and at the end of the hit. Skip the first ms where the beater sits.
        let mut kick = Kick::new(SR);
        kick.trigger(1.0);
        let out = render(&mut kick, SR as usize / 2, 1.0, 0.0, 0.0);
        let downs: Vec<usize> = (49..out.len())
            .filter(|&n| out[n - 1] > 0.0 && out[n] <= 0.0)
            .collect();
        let early = downs[1] - downs[0];
        let late = downs[downs.len() - 1] - downs[downs.len() - 2];
        assert!((early as f32) < 0.85 * late as f32, "early {early} vs late {late}");
    }

    #[test]
    fn beater_ramps_in() {
        let mut kick = Kick::new(SR);
        kick.trigger(1.0);
        kick.next_sample(0.4, 0.0, 0.0);
        assert!(kick.beater_ramp < 0.05);
        render(&mut kick, (SR * BEATER_ATTACK_S) as usize, 0.4, 0.0, 0.0);
        assert_eq!(kick.beater_ramp, 1.0);
    }
}

