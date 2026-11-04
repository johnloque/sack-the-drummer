//! Snare: one stick excitation drives a short burst of pitch-dropping membrane
//! modes (one clear note at Garageness 0) and a saturated feedback delay network,
//! while a modelled stick contact gives the "tock" and a broadband crack. The body
//! is a "shell push" of band-passed noise that swells and holds ~30 ms (weight
//! without a note), plus the short network. Wires are amplitude-modulated by the
//! head's motion, which fuses them with it. `Garageness` slows the network down
//! into a ringing trash can (constant pitch), cuts the wires and saturates. `Slag/Shrapnel` feeds the noise through a drifting
//! micro-delay with feedback and debris.
//!
//! `Sympathy` is the snare left alone while the rest of the kit plays: the kick
//! and toms set its heads ringing, and its wires buzz.

use std::f32::consts::TAU;

use super::{
    asym_tanh, BandPass, DcBlocker, HighPass, Noise, Resonator, Stick, Variation, HIGH_TOM, KICK,
    LOW_TOM, SNARE,
};
use crate::fx::kit::{distance, SOURCES};
use crate::NUM_VOICES;

// ---- Stick excitation ------------------------------------------------------

const EXCITE_ATTACK_S: f32 = 0.0003;
const EXCITE_TAU_S: f32 = 0.0015;
/// Wood-on-head "tock" of the shared stick contact, half as loud at Garageness 0
/// where the crack carries the attack.
const STICK_TOCK_HZ: f32 = 3_000.0;
const STICK_LEVEL: f32 = 0.4;
const CLEAN_STICK_LEVEL: f32 = 0.2;
/// Crack at Garageness 0: the stick's impact on a tight head is broadband, nearly
/// flat from 200 Hz to 8 kHz over the first 3 ms (reference), not a focused tock.
const CRACK_HP_HZ: f32 = 200.0;
const CRACK_TAU_S: f32 = 0.002;
const CRACK_LEVEL: f32 = 0.6;
/// Snap: the head's mid-range slap right after the hit, longer than the stick.
const SNAP_HZ: f32 = 1_500.0;
const SNAP_Q: f32 = 0.7;
const SNAP_TAU_S: f32 = 0.025;
const SNAP_LEVEL: f32 = 0.5;

// ---- Head (membrane modes) -------------------------------------------------

/// Head tuning at full Garageness (constant pitch for the can)...
const HEAD_HZ: f32 = 200.0;
/// ...and at Garageness 0: lower, with the pitch drop of a real head relaxing
/// after the hit (acoustic reference: 161 -> 146 Hz over ~50 ms). A fixed, higher
/// pitch sounds like a bongo.
const BODY_HEAD_START_HZ: f32 = 172.0;
const BODY_HEAD_END_HZ: f32 = 146.0;
const BODY_HEAD_BEND_TAU_S: f32 = 0.030;
/// Shell air mode below the circular membrane modes (Bessel zeros) of a 14" head.
const HEAD_RATIOS: [f32; 7] = [0.66, 1.0, 1.59, 2.14, 2.30, 2.65, 2.92];
/// Mode gains at Garageness 0: one clear note, with weaker overtones near 1.55x
/// and 2.45x (acoustic reference: -16 and -18 dB)...
const HEAD_GAINS_CLEAN: [f32; 7] = [0.0, 1.0, 0.3, 0.05, 0.2, 0.2, 0.05];
/// ...and at full Garageness, where a dense cluster feeds the can.
const HEAD_GAINS: [f32; 7] = [0.22, 1.0, 0.7, 0.5, 0.45, 0.35, 0.3];
/// Ring time of each mode relative to the head's: higher modes die out faster.
const HEAD_DECAY_RATIOS: [f32; 7] = [0.8, 1.0, 0.6, 0.5, 0.45, 0.4, 0.35];
const HEAD_LEVEL: f32 = 0.15;
/// Head ring time range mapped by `Decay`. Kept short: pure modes ringing for
/// ~300 ms are heard as notes, i.e. a tom (acoustic reference: ~30 ms).
const HEAD_DECAY_S: (f32, f32) = (0.025, 0.100);

// ---- Wires -------------------------------------------------------------------

/// Dry by default: the acoustic reference has no tail, its wires are 20 dB down
/// ~100 ms after the hit.
const WIRES_DECAY_S: (f32, f32) = (0.020, 0.500);
/// Tight wires answer at once (acoustic reference: already -14 to -20 dB in
/// 2.5-10 kHz within 3-10 ms).
const WIRES_ATTACK_S: f32 = 0.001;
/// Rattle peaking at 5-8 kHz like the acoustic reference, falling off above
/// (-19 dB at 16 kHz).
const WIRES_HZ: f32 = 5_000.0;
const WIRES_Q: f32 = 1.6;
const WIRES_LEVEL: f32 = 0.25;
/// Wire noise gated by the head's motion. The follower is fast enough to keep the
/// head's ~400 Hz rectified ripple, which is what fuses wires and body.
const BUZZ_LEVEL: f32 = 0.30;
const BUZZ_FOLLOW_TAU_S: f32 = 0.0003;

// ---- Garageness ----------------------------------------------------------------

