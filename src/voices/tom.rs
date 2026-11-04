//! Tom core shared by the High and Low Tom: a pitch-dropped, softened triangle
//! fundamental, a slightly detuned resonant head that beats against it, three
//! rough, faster-dying membrane modes, all gently saturated; a band of noisy
//! "skin" above them, a shell push that swells and holds under the note for
//! weight, the shared stick contact, a slap and some air.
//! Each tom adds its own effect (`Dislocate`, `Sub-Mutate`) on top of [`Hit`].

use std::f32::consts::TAU;

use super::{BandPass, Noise, Stick, Variation};

/// Per-drum tuning, measured on the reference toms.
#[derive(Debug, Clone, Copy)]
pub struct Tuning {
    /// Settled fundamental once the pitch drop is over.
    pub pitch_hz: f32,
    /// Frequency ratio and level of the resonant head: a few Hz apart from the
    /// batter head, so the note slowly beats like a real two-headed tom.
    pub head2_ratio: f32,
    pub head2_gain: f32,
    /// (frequency ratio, amplitude, decay time relative to the fundamental).
    pub modes: [(f32, f32, f32); 3],
    /// Decay time constant of the fundamental mapped by `Decay`.
    pub decay_s: (f32, f32),
    pub stick_tock_hz: f32,
    pub stick_level: f32,
    pub shell_hz: f32,
    pub shell_level: f32,
    /// Level of the skin: the upper membrane modes, rendered as a noise band.
    pub skin_level: f32,
    /// Head slap: the mid-range crack right after the stick.
    pub slap_hz: f32,
    pub slap_level: f32,
    /// Air: the dense crackle of the highest head modes, a longer noise tail.
    pub air_level: f32,
    /// Saturation of the tonal part: tanh(g*x)/g keeps unity gain for small
    /// signals, squashes the peak of the hit and adds integer harmonics (thickness).
    pub drive: f32,
    pub seed: u32,
}

/// Pitch drop depth (start frequency / settled frequency - 1) mapped by `Tension`:
/// a few cents of bend on a slack rock tom up to a full octave.
const BEND_DEPTH: (f32, f32) = (0.03, 1.0);
/// More tension also drops faster.
const BEND_TAU_S: (f32, f32) = (0.050, 0.020);
/// A full-velocity hit is the reference tom. Softer hits:
/// - bend less: the head's tension, hence its pitch, rises with the square of
///   its displacement, so the bend depth follows `v^VEL_BEND_EXP` (as the kick);
/// - excite fewer upper modes: the membrane modes and the skin follow
///   `v^VEL_MODE_EXP` on top of the velocity gain;
/// - saturate less: the tonal tanh sees `v^VEL_DRIVE_SHARE` of the velocity and
///   the rest is applied after it, so the accent still sounds louder through it.
///   Less than the kick's share: the low tom's tanh runs deep in saturation, where
///   only the gain after it remains (0.7^0.75: -2.3 dB).
const VEL_BEND_EXP: f32 = 1.5;
const VEL_MODE_EXP: f32 = 1.0;
const VEL_DRIVE_SHARE: f32 = 0.25;

/// Humanized hits (`Variation`, unit deviation at full Randomness): the note and
/// its bend shift by a few cents, the ring time by a few percent, and `tone` is
/// where the stick lands: towards the edge the membrane modes and the skin ring
/// more and the shell pushes less air than at the centre (as the snare).
const VAR_PITCH_CENTS: f32 = 5.0;
const VAR_DECAY: f32 = 0.05;
const VAR_MODES: f32 = 0.30;
const VAR_PUSH: f32 = 0.15;

/// The fundamental swells for a few ms after the stick instead of starting on a
/// spike (an instant peak is what makes a drum sound like a bongo).
const ATTACK_S: f32 = 0.004;
const MODE_ATTACK_S: f32 = 0.0015;

