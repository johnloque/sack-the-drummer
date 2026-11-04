//! Kick: acoustic-style bass drum. A pitch-dropped fundamental with a two-stage
//! decay (the damped batter head, then the faint ring of the resonant head), a
//! second partial near 2x that gives the round "poc" of a hard hit, a felt beater
//! (a click, then a broad slap on the head), a low shell-resonance breath,
//! feedback FM (`Detonate`) and an asymmetrical tanh waveshaper (`Drive`). With
//! both of those at 0 the kick stays clean.

use std::f32::consts::TAU;

use super::{asym_tanh, BandPass, DcBlocker, Noise, Variation};

/// Pitch sweep of the fundamental: the reference falls from ~58 to ~41 Hz within
/// 20 ms, then holds (a low 22" kick).
const PITCH_START_HZ: f32 = 110.0;
const PITCH_END_HZ: f32 = 41.0;
const PITCH_TAU_S: f32 = 0.012;

/// Partials above the fundamental, following its pitch drop:
/// (frequency ratio, amplitude, decay time relative to the fundamental's).
/// The reference has one near 2x, only ~2 dB under the fundamental on the hit,
/// ~10 dB under it after 20 ms.
const MODES: [(f32, f32, f32); 1] = [(2.1, 0.8, 0.8)];

/// The beater pushes the head in over a few ms before it swings back.
const BODY_ATTACK_S: f32 = 0.003;

/// Decay time constant of the damped head, mapped by `Decay` (pillow-damped rock
/// kick -> rave 808).
const DECAY_MIN_S: f32 = 0.020;
const DECAY_MAX_S: f32 = 1.5;
/// The resonant head keeps ringing faintly after the damped hit.
const RING_LEVEL: f32 = 0.15;
const RING_DECAY_RATIO: f32 = 3.0;

/// Beater click: band-passed noise with a short attack ramp instead of a hard edge.
const BEATER_HZ: f32 = 3_000.0;
const BEATER_Q: f32 = 0.7;
const BEATER_ATTACK_S: f32 = 0.0002;
const BEATER_TAU_S: f32 = 0.0008;
const BEATER_LEVEL: f32 = 0.7;
/// Then the felt slapping the head: broad noise from 1 to 8 kHz, down 20 dB
/// after ~30 ms (the reference's 2.5-16 kHz bands sit ~40 dB under the low end).
const SLAP_HZ: f32 = 3_000.0;
const SLAP_Q: f32 = 0.35;
const SLAP_TAU_S: f32 = 0.012;
const SLAP_LEVEL: f32 = 0.22;

/// Shell breath: resonant low band-passed noise (air in the shell / resonant head),
/// filling the 150-400 Hz band (~-17 dB under the low end, as on the reference).
/// Its decay follows `Decay` but stays short so long 808 settings do not hiss.
/// Two band-passes in series, so its skirts stay out of the 400 Hz-2.5 kHz band.
const SHELL_HZ: f32 = 160.0;
const SHELL_Q: f32 = 2.5;
const SHELL_ATTACK_S: f32 = 0.003;
const SHELL_DECAY_RATIO: f32 = 0.5;
const SHELL_TAU_MIN_S: f32 = 0.040;
const SHELL_TAU_MAX_S: f32 = 0.150;
/// Compensates the narrow band-passes' loss of white noise power.
const SHELL_LEVEL: f32 = 2.5;

/// Feedback FM index at full `Detonate`. Above ~1.5 the oscillator turns chaotic.
const DETONATE_MAX_INDEX: f32 = 2.5;

/// Drive gain range and the bias that makes the curve asymmetrical.
const DRIVE_MAX_GAIN: f32 = 20.0;
const DRIVE_MAX_BIAS: f32 = 0.3;

/// A full-velocity hit is the reference kick. Softer hits:
/// - sweep less: the head's tension, hence its pitch, rises with the square of
///   its displacement, so the sweep depth follows `v^VEL_PITCH_EXP` (softened
///   from 2 so normal hits keep some punch);
/// - lose the round "poc" partial, which follows `v^VEL_MODE_EXP`;
/// - saturate less: the shaper sees `v^VEL_DRIVE_SHARE` of the velocity and the
///   rest is applied after it, so the accent still sounds louder through the
///   tanh, even at full Drive.
const VEL_PITCH_EXP: f32 = 1.5;
const VEL_MODE_EXP: f32 = 1.0;
const VEL_DRIVE_SHARE: f32 = 0.5;