/// Fraction of the wires removed at full Garageness (snare wires off).
const GARAGE_WIRES_CUT: f32 = 0.85;
/// Head level at full Garageness: the can takes over. Letting the head ring
/// longer instead turns its pure modes into a bell.
const CAN_HEAD_LEVEL: f32 = 0.0336;
/// Head ring time range at full Garageness (shorter than the can it excites).
const CAN_HEAD_DECAY_S: (f32, f32) = (0.032, 0.220);
/// Feedback delay network: mutually prime short lines give dense, inharmonic
/// "sheet metal" modes instead of a few bell partials.
const CAN_DELAYS_S: [f32; 4] = [0.00107, 0.00163, 0.00239, 0.00311];
/// Power of two, enough for the longest line at 192 kHz.
const CAN_LINE_LEN: usize = 1024;
/// Body ring time range mapped by `Decay` at Garageness 0: the same network as
/// the can, sped up (a minor part of the body next to the shell push).
const BODY_DECAY_S: (f32, f32) = (0.012, 0.300);
/// Can ring time range at full Garageness. Matches the St. Anger reference at ~35%.
/// In between, the ring time glides geometrically from one range to the other.
const CAN_DECAY_S: (f32, f32) = (0.100, 0.750);
/// Tone shaping outside the loop (in the loop, the ~500 passes per second would
/// make filtered bands die out in a few ms): the reference rings evenly across
/// the spectrum, centred on 400 Hz - 2.5 kHz. The same low-pass darkens the
/// excitation going in and, twice, the output (-12 dB/octave).
const CAN_TONE_LP_HZ: f32 = 1_500.0;
/// Darker at Garageness 0: a real snare's 400 Hz - 2.5 kHz is scooped between
/// body and wires (TR-707 reference). Glides geometrically to the can's.
const BODY_TONE_LP_HZ: f32 = 300.0;
const CAN_TONE_HP_HZ: f32 = 80.0;
/// How much of the head's motion also drives the can (shared attack), scaled by
/// Garageness: at 0 only the stick drives the body, so it never takes the head's
/// pitch (that pitched the body like a tom).
const CAN_HEAD_DRIVE: f32 = 0.3;
/// Shell push at Garageness 0: the head keeps pushing air through the shell
/// after the stick has left, so the body swells and holds ~30 ms before falling
/// (reference) instead of peaking at once like hand percussion. Band-passed
/// noise, so it adds weight without pitch (fed through the network, its sparse
/// low modes would ring as notes).
const SHELL_PUSH_HZ: f32 = 220.0;
const SHELL_PUSH_Q: f32 = 0.7;
const SHELL_PUSH_ATTACK_S: f32 = 0.005;
const SHELL_PUSH_DECAY_S: (f32, f32) = (0.020, 0.100);
const SHELL_PUSH_LEVEL: f32 = 4.0;
/// Network output level at Garageness 0 (body) and 1 (can), gliding geometrically.
/// At Garageness 0 the network is fed only by the darkened stick, hence the
/// higher gain; kept low there so the head's note, not the network's modes, is
/// heard (acoustic reference: one tonal peak).
const BODY_LEVEL: f32 = 2.5;
const CAN_LEVEL: f32 = 2.0;
/// Rattle: broadband noise gated by the can's motion, so the whole spectrum
/// fades together (reference: 240-550 ms to -20 dB in every band).
const CAN_RATTLE_LEVEL: f32 = 18.0;
/// Darker than the wires: the reference can has little above 6 kHz.
const CAN_RATTLE_HZ: f32 = 700.0;
const CAN_RATTLE_Q: f32 = 0.5;
const CAN_RATTLE_FOLLOW_TAU_S: f32 = 0.001;
/// Rattle saturation on head + can at full Garageness.
const RATTLE_MAX_GAIN: f32 = 2.5;
const RATTLE_MAX_BIAS: f32 = 0.25;

// ---- Slag / Shrapnel ---------------------------------------------------------

/// Power of two so the ring buffer index can wrap with a mask. ~42 ms at 192 kHz.
const DELAY_LEN: usize = 8192;
const DELAY_MIN_S: f32 = 0.003;
const DELAY_MAX_S: f32 = 0.025;
const SLAG_MAX_FEEDBACK: f32 = 0.85;
/// Wet level; higher clips the long tight settings once the wires are at their
/// reference level.
const SLAG_WET_GAIN: f32 = 1.0;
/// Damping low-pass inside the feedback loop.
const SLAG_DAMP_HZ: f32 = 4_000.0;
/// The delay time glides towards a new random target this often...
const DRIFT_PERIOD_S: f32 = 0.12;
/// ...with this smoothing time constant ("shifting plate").
const DRIFT_TAU_S: f32 = 0.08;
/// Average debris impulses per second at full Slag.
const DEBRIS_RATE_HZ: f32 = 600.0;

// ---- Humanized hits ----------------------------------------------------------

/// `Variation`, unit deviation at full Randomness: the head's note shifts by a
/// few cents and every ring time by a few percent. `tone` is where the stick
/// lands: towards the edge it excites the head's off-centre modes (the overtones,
/// from 1.59x) more and pushes less air through the shell than at the centre.
const VAR_PITCH_CENTS: f32 = 5.0;
const VAR_DECAY: f32 = 0.05;
const VAR_OVERTONES: f32 = 0.30;
const VAR_PUSH: f32 = 0.15;
/// First head mode that `tone` scales: below it, the shell air mode and the
/// fundamental.
const FIRST_OVERTONE: usize = 2;

// ---- Sympathetic buzz ------------------------------------------------------------