/// One-pole low-pass on the triangle, tracking the pitch: its 3rd harmonic
/// drops to about -25 dB, so it sounds nearly sinusoidal but keeps an edge.
const TRI_LP_RATIO: f32 = 2.0;
/// Brings the filtered triangle's fundamental back to an amplitude of ~1
/// (8/pi^2 for the triangle, -1 dB for the low-pass).
const TRI_GAIN: f32 = 1.38;

/// Roughness of the membrane modes: their amplitude is modulated by noise
/// low-passed at this rate by two one-poles (normalized to unit deviation; one
/// pole lets too much hiss through the normalization), which spreads each
/// line into a narrow band. Stable sine modes are what sound like a chime.
const ROUGH_HZ: f32 = 150.0;
const ROUGH_DEPTH: f32 = 0.6;

/// Shell push: band-passed noise around the note that swells for a few ms and
/// holds under it, like the snare's (weight without another note).
const SHELL_Q: f32 = 0.7;
const SHELL_ATTACK_S: f32 = 0.005;
const SHELL_DECAY_RATIO: f32 = 0.3;
const SHELL_TAU_S: (f32, f32) = (0.040, 0.120);

/// Skin: the upper membrane modes are too dense to hear one by one, so they
/// are a noise band centred this many times above the (bending) fundamental.
const SKIN_RATIO: f32 = 4.0;
const SKIN_Q: f32 = 0.7;
const SKIN_DECAY_RATIO: f32 = 0.25;
const SKIN_TAU_S: (f32, f32) = (0.030, 0.090);

/// A tom head is softer than a snare's: the shared stick click is darkened.
const STICK_LP_HZ: f32 = 4_000.0;

/// Head slap: band-passed noise, a quick ramp then a short decay.
const SLAP_Q: f32 = 0.8;
const SLAP_ATTACK_S: f32 = 0.0005;
const SLAP_TAU_S: f32 = 0.020;

const AIR_HZ: f32 = 3_000.0;
const AIR_Q: f32 = 1.2;
const AIR_TAU_S: f32 = 0.030;

/// Coefficients that depend on the knobs are refreshed every 16 samples.
const CONTROL_PERIOD: u32 = 16;
/// Below this the envelopes are inaudible (-80 dB) and the voice goes idle.
const SILENCE: f32 = 1e-4;

/// One sample of the tom, split so each tom can process its layers.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hit {
    /// Fundamental, resonant head and membrane modes.
    pub tonal: f32,
    /// Stick contact, head slap, air, skin and shell push.
    pub attack: f32,
    /// Envelope of the fundamental, velocity included.
    pub amp: f32,
    /// Fundamental phase in [0, 1) and its per-sample increment.
    pub phase: f32,
    pub inc: f32,
    /// The fundamental cycle restarted during this sample.
    pub wrapped: bool,
}

#[derive(Debug)]
pub struct Tom {
    tuning: Tuning,
    sample_rate: f32,
    attack_step: f32,
    mode_attack_step: f32,
    shell_attack_step: f32,
    slap_attack_step: f32,
    slap_coef: f32,
    rough_a: f32,
    rough_norm: f32,
    stick_lp_a: f32,
    air_coef: f32,

    // Knob-dependent coefficients, refreshed at control rate.
    control_counter: u32,
    amp_coef: f32,
    mode_coefs: [f32; 3],
    shell_coef: f32,
    skin_coef: f32,
    bend_coef: f32,
    bend_depth: f32,
    tri_lp_a: f32,

    active: bool,
    velocity: f32,
    /// Velocity tone of the current hit: bend depth scale, upper modes gain, and
    /// the velocity gain before and after the tonal tanh.
    bend_scale: f32,
    mode_vel: f32,
    drive_in: f32,
    drive_out: f32,
    /// Humanized deviations of the current hit: pitch ratio, ring time scale and
    /// shell push gain (`tone` also scales `mode_vel`).
    pitch_ratio: f32,
    decay_var: f32,
    push_gain: f32,
    phase: f32,
    head2_phase: f32,
    mode_phases: [f32; 3],
    tri_lp: f32,
    bend_env: f32,
    amp_env: f32,
    ramp: f32,
    mode_envs: [f32; 3],
    mode_ramp: f32,
    shell_ramp: f32,
    shell_env: f32,
    slap_ramp: f32,
    slap_env: f32,
    skin_env: f32,
    rough: [[f32; 2]; 3],
    stick_lp: f32,
    air_env: f32,