/// Humanized hits (`Variation`, unit deviation at full Randomness): the whole
/// sweep shifts by a few cents, the ring time by a few percent, and the beater's
/// contact (`tone`) brightens or softens the beater and slap, and a little the
/// "poc" partial.
const VAR_PITCH_CENTS: f32 = 4.0;
const VAR_DECAY: f32 = 0.05;
const VAR_ATTACK: f32 = 0.25;
const VAR_MODE: f32 = 0.15;

/// Below this the envelopes are inaudible (-80 dB) and the voice goes idle.
const SILENCE: f32 = 1e-4;

#[derive(Debug)]
pub struct Kick {
    sample_rate: f32,
    // Per-sample constants for the fixed envelopes.
    pitch_coef: f32,
    beater_coef: f32,
    beater_attack_step: f32,
    slap_coef: f32,
    shell_attack_step: f32,
    body_attack_step: f32,

    active: bool,
    velocity: f32,
    /// Velocity tone of the current hit: pitch sweep depth, "poc" partial gain,
    /// and the velocity gain before and after the shaper.
    sweep_depth: f32,
    mode_gain: f32,
    drive_in: f32,
    drive_out: f32,
    /// Humanized deviations of the current hit: pitch ratio, ring time scale and
    /// beater / slap gain.
    pitch_ratio: f32,
    decay_scale: f32,
    attack_gain: f32,
    phase: f32,
    prev_osc: f32,
    mode_phases: [f32; MODES.len()],
    mode_envs: [f32; MODES.len()],
    pitch_env: f32,
    body_ramp: f32,
    amp_env: f32,
    ring_env: f32,
    beater_ramp: f32,
    beater_env: f32,
    slap_env: f32,
    shell_ramp: f32,
    shell_env: f32,

    noise: Noise,
    beater_filter: BandPass,
    slap_filter: BandPass,
    shell_filter: [BandPass; 2],
    dc: DcBlocker,
}

impl Kick {
    pub fn new(sample_rate: f32) -> Self {
        let mut kick = Self {
            sample_rate,
            pitch_coef: 0.0,
            beater_coef: 0.0,
            beater_attack_step: 0.0,
            slap_coef: 0.0,
            shell_attack_step: 0.0,
            body_attack_step: 0.0,
            active: false,
            velocity: 0.0,
            sweep_depth: 1.0,
            mode_gain: 1.0,
            drive_in: 0.0,
            drive_out: 0.0,
            pitch_ratio: 1.0,
            decay_scale: 1.0,
            attack_gain: 1.0,
            phase: 0.0,
            prev_osc: 0.0,
            mode_phases: [0.0; MODES.len()],
            mode_envs: [0.0; MODES.len()],
            pitch_env: 0.0,
            body_ramp: 0.0,
            amp_env: 0.0,
            ring_env: 0.0,
            beater_ramp: 0.0,
            beater_env: 0.0,
            slap_env: 0.0,
            shell_ramp: 0.0,
            shell_env: 0.0,
            noise: Noise::new(0x6b69_636b),
            beater_filter: BandPass::default(),
            slap_filter: BandPass::default(),
            shell_filter: Default::default(),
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
        self.slap_coef = decay_coef(SLAP_TAU_S, sample_rate);
        self.slap_filter.set(SLAP_HZ, SLAP_Q, sample_rate);
        self.shell_attack_step = 1.0 / (SHELL_ATTACK_S * sample_rate);
        self.body_attack_step = 1.0 / (BODY_ATTACK_S * sample_rate);
        for bp in self.shell_filter.iter_mut() {
            bp.set(SHELL_HZ, SHELL_Q, sample_rate);
        }
        self.dc.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.amp_env = 0.0;
        self.ring_env = 0.0;
        self.beater_env = 0.0;
        self.slap_env = 0.0;
        self.shell_env = 0.0;
        self.beater_filter.reset();
        self.slap_filter.reset();
        self.shell_filter.iter_mut().for_each(BandPass::reset);
        self.dc.reset();
    }

    /// Restarts the voice (monophonic, like a hardware channel): a machine hit.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// Restarts the voice with a humanized hit's deviations.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        self.active = true;
        self.velocity = velocity;
        self.sweep_depth = velocity.powf(VEL_PITCH_EXP);
        self.pitch_ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        self.decay_scale = (1.0 + VAR_DECAY * variation.decay).max(0.5);
        self.attack_gain = (1.0 + VAR_ATTACK * variation.tone).max(0.0);
        self.mode_gain =
            velocity.powf(VEL_MODE_EXP) * (1.0 + VAR_MODE * variation.tone).max(0.0);
        self.drive_in = velocity.powf(VEL_DRIVE_SHARE);
        self.drive_out = velocity.powf(1.0 - VEL_DRIVE_SHARE);
        self.phase = 0.0;
        self.prev_osc = 0.0;
        self.mode_phases = [0.0; MODES.len()];
        self.mode_envs = [1.0; MODES.len()];
        self.pitch_env = 1.0;
        self.body_ramp = 0.0;
        self.amp_env = 1.0;
        self.ring_env = 1.0;
        self.beater_ramp = 0.0;
        self.beater_env = 1.0;
        self.slap_env = 1.0;
        self.shell_ramp = 0.0;
        self.shell_env = 1.0;
        self.beater_filter.reset();
        self.slap_filter.reset();
        self.shell_filter.iter_mut().for_each(BandPass::reset);
    }