/// The drums whose sound sets the snare ringing. Their pressure falls as 1/d over
/// the kit's geometry (`KIT_GEOMETRY.md`), normalized on the nearest.
const SYMPATHY_DRIVERS: [usize; 3] = [KICK, HIGH_TOM, LOW_TOM];
/// Snare modes they excite (`HEAD_RATIOS` of the settled head): the shell's air
/// mode (96 Hz), the head's note (146 Hz) and its first overtone (232 Hz).
const SYMPATHY_MODES: [(usize, f32); 3] = [(0, 0.5), (1, 1.0), (2, 0.5)];
/// Ring time of the unstruck head, damped by the wires lying on it: ~21 Hz wide
/// (Q ~7 at the note), so a drum tuned near a mode drives it hardest, while the
/// kick's sweep (110 -> 41 Hz) still crosses the air mode, as it does on a real kit.
const SYMPATHY_TAU_S: f32 = 0.015;
/// The wires only lift off the bottom head past this much head motion: below it
/// the buzz falls as the square of the motion (`e^2 / (e + θ)`), above it linearly.
const SYMPATHY_THRESHOLD: f32 = 0.05;
const SYMPATHY_FOLLOW_TAU_S: f32 = 0.001;
/// At full Snare Buzz, a hard kick or tom hit buzzes 12-19 dB under a snare hit's peak.
const SYMPATHY_LEVEL: f32 = 2.0;

/// Output trim so peaks sit near the kick's.
pub const OUTPUT_GAIN: f32 = 0.7;
/// Resonator coefficients are refreshed at this control rate (in samples).
const CONTROL_PERIOD: u32 = 16;
/// Below this everything is inaudible (-80 dB) and the voice goes idle.
const SILENCE: f32 = 1e-4;

/// One sample of each layer before the mix (saturation, Slag, DC blocker).
/// Exposed so the layers can be rendered and judged on their own.
#[derive(Debug, Default, Clone, Copy)]
pub struct Layers {
    /// Stick contact click and "tock", plus the broadband crack.
    pub stick: f32,
    /// Mid-range head slap right after the hit.
    pub snap: f32,
    /// Membrane modes.
    pub head: f32,
    /// Feedback delay network (short body at Garageness 0, trash can at 1),
    /// plus the shell push at Garageness 0.
    pub body: f32,
    pub wires: f32,
    /// Noise gated by the can (Garageness only).
    pub rattle: f32,
}

pub struct Snare {
    sample_rate: f32,
    excite_coef: f32,
    excite_attack_step: f32,
    crack_coef: f32,
    snap_coef: f32,
    push_attack_step: f32,
    push_coef: f32,
    /// Per control period, not per sample.
    bend_coef: f32,
    wires_attack_step: f32,
    buzz_coef: f32,
    can_lp_coef: f32,
    can_level: f32,
    can_hp_coef: f32,
    rattle_coef: f32,
    damp_coef: f32,
    drift_coef: f32,
    drift_period: u32,

    active: bool,
    velocity: f32,
    /// Humanized deviations of the current hit: head pitch ratio, ring time
    /// scale, head mode gains and shell push gain.
    pitch_ratio: f32,
    decay_scale: f32,
    head_var: [f32; HEAD_RATIOS.len()],
    push_gain: f32,
    excite_ramp: f32,
    excite_env: f32,
    crack_env: f32,
    snap_env: f32,
    push_ramp: f32,
    push_env: f32,
    bend_env: f32,
    wires_ramp: f32,
    wires_env: f32,
    buzz: f32,
    out_level: f32,
    control_counter: u32,

    head: [Resonator; HEAD_RATIOS.len()],

    /// Feedback delay network ("trash can"), preallocated once in `new()`.
    can_lines: Box<[[f32; CAN_LINE_LEN]; CAN_DELAYS_S.len()]>,
    can_lengths: [usize; CAN_DELAYS_S.len()],
    can_gains: [f32; CAN_DELAYS_S.len()],
    can_pos: usize,
    can_in_lp: f32,
    can_lp: f32,
    can_lp2: f32,
    can_low: f32,
    rattle: f32,

    /// Slag delay line, preallocated once in `new()`; never resized.
    delay: Box<[f32]>,
    write_pos: usize,
    drift: f32,
    drift_target: f32,
    drift_counter: u32,
    damp_state: f32,
    tail_level: f32,

    noise: Noise,
    /// The crack's own noise: on the shared one it would cancel the other layers
    /// at some frequencies.
    crack_noise: Noise,
    rng: Noise,
    stick: Stick,
    crack_filter: HighPass,
    snap_filter: BandPass,
    /// Two band-passes in series: -12 dB/octave, so the push stays out of the
    /// scooped mids.
    push_filter: BandPass,
    push_filter2: BandPass,
    rattle_filter: BandPass,
    wires_filter: BandPass,
    dc: DcBlocker,
}