    noise: Noise,
    rough_noise: Noise,
    stick: Stick,
    /// Two band-passes in series each (-12 dB/octave), so the noise layers do
    /// not leak hiss into the top end.
    shell_filter: [BandPass; 2],
    slap_filter: [BandPass; 2],
    air_filter: [BandPass; 2],
    skin_filter: [BandPass; 2],
}

impl Tom {
    pub fn new(tuning: Tuning, sample_rate: f32) -> Self {
        let mut tom = Self {
            tuning,
            sample_rate,
            attack_step: 0.0,
            mode_attack_step: 0.0,
            shell_attack_step: 0.0,
            slap_attack_step: 0.0,
            slap_coef: 0.0,
            rough_a: 0.0,
            rough_norm: 0.0,
            stick_lp_a: 0.0,
            air_coef: 0.0,
            control_counter: 0,
            amp_coef: 0.0,
            mode_coefs: [0.0; 3],
            shell_coef: 0.0,
            skin_coef: 0.0,
            bend_coef: 0.0,
            bend_depth: 0.0,
            tri_lp_a: 0.0,
            active: false,
            velocity: 0.0,
            bend_scale: 1.0,
            mode_vel: 1.0,
            drive_in: 0.0,
            drive_out: 0.0,
            pitch_ratio: 1.0,
            decay_var: 1.0,
            push_gain: 1.0,
            phase: 0.0,
            head2_phase: 0.0,
            mode_phases: [0.0; 3],
            tri_lp: 0.0,
            bend_env: 0.0,
            amp_env: 0.0,
            ramp: 0.0,
            mode_envs: [0.0; 3],
            mode_ramp: 0.0,
            shell_ramp: 0.0,
            shell_env: 0.0,
            slap_ramp: 0.0,
            slap_env: 0.0,
            skin_env: 0.0,
            rough: [[0.0; 2]; 3],
            stick_lp: 0.0,
            air_env: 0.0,
            noise: Noise::new(tuning.seed),
            rough_noise: Noise::new(tuning.seed ^ 0x5a5a_5a5a),
            stick: Stick::new(tuning.stick_tock_hz),
            shell_filter: Default::default(),
            slap_filter: Default::default(),
            air_filter: Default::default(),
            skin_filter: Default::default(),
        };
        tom.set_sample_rate(sample_rate);
        tom
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.attack_step = 1.0 / (ATTACK_S * sample_rate);
        self.mode_attack_step = 1.0 / (MODE_ATTACK_S * sample_rate);
        self.shell_attack_step = 1.0 / (SHELL_ATTACK_S * sample_rate);
        for bp in self.shell_filter.iter_mut() {
            bp.set(self.tuning.shell_hz, SHELL_Q, sample_rate);
        }
        self.slap_attack_step = 1.0 / (SLAP_ATTACK_S * sample_rate);
        self.slap_coef = decay_coef(SLAP_TAU_S, sample_rate);
        for bp in self.slap_filter.iter_mut() {
            bp.set(self.tuning.slap_hz, SLAP_Q, sample_rate);
        }
        self.rough_a = 1.0 - (-TAU * ROUGH_HZ / sample_rate).exp();
        // Two one-poles (pole p = 1 - a) pass a fraction a^4 (1 + p^2) / (1 - p^2)^3
        // of the noise power; uniform noise has a variance of 1/3.
        let a = self.rough_a;
        let p2 = (1.0 - a) * (1.0 - a);
        let power = a.powi(4) * (1.0 + p2) / (1.0 - p2).powi(3);
        self.rough_norm = (3.0 / power).sqrt();
        self.air_coef = decay_coef(AIR_TAU_S, sample_rate);
        for bp in self.air_filter.iter_mut() {
            bp.set(AIR_HZ, AIR_Q, sample_rate);
        }
        self.stick_lp_a = 1.0 - (-TAU * STICK_LP_HZ / sample_rate).exp();
        self.stick.set_sample_rate(sample_rate);
        self.control_counter = 0;
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.amp_env = 0.0;
        self.mode_envs = [0.0; 3];
        self.shell_env = 0.0;
        self.slap_env = 0.0;
        self.tri_lp = 0.0;
        self.stick.reset();
        self.air_env = 0.0;
        self.skin_env = 0.0;
        let filters = self
            .shell_filter
            .iter_mut()
            .chain(self.slap_filter.iter_mut())
            .chain(self.skin_filter.iter_mut());
        for bp in filters.chain(self.air_filter.iter_mut()) {
            bp.reset();
        }
        self.stick_lp = 0.0;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Strikes the tom: a machine hit. A hit while it still rings keeps the
    /// phases running and swells from the current level, so fills never click.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// Strikes the tom with a humanized hit's deviations.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        // Velocity and stick position both set how much the upper modes ring.
        let mode_vel =
            velocity.powf(VEL_MODE_EXP) * (1.0 + VAR_MODES * variation.tone).max(0.0);
        if self.active {
            let scale = self.velocity / velocity.max(1e-3);
            self.ramp = (self.amp_env * self.ramp * scale).min(1.0);
            let mode_scale = scale * self.mode_vel / mode_vel.max(1e-3);
            self.mode_ramp = (self.mode_envs[0] * self.mode_ramp * mode_scale).min(1.0);
        } else {
            self.phase = 0.0;
            self.head2_phase = 0.0;
            self.mode_phases = [0.0; 3];
            self.tri_lp = 0.0;
            self.ramp = 0.0;
            self.mode_ramp = 0.0;
            for bp in self
                .shell_filter
                .iter_mut()
                .chain(self.skin_filter.iter_mut())
            {
                bp.reset();
            }
        }
        self.active = true;
        self.velocity = velocity;
        self.bend_scale = velocity.powf(VEL_BEND_EXP);
        self.mode_vel = mode_vel;
        self.pitch_ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        self.decay_var = (1.0 + VAR_DECAY * variation.decay).max(0.5);
        self.push_gain = (1.0 - VAR_PUSH * variation.tone).max(0.0);
        self.drive_in = velocity.powf(VEL_DRIVE_SHARE);
        self.drive_out = velocity.powf(1.0 - VEL_DRIVE_SHARE);
        self.bend_env = 1.0;
        self.amp_env = 1.0;
        self.mode_envs = [1.0; 3];
        self.shell_ramp = 0.0;
        self.shell_env = 1.0;
        self.slap_ramp = 0.0;
        self.slap_env = 1.0;
        self.air_env = 1.0;
        self.skin_env = 1.0;
        self.stick.strike(velocity, self.sample_rate);
        // Pick up the knobs of this hit straight away.
        self.control_counter = 0;
    }