    /// Renders one sample. `decay`, `drive` and `detonate` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, drive: f32, detonate: f32) -> f32 {
        if !self.active {
            return 0.0;
        }

        // Pitch: f(t) = (f_end + (f_start - f_end) * depth * e^(-t / tau_p)) * ratio
        let freq = (PITCH_END_HZ
            + (PITCH_START_HZ - PITCH_END_HZ) * self.sweep_depth * self.pitch_env)
            * self.pitch_ratio;
        self.pitch_env *= self.pitch_coef;
        let phase_inc = TAU * freq / self.sample_rate;

        // Exponential mapping so the knob feels even from 20 ms to 1.5 s.
        let decay_s = DECAY_MIN_S * (DECAY_MAX_S / DECAY_MIN_S).powf(decay) * self.decay_scale;

        // Fundamental with feedback FM: the previous output modulates the phase.
        let beta = detonate * DETONATE_MAX_INDEX;
        let osc = (self.phase + beta * self.prev_osc).sin();
        self.prev_osc = osc;
        self.phase = (self.phase + phase_inc) % TAU;
        // Damped head, then the faint ring of the resonant head.
        let ring_s = (decay_s * RING_DECAY_RATIO).min(DECAY_MAX_S);
        self.body_ramp = (self.body_ramp + self.body_attack_step).min(1.0);
        let ramp = self.body_ramp * self.body_ramp * (3.0 - 2.0 * self.body_ramp);
        let mut body =
            osc * ramp * ((1.0 - RING_LEVEL) * self.amp_env + RING_LEVEL * self.ring_env);
        self.amp_env *= decay_coef(decay_s, self.sample_rate);
        self.ring_env *= decay_coef(ring_s, self.sample_rate);

        // Higher partials follow the same pitch drop but die out faster.
        for (k, &(ratio, amp, decay_ratio)) in MODES.iter().enumerate() {
            body += self.mode_phases[k].sin() * amp * self.mode_gain * ramp * self.mode_envs[k];
            self.mode_phases[k] = (self.mode_phases[k] + phase_inc * ratio) % TAU;
            self.mode_envs[k] *= decay_coef(decay_s * decay_ratio, self.sample_rate);
        }

        let white = self.noise.next_sample();

        // Shell breath: same ramp-then-decay shape, slower and much lower.
        self.shell_ramp = (self.shell_ramp + self.shell_attack_step).min(1.0);
        let breath = self.shell_filter.iter_mut().fold(white, |x, bp| bp.process(x));
        body += breath * self.shell_ramp * self.shell_env * SHELL_LEVEL;
        let shell_tau = (decay_s * SHELL_DECAY_RATIO).clamp(SHELL_TAU_MIN_S, SHELL_TAU_MAX_S);
        self.shell_env *= decay_coef(shell_tau, self.sample_rate);

        // Beater: linear attack ramp into an exponential decay. Harder hits are
        // brighter, so the beater scales with velocity again on top of the body.
        self.beater_ramp = (self.beater_ramp + self.beater_attack_step).min(1.0);
        let beater = self.beater_filter.process(white)
            * self.beater_ramp
            * self.beater_env
            * BEATER_LEVEL
            * self.velocity
            * self.attack_gain;
        self.beater_env *= self.beater_coef;
        let slap = self.slap_filter.process(white)
            * self.slap_env
            * SLAP_LEVEL
            * self.velocity
            * self.attack_gain;
        self.slap_env *= self.slap_coef;