impl Snare {
    pub fn new(sample_rate: f32) -> Self {
        let mut snare = Self {
            sample_rate,
            excite_coef: 0.0,
            excite_attack_step: 0.0,
            crack_coef: 0.0,
            snap_coef: 0.0,
            push_attack_step: 0.0,
            push_coef: 0.0,
            bend_coef: 0.0,
            wires_attack_step: 0.0,
            buzz_coef: 0.0,
            can_lp_coef: 0.0,
            can_level: 0.0,
            can_hp_coef: 0.0,
            rattle_coef: 0.0,
            damp_coef: 0.0,
            drift_coef: 0.0,
            drift_period: 1,
            active: false,
            velocity: 0.0,
            pitch_ratio: 1.0,
            decay_scale: 1.0,
            head_var: [1.0; HEAD_RATIOS.len()],
            push_gain: 1.0,
            excite_ramp: 0.0,
            excite_env: 0.0,
            crack_env: 0.0,
            snap_env: 0.0,
            push_ramp: 0.0,
            push_env: 0.0,
            bend_env: 0.0,
            wires_ramp: 0.0,
            wires_env: 0.0,
            buzz: 0.0,
            out_level: 0.0,
            control_counter: 0,
            head: Default::default(),
            can_lines: Box::new([[0.0; CAN_LINE_LEN]; CAN_DELAYS_S.len()]),
            can_lengths: [1; CAN_DELAYS_S.len()],
            can_gains: [0.0; CAN_DELAYS_S.len()],
            can_pos: 0,
            can_in_lp: 0.0,
            can_lp: 0.0,
            can_lp2: 0.0,
            can_low: 0.0,
            rattle: 0.0,
            delay: vec![0.0; DELAY_LEN].into_boxed_slice(),
            write_pos: 0,
            drift: 0.5,
            drift_target: 0.5,
            drift_counter: 0,
            damp_state: 0.0,
            tail_level: 0.0,
            noise: Noise::new(0x736e_6172),
            crack_noise: Noise::new(0x6372_636b),
            rng: Noise::new(0x736c_6167),
            stick: Stick::new(STICK_TOCK_HZ),
            crack_filter: HighPass::default(),
            snap_filter: BandPass::default(),
            push_filter: BandPass::default(),
            push_filter2: BandPass::default(),
            rattle_filter: BandPass::default(),
            wires_filter: BandPass::default(),
            dc: DcBlocker::default(),
        };
        snare.set_sample_rate(sample_rate);
        snare
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.excite_coef = decay_coef(EXCITE_TAU_S, sample_rate);
        self.excite_attack_step = 1.0 / (EXCITE_ATTACK_S * sample_rate);
        self.snap_coef = decay_coef(SNAP_TAU_S, sample_rate);
        self.crack_coef = decay_coef(CRACK_TAU_S, sample_rate);
        self.crack_filter.set(CRACK_HP_HZ, sample_rate);
        self.push_attack_step = 1.0 / (SHELL_PUSH_ATTACK_S * sample_rate);
        self.push_filter.set(SHELL_PUSH_HZ, SHELL_PUSH_Q, sample_rate);
        self.push_filter2.set(SHELL_PUSH_HZ, SHELL_PUSH_Q, sample_rate);
        self.bend_coef = decay_coef(BODY_HEAD_BEND_TAU_S, sample_rate / CONTROL_PERIOD as f32);
        self.wires_attack_step = 1.0 / (WIRES_ATTACK_S * sample_rate);
        self.buzz_coef = 1.0 - decay_coef(BUZZ_FOLLOW_TAU_S, sample_rate);
        self.can_hp_coef = 1.0 - (-TAU * CAN_TONE_HP_HZ / sample_rate).exp();
        self.rattle_coef = 1.0 - decay_coef(CAN_RATTLE_FOLLOW_TAU_S, sample_rate);
        self.damp_coef = 1.0 - (-TAU * SLAG_DAMP_HZ / sample_rate).exp();
        self.drift_coef = 1.0 - decay_coef(DRIFT_TAU_S, sample_rate);
        self.drift_period = ((DRIFT_PERIOD_S * sample_rate) as u32).max(1);
        for (len, &secs) in self.can_lengths.iter_mut().zip(&CAN_DELAYS_S) {
            *len = ((secs * sample_rate) as usize).clamp(1, CAN_LINE_LEN - 1);
        }
        self.stick.set_sample_rate(sample_rate);
        self.snap_filter.set(SNAP_HZ, SNAP_Q, sample_rate);
        self.rattle_filter.set(CAN_RATTLE_HZ, CAN_RATTLE_Q, sample_rate);
        self.wires_filter.set(WIRES_HZ, WIRES_Q, sample_rate);
        self.dc.set_sample_rate(sample_rate);
        // Force a coefficient refresh on the next sample.
        self.control_counter = 0;
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.excite_env = 0.0;
        self.crack_env = 0.0;
        self.snap_env = 0.0;
        self.wires_env = 0.0;
        self.buzz = 0.0;
        self.out_level = 0.0;
        self.head.iter_mut().for_each(Resonator::reset);
        for line in self.can_lines.iter_mut() {
            line.fill(0.0);
        }
        self.can_in_lp = 0.0;
        self.can_lp = 0.0;
        self.can_lp2 = 0.0;
        self.can_low = 0.0;
        self.rattle = 0.0;
        self.delay.fill(0.0);
        self.damp_state = 0.0;
        self.tail_level = 0.0;
        self.stick.reset();
        self.crack_filter.reset();
        self.snap_filter.reset();
        self.push_filter.reset();
        self.push_filter2.reset();
        self.rattle_filter.reset();
        self.wires_filter.reset();
        self.dc.reset();
    }