    /// Renders one sample. `decay` and `tension` are normalized 0..1;
    /// `mode_gain` scales the membrane modes and `decay_scale` the ring time,
    /// for the effects that reshape the drum.
    pub fn next_hit(&mut self, decay: f32, tension: f32, mode_gain: f32, decay_scale: f32) -> Hit {
        if !self.active {
            return Hit::default();
        }
        let t = &self.tuning;
        let sr = self.sample_rate;

        if self.control_counter == 0 {
            let decay_s = exp_map(t.decay_s, decay) * decay_scale * self.decay_var;
            self.amp_coef = decay_coef(decay_s, sr);
            for (coef, &(_, _, ratio)) in self.mode_coefs.iter_mut().zip(&t.modes) {
                *coef = decay_coef(decay_s * ratio, sr);
            }
            let shell_tau = (decay_s * SHELL_DECAY_RATIO).clamp(SHELL_TAU_S.0, SHELL_TAU_S.1);
            self.shell_coef = decay_coef(shell_tau, sr);
            self.bend_coef = decay_coef(exp_map(BEND_TAU_S, tension), sr);
            self.bend_depth = exp_map(BEND_DEPTH, tension) * self.bend_scale;
            let freq = t.pitch_hz * self.pitch_ratio * (1.0 + self.bend_depth * self.bend_env);
            let skin_tau = (decay_s * SKIN_DECAY_RATIO).clamp(SKIN_TAU_S.0, SKIN_TAU_S.1);
            self.skin_coef = decay_coef(skin_tau, sr);
            for bp in self.skin_filter.iter_mut() {
                bp.set(freq * SKIN_RATIO, SKIN_Q, sr);
            }
            let cutoff = TRI_LP_RATIO * freq;
            self.tri_lp_a = 1.0 - (-TAU * cutoff / sr).exp();
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        // Pitch: f(t) = f0 * ratio * (1 + depth * e^(-t / tau_bend))
        let freq = t.pitch_hz * self.pitch_ratio * (1.0 + self.bend_depth * self.bend_env);
        self.bend_env *= self.bend_coef;
        let inc = freq / sr;

        let tri = triangle(self.phase);
        self.phase += inc;
        let wrapped = self.phase >= 1.0;
        if wrapped {
            self.phase -= 1.0;
        }
        self.tri_lp += self.tri_lp_a * (tri - self.tri_lp);
        let head2 = (TAU * self.head2_phase).sin();
        self.head2_phase = (self.head2_phase + inc * t.head2_ratio).fract();

        self.ramp = (self.ramp + self.attack_step).min(1.0);
        let env = self.amp_env * self.ramp;
        let amp = env * self.velocity;
        self.amp_env *= self.amp_coef;
        let mut tonal = (self.tri_lp * TRI_GAIN + head2 * t.head2_gain) * env * self.drive_in;

        // Higher membrane modes follow the same pitch drop but die out faster,
        // each with its own rough amplitude.
        self.mode_ramp = (self.mode_ramp + self.mode_attack_step).min(1.0);
        let mode_amp = self.mode_ramp * self.drive_in * self.mode_vel * mode_gain;
        for k in 0..3 {
            let (ratio, gain, _) = t.modes[k];
            let lp = &mut self.rough[k];
            lp[0] += self.rough_a * (self.rough_noise.next_sample() - lp[0]);
            lp[1] += self.rough_a * (lp[0] - lp[1]);
            let rough = 1.0 + ROUGH_DEPTH * (lp[1] * self.rough_norm).clamp(-1.5, 1.5);
            tonal +=
                (TAU * self.mode_phases[k]).sin() * gain * self.mode_envs[k] * mode_amp * rough;
            self.mode_phases[k] = (self.mode_phases[k] + inc * ratio).fract();
            self.mode_envs[k] *= self.mode_coefs[k];
        }

        let white = self.noise.next_sample();
        self.stick_lp += self.stick_lp_a * (self.stick.process(white) - self.stick_lp);
        let stick = self.stick_lp * t.stick_level;
        self.shell_ramp = (self.shell_ramp + self.shell_attack_step).min(1.0);
        let shell = series(&mut self.shell_filter, white)
            * self.shell_ramp
            * self.shell_env
            * t.shell_level
            * self.push_gain;
        self.shell_env *= self.shell_coef;
        self.slap_ramp = (self.slap_ramp + self.slap_attack_step).min(1.0);
        // Skin rides on the shell's ramp.
        let skin = series(&mut self.skin_filter, white)
            * self.shell_ramp
            * self.skin_env
            * t.skin_level
            * self.mode_vel;
        self.skin_env *= self.skin_coef;
        let slap =
            series(&mut self.slap_filter, white) * self.slap_ramp * self.slap_env * t.slap_level;
        self.slap_env *= self.slap_coef;
        // Air rides on the slap's ramp.
        let air = series(&mut self.air_filter, white) * self.slap_ramp * self.air_env * t.air_level;
        self.air_env *= self.air_coef;

        if self.amp_env < SILENCE && self.shell_env < SILENCE && !self.stick.in_contact() {
            self.active = false;
        }

        Hit {
            tonal: (t.drive * tonal).tanh() / t.drive * self.drive_out,
            attack: (stick + shell + skin + slap + air) * self.velocity,
            amp,
            phase: self.phase,
            inc,
            wrapped,
        }
    }
}

fn series(filters: &mut [BandPass; 2], x: f32) -> f32 {
    let y = filters[0].process(x);
    filters[1].process(y)
}

/// Triangle starting at 0 and rising, like a sine: `phase` in [0, 1).
pub fn triangle(phase: f32) -> f32 {
    if phase < 0.25 {
        4.0 * phase
    } else if phase < 0.75 {
        2.0 - 4.0 * phase
    } else {
        4.0 * phase - 4.0
    }
}

/// Exponential knob mapping between `range.0` and `range.1`.
pub fn exp_map(range: (f32, f32), x: f32) -> f32 {
    range.0 * (range.1 / range.0).powf(x)
}

/// Per-sample multiplier for an exponential decay with time constant `tau_s`.
pub fn decay_coef(tau_s: f32, sample_rate: f32) -> f32 {
    (-1.0 / (tau_s * sample_rate)).exp()
}

#[cfg(test)]
mod tests {
    use super::super::high_tom::TUNING;
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn full_velocity_is_the_reference_tone() {
        let mut tom = Tom::new(TUNING, SR);
        tom.trigger(1.0);
        assert_eq!([tom.bend_scale, tom.mode_vel, tom.drive_in, tom.drive_out], [1.0; 4]);
    }