        let shaped = drive_shaper((body + beater + slap) * self.drive_in, drive) * self.drive_out;
        let out = self.dc.process(shaped);

        if self.ring_env < SILENCE && self.slap_env < SILENCE {
            self.active = false;
        }
        out
    }
}

/// Per-sample multiplier for an exponential decay with time constant `tau_s`.
fn decay_coef(tau_s: f32, sample_rate: f32) -> f32 {
    (-1.0 / (tau_s * sample_rate)).exp()
}

/// Asymmetrical tanh drive; the gain is quadratic in `drive` so low settings stay
/// nearly clean.
fn drive_shaper(x: f32, drive: f32) -> f32 {
    let gain = 1.0 + drive * drive * (DRIVE_MAX_GAIN - 1.0);
    asym_tanh(x, gain, drive * DRIVE_MAX_BIAS)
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

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }

    #[test]
    fn full_velocity_is_the_reference_tone() {
        let mut kick = Kick::new(SR);
        kick.trigger(1.0);
        let tone = [kick.sweep_depth, kick.mode_gain, kick.drive_in, kick.drive_out];
        assert_eq!(tone, [1.0; 4]);
    }

    #[test]
    fn softer_hits_start_lower() {
        // Mean pitch of the fundamental over the first 10 ms, from its phase (the
        // beater and slap noise blur the output's zero crossings).
        let early_hz = |velocity: f32| {
            let mut kick = Kick::new(SR);
            kick.trigger(velocity);
            let n = (0.010 * SR) as usize;
            let mut turns = 0.0;
            for _ in 0..n {
                let before = kick.phase;
                kick.next_sample(0.4, 0.0, 0.0);
                turns += (kick.phase - before).rem_euclid(TAU) / TAU;
            }
            turns * SR / n as f32
        };
        let [soft, normal, hard] = [0.25, 0.7, 1.0].map(early_hz);
        println!("first 10 ms: {soft:.0} < {normal:.0} < {hard:.0} Hz");
        assert!(soft < normal && normal < hard);
        assert!(hard > 1.4 * soft);
    }

    #[test]
    fn accent_stands_out_through_the_shaper() {
        for (drive, min_db) in [(0.0, 2.0), (1.0, 1.5)] {
            let level = |velocity: f32| {
                let mut kick = Kick::new(SR);
                kick.trigger(velocity);
                peak(&render(&mut kick, SR as usize / 4, 0.4, drive, 0.0))
            };
            let db = 20.0 * (level(1.0) / level(0.7)).log10();
            println!("drive {drive}: accent +{db:.1} dB");
            assert!(db > min_db);
        }
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = Kick::new(SR);
        let mut varied = Kick::new(SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        let a = render(&mut plain, 4_800, 0.4, 0.3, 0.2);
        assert_eq!(a, render(&mut varied, 4_800, 0.4, 0.3, 0.2));
    }

    #[test]
    fn variation_shifts_pitch_decay_and_beater() {
        let hit = |variation: Variation| {
            let mut kick = Kick::new(SR);
            kick.trigger_with(1.0, variation);
            kick
        };
        let up = Variation { pitch: 1.0, decay: 1.0, tone: 1.0 };
        let down = Variation { pitch: -1.0, decay: -1.0, tone: -1.0 };
        let (up, down) = (hit(up), hit(down));
        // One unit deviation: VAR_PITCH_CENTS each way.
        let cents = 1200.0 * (up.pitch_ratio / down.pitch_ratio).log2();
        assert!((cents - 2.0 * VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        assert!(up.decay_scale > 1.0 && down.decay_scale < 1.0);
        assert!(up.attack_gain > 1.0 && down.attack_gain < 1.0);
        assert!(up.mode_gain > down.mode_gain);
    }

    #[test]
    fn beater_ramps_in() {
        let mut kick = Kick::new(SR);
        kick.trigger(1.0);
        kick.next_sample(0.4, 0.0, 0.0);
        assert!(kick.beater_ramp < 0.2);
        render(&mut kick, (SR * BEATER_ATTACK_S) as usize, 0.4, 0.0, 0.0);
        assert_eq!(kick.beater_ramp, 1.0);
    }
}