    /// Strikes the drum again: a machine hit. Resonators and delay lines keep
    /// ringing, so a new hit adds to the previous one like on a real head.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// Strikes the drum again with a humanized hit's deviations.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        self.active = true;
        self.velocity = velocity;
        self.pitch_ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        self.decay_scale = (1.0 + VAR_DECAY * variation.decay).max(0.5);
        let overtones = (1.0 + VAR_OVERTONES * variation.tone).max(0.0);
        self.head_var = std::array::from_fn(|k| if k < FIRST_OVERTONE { 1.0 } else { overtones });
        self.push_gain = (1.0 - VAR_PUSH * variation.tone).max(0.0);
        // Pick up the new pitch and ring times at once.
        self.control_counter = 0;
        self.excite_ramp = 0.0;
        self.excite_env = 1.0;
        self.crack_env = 1.0;
        self.stick.strike(velocity, self.sample_rate);
        self.push_ramp = 0.0;
        self.push_env = 1.0;
        self.bend_env = 1.0;
        self.snap_env = 1.0;
        self.wires_ramp = 0.0;
        self.wires_env = 1.0;
    }

    /// Renders one sample. `decay`, `garageness` and `slag` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, garageness: f32, slag: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let g = garageness;
        let Layers { stick, snap, head, body, wires, rattle } = self.next_layers(decay, g);

        // Rattle: saturation fades in with Garageness (dry/wet so G = 0 stays clean).
        let tonal = head + body;
        let rattled = asym_tanh(tonal, 1.0 + RATTLE_MAX_GAIN * g, RATTLE_MAX_BIAS * g);
        let tonal = tonal + (rattled - tonal) * g;

        // ---- Slag / Shrapnel micro-delay on the noise ------------------------
        let noise_in = wires + stick + snap + rattle;
        let noise_out = if slag > 0.0 {
            noise_in * (1.0 - 0.5 * slag) + self.slag_delay(noise_in, slag) * slag * SLAG_WET_GAIN
        } else {
            noise_in
        };

        let out = self.dc.process((tonal + noise_out) * OUTPUT_GAIN);

        self.out_level = out.abs().max(self.out_level * 0.999);
        if self.excite_env < SILENCE
            && self.push_env < SILENCE
            && self.snap_env < SILENCE
            && self.crack_env < SILENCE
            && self.wires_env < SILENCE
            && self.out_level < SILENCE
            && self.tail_level < SILENCE
        {
            self.active = false;
        }
        out
    }

    /// Renders one sample of every layer, unmixed and at the level they enter
    /// the mix. Unlike `next_sample()`, it runs whether or not the voice is active.
    pub fn next_layers(&mut self, decay: f32, garageness: f32) -> Layers {
        let sr = self.sample_rate;
        let g = garageness;

        if self.control_counter == 0 {
            self.update_coefficients(decay, g);
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        // ---- Stick excitation -------------------------------------------------
        let white = self.noise.next_sample();
        self.excite_ramp = (self.excite_ramp + self.excite_attack_step).min(1.0);
        let excite = white * self.excite_ramp * self.excite_env * self.velocity;
        self.excite_env *= self.excite_coef;

        // ---- Stick contact -----------------------------------------------------
        let crack = self.crack_filter.process(self.crack_noise.next_sample())
            * self.excite_ramp
            * self.crack_env
            * CRACK_LEVEL
            * (1.0 - g);
        self.crack_env *= self.crack_coef;
        let stick_level = CLEAN_STICK_LEVEL + (STICK_LEVEL - CLEAN_STICK_LEVEL) * g;
        let stick = (self.stick.process(white) * stick_level + crack) * self.velocity;
        // Snap rides on the stick ramp so it starts as softly as the excitation.
        let snap = self.snap_filter.process(white)
            * self.excite_ramp
            * self.snap_env
            * SNAP_LEVEL
            * self.velocity;
        self.snap_env *= self.snap_coef;

        // ---- Head: the same excitation rings every membrane mode -------------
        let mut head = 0.0;
        let gains = HEAD_GAINS_CLEAN.iter().zip(&HEAD_GAINS).zip(&self.head_var);
        for (res, ((&clean, &can), &var)) in self.head.iter_mut().zip(gains) {
            head += res.process(excite * (clean + (can - clean) * g) * var);
        }
        head *= HEAD_LEVEL + (CAN_HEAD_LEVEL - HEAD_LEVEL) * g;

        // ---- Body / trash can: saturated feedback delay network --------------
        let can = self.trash_can(excite + head * CAN_HEAD_DRIVE * g) * self.can_level;

        // Shell push (Garageness 0 only): ramp, then decay with `Decay`.
        self.push_ramp = (self.push_ramp + self.push_attack_step).min(1.0);
        let push = self.push_filter2.process(self.push_filter.process(white))
            * self.push_ramp
            * self.push_env
            * SHELL_PUSH_LEVEL
            * self.push_gain
            * self.velocity
            * (1.0 - g);
        self.push_env *= self.push_coef;

        // ---- Wires, gated by the head's motion -------------------------------
        self.buzz += self.buzz_coef * (head.abs() - self.buzz);
        self.wires_ramp = (self.wires_ramp + self.wires_attack_step).min(1.0);
        let wire_noise = self.wires_filter.process(white);
        // Harder hits are brighter: wires scale with velocity on top of the overall gain.
        let wires = wire_noise
            * (self.wires_env * WIRES_LEVEL + self.buzz * BUZZ_LEVEL)
            * self.wires_ramp
            * (1.0 - GARAGE_WIRES_CUT * g)
            * (0.6 + 0.4 * self.velocity)
            * self.velocity;
        self.wires_env *= decay_coef(exp_map(WIRES_DECAY_S, decay) * self.decay_scale, sr);

        // Can rattle: noise gated by the can's motion. Garageness only: at 0 the
        // short body is left clean and the wires do this job.
        self.rattle += self.rattle_coef * (can.abs() - self.rattle);
        let rattle = self.rattle_filter.process(white) * self.rattle * CAN_RATTLE_LEVEL * g;

        Layers { stick, snap, head, body: can + push, wires, rattle }
    }

    /// Recomputes head resonators and trash-can feedback gains from the knobs.
    fn update_coefficients(&mut self, decay: f32, g: f32) {
        let sr = self.sample_rate;
        let head_tau = glide(HEAD_DECAY_S, CAN_HEAD_DECAY_S, decay, g) * self.decay_scale;
        let body_head_hz =
            BODY_HEAD_END_HZ + (BODY_HEAD_START_HZ - BODY_HEAD_END_HZ) * self.bend_env;
        let head_hz = body_head_hz * (HEAD_HZ / body_head_hz).powf(g) * self.pitch_ratio;
        self.bend_env *= self.bend_coef;
        self.push_coef = decay_coef(exp_map(SHELL_PUSH_DECAY_S, decay) * self.decay_scale, sr);
        let tone_hz = BODY_TONE_LP_HZ * (CAN_TONE_LP_HZ / BODY_TONE_LP_HZ).powf(g);
        self.can_lp_coef = 1.0 - (-TAU * tone_hz / sr).exp();
        self.can_level = BODY_LEVEL * (CAN_LEVEL / BODY_LEVEL).powf(g);
        for (k, res) in self.head.iter_mut().enumerate() {
            res.set(head_hz * HEAD_RATIOS[k], head_tau * HEAD_DECAY_RATIOS[k], sr);
        }
        // Per-line gain so every line loses the same amount per second.
        let can_tau = glide(BODY_DECAY_S, CAN_DECAY_S, decay, g) * self.decay_scale;
        for (gain, &len) in self.can_gains.iter_mut().zip(&self.can_lengths) {
            *gain = (-(len as f32) / (can_tau * sr)).exp();
        }
    }

    /// 4-line feedback delay network with a Hadamard mixing matrix and soft
    /// clipping in the loop. Returns the band-limited sum of the line outputs.
    fn trash_can(&mut self, input: f32) -> f32 {
        let mask = CAN_LINE_LEN - 1;
        self.can_in_lp += self.can_lp_coef * (input - self.can_in_lp);
        let input = self.can_in_lp;
        let mut taps = [0.0; CAN_DELAYS_S.len()];
        for (k, tap) in taps.iter_mut().enumerate() {
            *tap = self.can_lines[k][(self.can_pos + CAN_LINE_LEN - self.can_lengths[k]) & mask];
        }
        let [a, b, c, d] = taps;
        // Normalized 4x4 Hadamard: lossless mixing, every line feeds every other.
        let mixed = [
            0.5 * (a + b + c + d),
            0.5 * (a - b + c - d),
            0.5 * (a + b - c - d),
            0.5 * (a - b - c + d),
        ];
        for ((line, &gain), &m) in self.can_lines.iter_mut().zip(&self.can_gains).zip(&mixed) {
            line[self.can_pos] = (input + gain * m).tanh();
        }
        self.can_pos = (self.can_pos + 1) & mask;

        // Band-limit the output: two one-pole low-passes, minus a low-passed copy.
        self.can_lp += self.can_lp_coef * (0.5 * (a + b + c + d) - self.can_lp);
        self.can_lp2 += self.can_lp_coef * (self.can_lp - self.can_lp2);
        self.can_low += self.can_hp_coef * (self.can_lp2 - self.can_low);
        self.can_lp2 - self.can_low
    }

    /// Drifting fractional delay with damped, soft-clipped feedback and random
    /// debris impulses. Returns the wet signal.
    fn slag_delay(&mut self, input: f32, slag: f32) -> f32 {
        let sr = self.sample_rate;

        // Random-walk drift of the delay time between DELAY_MIN_S and DELAY_MAX_S.
        self.drift_counter += 1;
        if self.drift_counter >= self.drift_period {
            self.drift_counter = 0;
            self.drift_target = 0.5 + 0.5 * self.rng.next_sample();
        }
        self.drift += self.drift_coef * (self.drift_target - self.drift);
        let delay_s = DELAY_MIN_S + (DELAY_MAX_S - DELAY_MIN_S) * self.drift;
        let delay_samples = (delay_s * sr).clamp(1.0, (DELAY_LEN - 2) as f32);

        // Linear interpolation between the two neighbouring taps.
        let read_pos = self.write_pos as f32 + DELAY_LEN as f32 - delay_samples;
        let i0 = read_pos as usize;
        let frac = read_pos - i0 as f32;
        let a = self.delay[i0 & (DELAY_LEN - 1)];
        let b = self.delay[(i0 + 1) & (DELAY_LEN - 1)];
        let wet = a + (b - a) * frac;

        // Debris: sparse random impulses that follow the wires envelope.
        let mut debris = 0.0;
        if 0.5 + 0.5 * self.rng.next_sample() < slag * DEBRIS_RATE_HZ / sr {
            debris = self.rng.next_sample() * self.wires_env;
        }

        self.damp_state += self.damp_coef * (wet - self.damp_state);
        let feedback = self.damp_state * slag * SLAG_MAX_FEEDBACK;
        self.delay[self.write_pos] = (input + debris + feedback).tanh();
        self.write_pos = (self.write_pos + 1) & (DELAY_LEN - 1);

        self.tail_level = wet.abs().max(self.tail_level * 0.999);
        wet
    }
}