    #[test]
    fn softer_hits_bend_less() {
        // Mean pitch over the first 20 ms, from the fundamental's increment.
        let early_hz = |velocity: f32| {
            let mut tom = Tom::new(TUNING, SR);
            tom.trigger(velocity);
            let n = (0.020 * SR) as usize;
            (0..n).map(|_| tom.next_hit(0.4, 1.0, 1.0, 1.0).inc).sum::<f32>() * SR / n as f32
        };
        let [soft, normal, hard] = [0.25, 0.7, 1.0].map(early_hz);
        println!("first 20 ms: {soft:.0} < {normal:.0} < {hard:.0} Hz");
        assert!(soft < normal && normal < hard);
        assert!(hard > 1.3 * soft);
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = Tom::new(TUNING, SR);
        let mut varied = Tom::new(TUNING, SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        for _ in 0..4_800 {
            let (a, b) = (plain.next_hit(0.4, 0.5, 1.0, 1.0), varied.next_hit(0.4, 0.5, 1.0, 1.0));
            assert_eq!((a.tonal, a.attack), (b.tonal, b.attack));
        }
    }

    #[test]
    fn variation_shifts_pitch_ring_time_and_modes() {
        let hit = |v: f32| {
            let mut tom = Tom::new(TUNING, SR);
            tom.trigger_with(1.0, Variation { pitch: v, decay: v, tone: v });
            tom
        };
        let (up, down) = (hit(1.0), hit(-1.0));
        let cents = 1200.0 * (up.pitch_ratio / down.pitch_ratio).log2();
        assert!((cents - 2.0 * VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        assert!(up.decay_var > 1.0 && down.decay_var < 1.0);
        // Towards the edge: more modes, less shell push.
        assert!(up.mode_vel > down.mode_vel && up.push_gain < down.push_gain);
    }

    #[test]
    fn rehit_keeps_the_modes_level() {
        // Ringing softly, hit hard: the modes restart from the amplitude they had
        // (in the tanh's linear range, where the gains before and after multiply).
        let level = |tom: &Tom| tom.mode_envs[0] * tom.mode_ramp * tom.velocity * tom.mode_vel;
        let mut tom = Tom::new(TUNING, SR);
        tom.trigger(0.3);
        for _ in 0..(0.050 * SR) as usize {
            tom.next_hit(0.6, 0.5, 1.0, 1.0);
        }
        let before = level(&tom);
        tom.trigger(1.0);
        let after = level(&tom);
        assert!((after - before).abs() < 1e-3 * before, "{after} vs {before}");
    }
}