/// Sympathetic buzz of the snare's wires, driven by the kick and toms (never by the
/// snare's own hits): their pressure at the snare rings its head modes, and the
/// wires buzz once the head moves past their contact threshold.
pub struct Sympathy {
    /// Pressure at the snare per unit of each voice (0 for the non-drivers).
    coupling: [f32; NUM_VOICES],
    modes: [Resonator; SYMPATHY_MODES.len()],
    /// Brings the modes to unit gain at resonance (a resonator's is ~`τ fs / 2`).
    mode_norm: f32,
    follow_coef: f32,
    motion: f32,
    noise: Noise,
    wires_filter: BandPass,
}

impl Sympathy {
    pub fn new(sample_rate: f32) -> Self {
        let distance_to = |voice: usize| distance(SOURCES[SNARE], SOURCES[voice]);
        let nearest = SYMPATHY_DRIVERS.iter().map(|&v| distance_to(v)).fold(f32::MAX, f32::min);
        let mut coupling = [0.0; NUM_VOICES];
        for &voice in &SYMPATHY_DRIVERS {
            coupling[voice] = nearest / distance_to(voice);
        }
        let mut sympathy = Self {
            coupling,
            modes: Default::default(),
            mode_norm: 0.0,
            follow_coef: 0.0,
            motion: 0.0,
            noise: Noise::new(0x7379_6d70),
            wires_filter: BandPass::default(),
        };
        sympathy.set_sample_rate(sample_rate);
        sympathy
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        for (res, &(k, _)) in self.modes.iter_mut().zip(&SYMPATHY_MODES) {
            res.set(BODY_HEAD_END_HZ * HEAD_RATIOS[k], SYMPATHY_TAU_S, sample_rate);
        }
        self.mode_norm = 2.0 / (SYMPATHY_TAU_S * sample_rate);
        self.follow_coef = 1.0 - decay_coef(SYMPATHY_FOLLOW_TAU_S, sample_rate);
        self.wires_filter.set(WIRES_HZ, WIRES_Q, sample_rate);
    }

    pub fn reset(&mut self) {
        self.modes.iter_mut().for_each(Resonator::reset);
        self.motion = 0.0;
        self.wires_filter.reset();
    }

    /// The buzz for one frame of the voices (before their Level: a fader does not
    /// change the room's physics), at the snare's `garageness`.
    pub fn process(&mut self, voices: &[f32; NUM_VOICES], garageness: f32) -> f32 {
        let drive: f32 =
            voices.iter().zip(&self.coupling).map(|(x, c)| x * c).sum::<f32>() * self.mode_norm;
        let mut head = 0.0;
        for (res, &(_, gain)) in self.modes.iter_mut().zip(&SYMPATHY_MODES) {
            head += res.process(drive * gain);
        }
        self.motion += self.follow_coef * (head.abs() - self.motion);
        let e = self.motion;
        let lift = e * e / (e + SYMPATHY_THRESHOLD);
        self.wires_filter.process(self.noise.next_sample())
            * lift
            * SYMPATHY_LEVEL
            * (1.0 - GARAGE_WIRES_CUT * garageness)
    }
}

/// Exponential knob mapping between `range.0` and `range.1`.
fn exp_map(range: (f32, f32), x: f32) -> f32 {
    range.0 * (range.1 / range.0).powf(x)
}

/// Ring time mapped by `decay` within `low` at Garageness 0 and `high` at 1,
/// gliding geometrically in between.
fn glide(low: (f32, f32), high: (f32, f32), decay: f32, g: f32) -> f32 {
    let a = exp_map(low, decay);
    a * (exp_map(high, decay) / a).powf(g)
}

/// Per-sample multiplier for an exponential decay with time constant `tau_s`.
fn decay_coef(tau_s: f32, sample_rate: f32) -> f32 {
    (-1.0 / (tau_s * sample_rate)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(snare: &mut Snare, n: usize, decay: f32, garage: f32, slag: f32) -> Vec<f32> {
        (0..n).map(|_| snare.next_sample(decay, garage, slag)).collect()
    }

    fn energy(x: &[f32]) -> f32 {
        x.iter().map(|s| s * s).sum()
    }

    /// RMS of the buzz while a sine of `hz` and `amplitude` plays on `voice`.
    fn buzz_rms(voice: usize, hz: f32, amplitude: f32, garageness: f32) -> f32 {
        let mut sympathy = Sympathy::new(SR);
        let w = TAU * hz / SR;
        let n = SR as usize / 2;
        let buzz: Vec<f32> = (0..n)
            .map(|i| {
                let mut voices = [0.0; NUM_VOICES];
                voices[voice] = amplitude * (w * i as f32).sin();
                sympathy.process(&voices, garageness)
            })
            .collect();
        (energy(&buzz[n / 2..]) / (n / 2) as f32).sqrt()
    }

    fn db(ratio: f32) -> f32 {
        20.0 * ratio.log10()
    }

    #[test]
    fn only_the_kick_and_toms_buzz_it() {
        assert_eq!(buzz_rms(SNARE, 146.0, 0.5, 0.0), 0.0);
        assert_eq!(buzz_rms(super::super::HIHAT, 146.0, 0.5, 0.0), 0.0);
        for voice in SYMPATHY_DRIVERS {
            assert!(buzz_rms(voice, 146.0, 0.5, 0.0) > 0.0);
        }
    }

    #[test]
    fn nearest_drum_couples_most() {
        let sympathy = Sympathy::new(SR);
        assert_eq!(sympathy.coupling[HIGH_TOM], 1.0);
        assert!(sympathy.coupling[KICK] < 0.8 && sympathy.coupling[LOW_TOM] < 0.8);
    }

    #[test]
    fn drums_tuned_near_the_head_buzz_it_most() {
        let at = |hz| buzz_rms(HIGH_TOM, hz, 0.3, 0.0);
        let (note, between, low) = (at(146.0), at(185.0), at(50.0));
        println!(
            "146 Hz {:.1} dB, 185 Hz {:.1} dB, 50 Hz {:.1} dB",
            db(note),
            db(between),
            db(low)
        );
        // Between two modes it hardly buzzes; far below, the air mode still answers.
        assert!(db(note / between) > 15.0 && db(note / low) > 6.0);
    }

    #[test]
    fn wires_need_a_push_to_lift_off() {
        // Below the contact threshold the buzz falls faster than the drive.
        let soft = buzz_rms(HIGH_TOM, 146.0, 0.01, 0.0);
        let hard = buzz_rms(HIGH_TOM, 146.0, 0.1, 0.0);
        println!("10x the drive: {:+.1} dB of buzz", db(hard / soft));
        assert!(db(hard / soft) > 30.0);
    }

    #[test]
    fn garageness_cuts_the_buzz_like_the_wires() {
        let ratio = buzz_rms(HIGH_TOM, 146.0, 0.3, 1.0) / buzz_rms(HIGH_TOM, 146.0, 0.3, 0.0);
        assert!((ratio - (1.0 - GARAGE_WIRES_CUT)).abs() < 1e-3);
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = Snare::new(SR);
        let mut varied = Snare::new(SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        let a = render(&mut plain, 4_800, 0.4, 0.3, 0.2);
        assert_eq!(a, render(&mut varied, 4_800, 0.4, 0.3, 0.2));
    }

    #[test]
    fn edge_hits_ring_more_overtones() {
        // Head layer alone, over its ring: towards the edge (tone > 0) the
        // overtones rise against the fundamental, so the head is brighter.
        let head = |tone: f32| -> Vec<f32> {
            let mut snare = Snare::new(SR);
            snare.trigger_with(1.0, Variation { tone, ..Variation::NONE });
            (0..2_400).map(|_| snare.next_layers(0.4, 0.0).head).collect()
        };
        let brightness = |x: &[f32]| {
            let diff: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
            (diff / energy(x)).sqrt()
        };
        assert!(brightness(&head(1.0)) > 1.05 * brightness(&head(-1.0)));
    }

    #[test]
    fn variation_shifts_pitch_and_ring_time() {
        let hit = |pitch: f32, decay: f32| {
            let mut snare = Snare::new(SR);
            snare.trigger_with(1.0, Variation { pitch, decay, tone: 0.0 });
            snare
        };
        let (up, down) = (hit(1.0, 1.0), hit(-1.0, -1.0));
        let cents = 1200.0 * (up.pitch_ratio / down.pitch_ratio).log2();
        assert!((cents - 2.0 * VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        assert!(up.decay_scale > 1.0 && down.decay_scale < 1.0);
    }

    #[test]
    fn silent_until_triggered() {
        let mut snare = Snare::new(SR);
        assert!(render(&mut snare, 512, 0.5, 0.5, 0.5).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(g, s) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let mut snare = Snare::new(SR);
            snare.trigger(1.0);
            let out = render(&mut snare, 2 * SR as usize, 1.0, g, s);
            assert!(out.iter().any(|&x| x.abs() > 0.1), "no signal at {g}/{s}");
            let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(out.iter().all(|x| x.is_finite()) && peak <= 1.5, "{peak} at {g}/{s}");
        }
    }

    #[test]
    fn goes_idle_even_with_full_slag_and_garage() {
        let mut snare = Snare::new(SR);
        snare.trigger(1.0);
        render(&mut snare, 4 * SR as usize, 0.0, 1.0, 1.0);
        assert!(!snare.active);
    }

    #[test]
    fn garageness_lengthens_the_tail() {
        let tail = |g: f32| {
            let mut snare = Snare::new(SR);
            snare.trigger(1.0);
            let out = render(&mut snare, SR as usize, 0.4, g, 0.0);
            energy(&out[SR as usize / 4..])
        };
        // The short body is gone after 250 ms while the can still rings
        // (measured ~64x the energy at Decay 40%).
        assert!(tail(1.0) > 10.0 * tail(0.0));
    }

    #[test]
    fn slag_adds_tail() {
        let tail = |s: f32| {
            let mut snare = Snare::new(SR);
            snare.trigger(1.0);
            let out = render(&mut snare, SR as usize / 2, 0.2, 0.0, s);
            energy(&out[SR as usize / 5..])
        };
        // The body dominates the tail, so Slag (on the noise) adds ~1 dB of energy
        // there (measured 1.2x); its effect is mostly in the texture.
        assert!(tail(1.0) > 1.1 * tail(0.0));
    }

    #[test]
    fn harder_hits_have_a_shorter_stick_contact() {
        let contact_samples = |velocity: f32| {
            let mut snare = Snare::new(SR);
            snare.trigger(velocity);
            let mut n: usize = 0;
            while snare.stick.in_contact() {
                snare.next_layers(0.3, 0.0);
                n += 1;
            }
            n
        };
        // Tc = 0.4 ms at full velocity, longer for softer hits.
        assert!(contact_samples(1.0).abs_diff((0.0004 * SR) as usize) <= 1);
        assert!(contact_samples(0.3) > contact_samples(1.0) + 10);
    }

    #[test]
    fn head_rings_during_the_stick_burst() {
        // Attack and body share one excitation: the head is already moving
        // while the stick burst is still going.
        let mut snare = Snare::new(SR);
        snare.trigger(1.0);
        render(&mut snare, (SR * 0.001) as usize, 0.3, 0.0, 0.0);
        assert!(snare.excite_env > 0.1);
        assert!(snare.buzz > 0.0);
    }
}


