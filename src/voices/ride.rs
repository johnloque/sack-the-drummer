//! Ride: an inharmonic FM bell (one carrier/modulator pair per partial measured
//! on the reference ride, raised a little), a wash from the chaotic FM cluster
//! and noise through metallic formants, loud enough to fill between the
//! partials so they do not chime, and
//! the stick on metal: a click and a dense ~20 ms splash of the same metal
//! across the whole spectrum. `Dirt` raises the FM index and makes the modulators drift chaotically;
//! `Chop/Gating` chops the tail with an audio-rate square gate.
//!
//! A choke (hand grab) adds the hand's damping to every envelope at its own
//! frequency: the highs go first. The hand holds the bow, not the thick dome,
//! so the bell resists longest and a short ping is left. The skin touching the
//! vibrating metal adds a short buzz.

use std::f32::consts::TAU;

use super::cymbal::{skin_damping, FmCluster};
use super::{grab_time_scale, BandPass, Noise, Stick, Variation};

// ---- Bell ----------------------------------------------------------------------------

/// (carrier Hz, amplitude, decay time relative to `Decay`, modulator ratio).
/// The bell and the 1-2.8 kHz partials ring on; the top ones die fast.
const PARTIALS: [(f32, f32, f32, f32); 9] = [
    (375.0, 0.5, 0.5, 1.414),
    (1_031.0, 0.2, 0.8, 1.618),
    (1_383.0, 0.28, 0.8, 1.732),
    (1_922.0, 0.32, 0.8, 1.303),
    (2_490.0, 0.6, 0.8, 1.531),
    (2_777.0, 0.9, 0.8, 1.414),
    (3_510.0, 0.6, 0.35, 1.618),
    (4_245.0, 1.0, 0.12, 1.247),
    (5_953.0, 1.0, 0.08, 1.371),
];
/// Every partial is this much higher than on the reference: a finer, brighter ride.
const PITCH_SCALE: f32 = 1.2;
/// FM index on the hit, fading fast: a little brightness on the ping (more
/// sweeps the sidebands into a synthetic "bwong").
const STRIKE_INDEX: f32 = 0.4;
const STRIKE_INDEX_TAU_S: f32 = 0.020;
/// `Dirt`: index added at full knob (squared, so the default stays clean) and
/// relative drift of the modulators (chaotic, unstable overtones).
const DIRT_INDEX: f32 = 4.0;
const DIRT_DRIFT: f32 = 0.05;
const DIRT_DRIFT_HZ: f32 = 30.0;
const BELL_LEVEL: f32 = 0.25;

// ---- Wash ----------------------------------------------------------------------------

const CLUSTER_HZ: [f32; 6] = [419.0, 613.0, 887.0, 1_163.0, 1_511.0, 1_973.0];
const CLUSTER_INDEX: f32 = 2.5;
const CLUSTER_DRIFT_HZ: f32 = 8.0;
const CLUSTER_DRIFT: f32 = 0.02;
const NOISE_MIX: f32 = 0.8;
/// (Hz, Q, gain)
const WASH_FORMANTS: [(f32, f32, f32); 2] = [(2_500.0, 3.0, 1.0), (3_500.0, 3.0, 0.8)];
/// Two one-poles keep the formants' skirts from leaving a hiss in the tail.
const WASH_LP_HZ: f32 = 4_000.0;
const WASH_DECAY_RATIO: f32 = 0.8;
/// High enough to fill between the partials: the reference ride chimes more
/// than ours (19.6 vs ~12 dB of lines over the 1-6 kHz floor).
const WASH_LEVEL: f32 = 0.9;
/// Sizzle: the top of the wash is loud on the hit and gone in ~200 ms.
const SIZZLE_FORMANTS: [(f32, f32, f32); 3] = [
    (5_000.0, 2.5, 0.6),
    (6_500.0, 2.0, 1.0),
    (9_500.0, 1.5, 0.8),
];
const SIZZLE_TAU_S: f32 = 0.080;
const SIZZLE_LEVEL: f32 = 0.4;

// ---- Stick on metal ------------------------------------------------------------------

const STICK_TOCK_HZ: f32 = 6_000.0;
const STICK_LEVEL: f32 = 0.3;
/// Splash: on the reference, the first ~30 ms are dense from 300 Hz to 12 kHz.
/// The metal source through broad formants, swelling in 0.5 ms and gone in ~50.
const SPLASH_FORMANTS: [(f32, f32, f32); 4] = [
    (800.0, 1.0, 0.6),
    (2_000.0, 1.2, 0.8),
    (4_500.0, 1.2, 1.0),
    (9_000.0, 1.0, 0.8),
];
const SPLASH_TAU_S: f32 = 0.020;
const SPLASH_LEVEL: f32 = 0.3;

// ---- Envelopes -----------------------------------------------------------------------

/// Main decay time constant mapped by `Decay` (reference tail: ~14 dB/s).
const DECAY_S: (f32, f32) = (0.2, 3.0);
/// A hit ramps every envelope from where it was up to full over this time, so
/// fast ride patterns do not click.
const ATTACK_S: f32 = 0.001;

// ---- Velocity ------------------------------------------------------------------------

/// A full-velocity hit is the reference ride. A softer one is a cleaner ping:
/// - the strike's FM index follows `v`;
/// - the bell tilts by `6 * VEL_TILT * (v - 1)` dB per octave around the pivot,
///   at the same power (the fast-dying top partials fade first);
/// - the wash, sizzle and splash, which only a hard hit pumps into the metal,
///   follow `v^exp` on top of the velocity gain;
/// - the decay time follows `v^VEL_DECAY_EXP`.
const VEL_TILT: f32 = 1.0;
const VEL_TILT_PIVOT_HZ: f32 = 2_000.0;
const VEL_WASH_EXP: f32 = 1.0;
const VEL_SIZZLE_EXP: f32 = 1.5;
const VEL_SPLASH_EXP: f32 = 1.0;
const VEL_DECAY_EXP: f32 = 0.3;
/// Keeps the tilt finite on a near-silent hit.
const MIN_VELOCITY: f32 = 0.05;

// ---- Humanized hits ------------------------------------------------------------------

/// `Variation`, unit deviation at full Randomness: the whole cymbal (bell, wash,
/// sizzle and splash) shifts by a few cents and the decay by a few percent.
/// `tone` is where the stick lands: towards the bell the ping rings out over a
/// thinner wash, on the bow the wash thickens.
const VAR_PITCH_CENTS: f32 = 8.0;
const VAR_DECAY: f32 = 0.06;
const VAR_BELL: f32 = 0.3;
const VAR_WASH: f32 = 0.3;

// ---- Chop/Gating ---------------------------------------------------------------------

/// Gate rate mapped by the knob, and how fast the gate reaches full depth.
const CHOP_RATE_HZ: (f32, f32) = (8.0, 60.0);
const CHOP_DEPTH_RISE: f32 = 4.0;
/// Edges smoothed to this time constant: mechanical, but no clicks.
const CHOP_EDGE_S: f32 = 0.0005;
/// The ping is left alone, then the gate fades in.
const CHOP_HOLD_S: f32 = 0.030;
const CHOP_FADE_IN_S: f32 = 0.005;

// ---- Choke (hand grab) ---------------------------------------------------------------

/// Time constant of the hand's damping on a firm grab, besides the skin's
/// (`skin_damping`): longer than on the crash, a heavier plate. At the default
/// Grab (`grab_time_scale` scales both).
const GRAB_TAU_S: f32 = 0.050;
/// A softer grab presses less skin on the metal: all of the hand's damping
/// scales from this at velocity 0 up to 1.
const GRAB_SOFTEST: f32 = 0.3;
/// The bell partial, in the dome, gets this much less of the hand's damping.
const GRAB_BELL_SHIELD: f32 = 3.0;
/// Frequency the wash and the splash, and the sizzle, are damped at.
const GRAB_WASH_HZ: f32 = 3_000.0;
const GRAB_SIZZLE_HZ: f32 = 6_500.0;
/// The skin buzzing on the vibrating metal: band-passed noise, as loud as the
/// wash was ringing.
const CONTACT_HZ: f32 = 600.0;
const CONTACT_Q: f32 = 0.8;
const CONTACT_TAU_S: f32 = 0.008;
const CONTACT_LEVEL: f32 = 0.5;

const OUTPUT_GAIN: f32 = 0.44;
const CONTROL_PERIOD: u32 = 16;
const SILENCE: f32 = 1e-4;

const N: usize = PARTIALS.len();

#[derive(Debug)]
pub struct Ride {
    sample_rate: f32,
    attack_step: f32,
    strike_coef: f32,
    splash_coef: f32,
    sizzle_coef: f32,
    wash_lp_a: f32,
    chop_edge_coef: f32,
    chop_hold: u32,
    chop_fade_step: f32,

    control_counter: u32,
    partial_coefs: [f32; N],
    wash_coef: f32,
    chop_inc: f32,

    active: bool,
    velocity: f32,
    /// Velocity tone of the current hit: tilted partial amplitudes, strike FM
    /// index, wash / sizzle / splash gains and decay time scale.
    partial_amps: [f32; N],
    strike_index: f32,
    wash_gain: f32,
    sizzle_gain: f32,
    splash_gain: f32,
    decay_scale: f32,
    /// Pitch ratio the whole cymbal is tuned to.
    pitch_ratio: f32,
    ramp: f32,
    /// Level of each envelope when the hit came in, ramped up to 1 over `ATTACK_S`.
    partial_starts: [f32; N],
    partial_envs: [f32; N],
    wash_start: f32,
    wash_env: f32,
    strike_env: f32,
    splash_env: f32,
    sizzle_env: f32,
    wash_lp: [f32; 2],
    carrier_phases: [f32; N],
    modulator_phases: [f32; N],
    drifts: [[f32; 2]; N],
    drift_a: f32,
    drift_norm: f32,

    since_hit: u32,
    chop_phase: f32,
    chop_mix: f32,
    gate: f32,

    cluster: FmCluster,
    noise: Noise,
    drift_noise: Noise,
    stick: Stick,
    wash: [BandPass; WASH_FORMANTS.len()],
    sizzle: [BandPass; SIZZLE_FORMANTS.len()],
    splash: [BandPass; SPLASH_FORMANTS.len()],

    /// Extra per-sample decay of each envelope under the hand: 1 while free.
    grab_coefs: [f32; N],
    wash_grab_coef: f32,
    sizzle_grab_coef: f32,
    contact: BandPass,
    contact_env: f32,
    contact_coef: f32,
}

impl Ride {
    pub fn new(sample_rate: f32) -> Self {
        let mut ride = Self {
            sample_rate,
            attack_step: 0.0,
            strike_coef: 0.0,
            splash_coef: 0.0,
            sizzle_coef: 0.0,
            wash_lp_a: 0.0,
            chop_edge_coef: 0.0,
            chop_hold: 0,
            chop_fade_step: 0.0,
            control_counter: 0,
            partial_coefs: [0.0; N],
            wash_coef: 0.0,
            chop_inc: 0.0,
            active: false,
            velocity: 0.0,
            partial_amps: PARTIALS.map(|(_, amp, _, _)| amp),
            strike_index: STRIKE_INDEX,
            wash_gain: 1.0,
            sizzle_gain: 1.0,
            splash_gain: 1.0,
            decay_scale: 1.0,
            pitch_ratio: 1.0,
            ramp: 1.0,
            partial_starts: [0.0; N],
            partial_envs: [0.0; N],
            wash_start: 0.0,
            wash_env: 0.0,
            strike_env: 0.0,
            splash_env: 0.0,
            sizzle_env: 0.0,
            wash_lp: [0.0; 2],
            carrier_phases: [0.0; N],
            modulator_phases: [0.0; N],
            drifts: [[0.0; 2]; N],
            drift_a: 0.0,
            drift_norm: 0.0,
            since_hit: 0,
            chop_phase: 0.0,
            chop_mix: 0.0,
            gate: 1.0,
            cluster: FmCluster::new(0x7269_6465),
            noise: Noise::new(0x7772_7368),
            drift_noise: Noise::new(0x6469_7274),
            stick: Stick::new(STICK_TOCK_HZ),
            wash: Default::default(),
            sizzle: Default::default(),
            splash: Default::default(),
            grab_coefs: [1.0; N],
            wash_grab_coef: 1.0,
            sizzle_grab_coef: 1.0,
            contact: BandPass::default(),
            contact_env: 0.0,
            contact_coef: 0.0,
        };
        ride.set_sample_rate(sample_rate);
        ride
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.attack_step = 1.0 / (ATTACK_S * sample_rate);
        self.strike_coef = decay_coef(STRIKE_INDEX_TAU_S, sample_rate);
        self.splash_coef = decay_coef(SPLASH_TAU_S, sample_rate);
        self.sizzle_coef = decay_coef(SIZZLE_TAU_S, sample_rate);
        self.wash_lp_a = 1.0 - (-TAU * WASH_LP_HZ / sample_rate).exp();
        self.chop_edge_coef = 1.0 - (-1.0 / (CHOP_EDGE_S * sample_rate)).exp();
        self.chop_hold = (CHOP_HOLD_S * sample_rate) as u32;
        self.chop_fade_step = 1.0 / (CHOP_FADE_IN_S * sample_rate);
        self.tune();
        self.stick.set_sample_rate(sample_rate);
        self.drift_a = 1.0 - (-TAU * DIRT_DRIFT_HZ / sample_rate).exp();
        self.drift_norm = two_pole_norm(self.drift_a);
        self.contact.set(CONTACT_HZ, CONTACT_Q, sample_rate);
        self.contact_coef = decay_coef(CONTACT_TAU_S, sample_rate);
        self.control_counter = 0;
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.partial_envs = [0.0; N];
        self.wash_env = 0.0;
        self.splash_env = 0.0;
        self.sizzle_env = 0.0;
        self.wash_lp = [0.0; 2];
        self.cluster.reset();
        self.stick.reset();
        self.wash.iter_mut().for_each(BandPass::reset);
        self.sizzle.iter_mut().for_each(BandPass::reset);
        self.splash.iter_mut().for_each(BandPass::reset);
        self.release();
        self.contact.reset();
        self.contact_env = 0.0;
    }

    fn release(&mut self) {
        self.grab_coefs = [1.0; N];
        self.wash_grab_coef = 1.0;
        self.sizzle_grab_coef = 1.0;
    }

    pub fn is_grabbed(&self) -> bool {
        self.wash_grab_coef < 1.0
    }

    /// The hand grabs the cymbal, firmer and faster at higher `velocity`. A ride
    /// that is not ringing stays silent; the next hit lets go.
    pub fn choke(&mut self, velocity: f32, grab: f32) {
        if !self.active || self.is_grabbed() {
            return;
        }
        let v = velocity.clamp(0.0, 1.0);
        let firmness = GRAB_SOFTEST + (1.0 - GRAB_SOFTEST) * v;
        let span = grab_time_scale(grab) * self.sample_rate;
        let coef = |hz: f32, shield: f32| {
            (-firmness * (1.0 / GRAB_TAU_S + skin_damping(hz)) / (shield * span)).exp()
        };
        for (k, &(hz, _, _, _)) in PARTIALS.iter().enumerate() {
            let shield = if k == 0 { GRAB_BELL_SHIELD } else { 1.0 };
            self.grab_coefs[k] = coef(hz * PITCH_SCALE * self.pitch_ratio, shield);
        }
        self.wash_grab_coef = coef(GRAB_WASH_HZ * self.pitch_ratio, 1.0);
        self.sizzle_grab_coef = coef(GRAB_SIZZLE_HZ * self.pitch_ratio, 1.0);
        // As loud as the plate was moving under the hand.
        self.contact_env = CONTACT_LEVEL * v.max(MIN_VELOCITY) * self.wash_env * self.wash_gain;
    }

    /// Tunes the wash cluster and every formant to `pitch_ratio` (the bell reads
    /// it each sample). None of them clears its state, so a ringing ride can be
    /// retuned by a new hit.
    fn tune(&mut self) {
        let (sr, ratio) = (self.sample_rate, self.pitch_ratio);
        self.cluster.set(CLUSTER_HZ.map(|hz| hz * ratio), CLUSTER_DRIFT_HZ, sr);
        let banks = [
            (&mut self.wash[..], &WASH_FORMANTS[..]),
            (&mut self.sizzle[..], &SIZZLE_FORMANTS[..]),
            (&mut self.splash[..], &SPLASH_FORMANTS[..]),
        ];
        for (filters, formants) in banks {
            for (bp, &(hz, q, _)) in filters.iter_mut().zip(formants) {
                bp.set(hz * ratio, q, sr);
            }
        }
    }

    /// A machine hit.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// A humanized hit.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        let v = velocity.max(MIN_VELOCITY);
        let bell = (1.0 + VAR_BELL * variation.tone).max(0.0);
        let amps = tilted_partials(v).map(|a| a * bell);
        let wash_gain = v.powf(VEL_WASH_EXP) * (1.0 - VAR_WASH * variation.tone).max(0.0);
        // Each envelope restarts from its current level (relative to the new
        // velocity and tone) and ramps up to full: phases keep running, so no click.
        let scale = if self.active {
            self.velocity / velocity.max(1e-3)
        } else {
            0.0
        };
        let current = |env: f32, start: f32, ramp: f32, ratio: f32| {
            ((start + (1.0 - start) * ramp) * env * scale * ratio).min(1.0)
        };
        for (k, &amp) in amps.iter().enumerate() {
            let ratio = self.partial_amps[k] / amp;
            self.partial_starts[k] =
                current(self.partial_envs[k], self.partial_starts[k], self.ramp, ratio);
        }
        let ratio = self.wash_gain / wash_gain;
        self.wash_start = current(self.wash_env, self.wash_start, self.ramp, ratio);
        self.partial_amps = amps;
        self.strike_index = STRIKE_INDEX * v;
        self.wash_gain = wash_gain;
        self.sizzle_gain = v.powf(VEL_SIZZLE_EXP);
        self.splash_gain = v.powf(VEL_SPLASH_EXP);
        self.decay_scale = v.powf(VEL_DECAY_EXP) * (1.0 + VAR_DECAY * variation.decay).max(0.5);
        let ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        if ratio != self.pitch_ratio {
            self.pitch_ratio = ratio;
            self.tune();
        }
        if !self.active {
            self.carrier_phases = [0.0; N];
            self.modulator_phases = [0.0; N];
        }
        self.active = true;
        self.release();
        self.velocity = velocity;
        self.ramp = 0.0;
        self.partial_envs = [1.0; N];
        self.wash_env = 1.0;
        self.strike_env = 1.0;
        self.splash_env = 1.0;
        self.sizzle_env = 1.0;
        self.stick.strike(velocity, self.sample_rate);
        self.since_hit = 0;
        self.chop_phase = 0.0;
        self.chop_mix = 0.0;
        self.control_counter = 0;
    }

    /// Renders one sample. `decay`, `dirt` and `chop` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, dirt: f32, chop: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let sr = self.sample_rate;
        if self.control_counter == 0 {
            let decay_s = exp_map(DECAY_S, decay) * self.decay_scale;
            for (coef, &(_, _, ratio, _)) in self.partial_coefs.iter_mut().zip(&PARTIALS) {
                *coef = decay_coef(decay_s * ratio, sr);
            }
            self.wash_coef = decay_coef(decay_s * WASH_DECAY_RATIO, sr);
            self.chop_inc = exp_map(CHOP_RATE_HZ, chop) / sr;
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        self.ramp = (self.ramp + self.attack_step).min(1.0);
        let ramp = self.ramp;

        // ---- Bell ----------------------------------------------------------------
        let index = self.strike_index * self.strike_env + DIRT_INDEX * dirt * dirt;
        self.strike_env *= self.strike_coef;
        let drift_depth = DIRT_DRIFT * dirt * self.drift_norm;
        let mut bell = 0.0;
        for (k, &(hz, _, _, ratio)) in PARTIALS.iter().enumerate() {
            let inc = hz * PITCH_SCALE * self.pitch_ratio / sr;
            let wobble = if dirt > 0.0 {
                let lp = &mut self.drifts[k];
                lp[0] += self.drift_a * (self.drift_noise.next_sample() - lp[0]);
                lp[1] += self.drift_a * (lp[0] - lp[1]);
                (drift_depth * lp[1]).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let modulator = (TAU * self.modulator_phases[k]).sin();
            let env = self.partial_envs[k]
                * (self.partial_starts[k] + (1.0 - self.partial_starts[k]) * ramp);
            bell += (TAU * self.carrier_phases[k] + index * modulator).sin()
                * self.partial_amps[k]
                * env;
            self.carrier_phases[k] = (self.carrier_phases[k] + inc).fract();
            self.modulator_phases[k] =
                (self.modulator_phases[k] + inc * ratio * (1.0 + wobble)).fract();
            self.partial_envs[k] *= self.partial_coefs[k] * self.grab_coefs[k];
        }

        // ---- Wash ----------------------------------------------------------------
        let white = self.noise.next_sample();
        let metal = self.cluster.next_sample(CLUSTER_INDEX, CLUSTER_DRIFT) + white * NOISE_MIX;
        let mut wash = 0.0;
        for (bp, &(_, _, gain)) in self.wash.iter_mut().zip(&WASH_FORMANTS) {
            wash += bp.process(metal) * gain;
        }
        self.wash_lp[0] += self.wash_lp_a * (wash - self.wash_lp[0]);
        self.wash_lp[1] += self.wash_lp_a * (self.wash_lp[0] - self.wash_lp[1]);
        let wash = self.wash_lp[1];
        let wash_env = self.wash_env * (self.wash_start + (1.0 - self.wash_start) * ramp);
        self.wash_env *= self.wash_coef * self.wash_grab_coef;
        let mut sizzle = 0.0;
        for (bp, &(_, _, gain)) in self.sizzle.iter_mut().zip(&SIZZLE_FORMANTS) {
            sizzle += bp.process(metal) * gain;
        }
        // Rides the attack ramp, so a re-hit swells in like the rest.
        let sizzle = sizzle * self.sizzle_env * ramp * SIZZLE_LEVEL * self.sizzle_gain;
        self.sizzle_env *= self.sizzle_coef * self.sizzle_grab_coef;

        // ---- Stick on metal ------------------------------------------------------
        let mut splash = 0.0;
        for (bp, &(_, _, gain)) in self.splash.iter_mut().zip(&SPLASH_FORMANTS) {
            splash += bp.process(metal) * gain;
        }
        let tick = splash * self.splash_env * ramp * SPLASH_LEVEL * self.splash_gain
            + self.stick.process(white) * STICK_LEVEL;
        self.splash_env *= self.splash_coef * self.wash_grab_coef;
        let contact = if self.contact_env > SILENCE * SILENCE {
            let c = self.contact.process(white) * self.contact_env;
            self.contact_env *= self.contact_coef;
            c
        } else {
            0.0
        };
        let tick = tick + contact;

        let body = bell * BELL_LEVEL + wash * wash_env * WASH_LEVEL * self.wash_gain + sizzle;
        let out = (body * self.chop_gate(chop) + tick) * self.velocity;

        if self.partial_envs.iter().all(|&e| e < SILENCE)
            && self.wash_env < SILENCE
            && self.contact_env < SILENCE
            && !self.stick.in_contact()
        {
            self.active = false;
        }
        out * OUTPUT_GAIN
    }

    /// Square gate restarting on each hit: the first `CHOP_HOLD_S` pass through,
    /// then the gate fades in at a depth rising with the knob.
    fn chop_gate(&mut self, chop: f32) -> f32 {
        if chop <= 0.0 {
            self.gate = 1.0;
            return 1.0;
        }
        if self.since_hit < self.chop_hold {
            self.since_hit += 1;
        } else {
            self.chop_mix = (self.chop_mix + self.chop_fade_step).min(1.0);
            self.chop_phase = (self.chop_phase + self.chop_inc).fract();
        }
        let depth = (chop * CHOP_DEPTH_RISE).min(1.0) * self.chop_mix;
        let target = if self.chop_phase < 0.5 {
            1.0
        } else {
            1.0 - depth
        };
        self.gate += self.chop_edge_coef * (target - self.gate);
        self.gate
    }
}

/// Bell partial amplitudes for a hit at `velocity`: tilted around the pivot,
/// at the power of the reference amplitudes.
fn tilted_partials(velocity: f32) -> [f32; N] {
    let slope = VEL_TILT * (velocity - 1.0);
    let amps = PARTIALS
        .map(|(hz, amp, _, _)| amp * (hz * PITCH_SCALE / VEL_TILT_PIVOT_HZ).powf(slope));
    let power = |a: &[f32; N]| a.iter().map(|x| x * x).sum::<f32>();
    let norm = (power(&PARTIALS.map(|p| p.1)) / power(&amps)).sqrt();
    amps.map(|a| a * norm)
}

/// Normalization of noise low-passed by two one-poles (coefficient `a`, pole
/// p = 1 - a), which keep a fraction a^4 (1 + p^2) / (1 - p^2)^3 of its power;
/// uniform noise has a variance of 1/3.
fn two_pole_norm(a: f32) -> f32 {
    let p2 = (1.0 - a) * (1.0 - a);
    let power = a.powi(4) * (1.0 + p2) / (1.0 - p2).powi(3);
    (3.0 / power).sqrt()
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
    use crate::voices::GRAB_DEFAULT;

    const SR: f32 = 48_000.0;

    fn render(ride: &mut Ride, n: usize, decay: f32, dirt: f32, chop: f32) -> Vec<f32> {
        (0..n)
            .map(|_| ride.next_sample(decay, dirt, chop))
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn silent_until_triggered() {
        let mut ride = Ride::new(SR);
        assert!(render(&mut ride, 512, 0.5, 0.5, 0.5)
            .iter()
            .all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(dirt, chop) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let mut ride = Ride::new(SR);
            ride.trigger(1.0);
            let out = render(&mut ride, 2 * SR as usize, 1.0, dirt, chop);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            println!("dirt {dirt} chop {chop}: peak {peak:.2}");
            assert!(peak > 0.05 && peak <= 1.5);
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn short_decay_goes_idle() {
        let mut ride = Ride::new(SR);
        ride.trigger(1.0);
        render(&mut ride, 4 * SR as usize, 0.0, 0.2, 0.0);
        assert!(!ride.active);
    }

    #[test]
    fn longer_decay_keeps_more_tail() {
        let tail = |decay: f32| {
            let mut ride = Ride::new(SR);
            ride.trigger(1.0);
            rms(&render(&mut ride, 2 * SR as usize, decay, 0.2, 0.0)[SR as usize..])
        };
        assert!(tail(1.0) > 10.0 * tail(0.3));
    }

    #[test]
    fn chop_gates_the_tail_but_not_the_ping() {
        let mut clean = Ride::new(SR);
        let mut chopped = Ride::new(SR);
        clean.trigger(1.0);
        chopped.trigger(1.0);
        let a = render(&mut clean, SR as usize / 2, 0.6, 0.0, 0.0);
        let b = render(&mut chopped, SR as usize / 2, 0.6, 0.0, 1.0);
        // The first 30 ms are identical.
        let hold = (CHOP_HOLD_S * SR) as usize;
        assert_eq!(a[..hold], b[..hold]);
        // Afterwards, 5 ms windows alternate between open and nearly shut.
        let win = (0.005 * SR) as usize;
        let ratios: Vec<f32> = (SR as usize / 10..SR as usize / 2 - win)
            .step_by(win)
            .map(|i| rms(&b[i..i + win]) / rms(&a[i..i + win]).max(1e-9))
            .collect();
        assert!(ratios.iter().any(|&r| r > 0.8) && ratios.iter().any(|&r| r < 0.2));
    }

    /// RMS frequency (the spectrum's second moment): independent of the gain.
    fn brightness(x: &[f32]) -> f32 {
        let power: f32 = x.iter().map(|s| s * s).sum();
        let diff: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        SR / TAU * (diff / power).sqrt()
    }

    fn hit(velocity: f32) -> Vec<f32> {
        let mut ride = Ride::new(SR);
        ride.trigger(velocity);
        render(&mut ride, 2 * SR as usize, 0.5, 0.2, 0.0)
    }

    #[test]
    fn full_velocity_is_the_reference_tone() {
        let amps = tilted_partials(1.0);
        assert!(amps.iter().zip(&PARTIALS).all(|(a, p)| (a - p.1).abs() < 1e-6));
        let mut ride = Ride::new(SR);
        ride.trigger(1.0);
        assert_eq!(ride.strike_index, STRIKE_INDEX);
        let gains = [ride.wash_gain, ride.sizzle_gain, ride.splash_gain, ride.decay_scale];
        assert_eq!(gains, [1.0; 4]);
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = Ride::new(SR);
        let mut varied = Ride::new(SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        let a = render(&mut plain, 4_800, 0.5, 0.2, 0.3);
        assert_eq!(a, render(&mut varied, 4_800, 0.5, 0.2, 0.3));
    }

    #[test]
    fn bell_hits_ping_over_a_thinner_wash() {
        let hit = |tone: f32| {
            let mut ride = Ride::new(SR);
            ride.trigger_with(1.0, Variation { tone, ..Variation::NONE });
            ride
        };
        let (bell, bow) = (hit(1.0), hit(-1.0));
        assert!(bell.partial_amps.iter().zip(&bow.partial_amps).all(|(a, b)| a > b));
        assert!(bell.wash_gain < bow.wash_gain);
    }

    #[test]
    fn variation_retunes_the_cymbal() {
        let mut ride = Ride::new(SR);
        ride.trigger_with(1.0, Variation { pitch: 1.0, decay: 1.0, tone: 0.0 });
        let cents = 1200.0 * ride.pitch_ratio.log2();
        assert!((cents - VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        assert!(ride.decay_scale > 1.0);
        ride.trigger(1.0);
        assert_eq!(ride.pitch_ratio, 1.0);
    }

    #[test]
    fn softer_hits_are_cleaner_pings() {
        let [soft, normal, hard] = [0.25, 0.7, 1.0].map(|v| brightness(&hit(v)[..SR as usize / 2]));
        println!("{soft:.0} < {normal:.0} < {hard:.0} Hz");
        assert!(soft < normal && normal < hard);
        assert!(hard > 1.2 * soft);
    }

    #[test]
    fn softer_hits_fade_sooner() {
        // Tail against head, so the velocity gain cancels out.
        let sustain = |velocity: f32| {
            let x = hit(velocity);
            rms(&x[SR as usize..]) / rms(&x[..SR as usize / 10])
        };
        let (soft, hard) = (sustain(0.25), sustain(1.0));
        assert!(hard > 1.5 * soft, "{hard} vs {soft}");
    }

    #[test]
    fn rehit_at_another_velocity_keeps_every_level() {
        // Ringing softly, hit hard: each partial and the wash restart from the
        // amplitude they had, whatever the change of tone.
        // Amplitudes at the instant of the hit, before the ramp moves.
        let partials = |r: &Ride| -> [f32; N] {
            std::array::from_fn(|k| {
                let start = r.partial_starts[k];
                let env = r.partial_envs[k] * (start + (1.0 - start) * r.ramp);
                env * r.partial_amps[k] * r.velocity
            })
        };
        let wash = |r: &Ride| {
            let env = r.wash_env * (r.wash_start + (1.0 - r.wash_start) * r.ramp);
            env * r.wash_gain * r.velocity
        };
        let mut ride = Ride::new(SR);
        ride.trigger(0.3);
        render(&mut ride, SR as usize / 2, 0.6, 0.0, 0.0);
        let (before, wash_before) = (partials(&ride), wash(&ride));
        ride.trigger(1.0);
        let close = |a: f32, b: f32| (a - b).abs() <= 0.01 * b;
        for (k, (a, b)) in partials(&ride).iter().zip(&before).enumerate() {
            assert!(close(*a, *b), "partial {k}: {a} vs {b}");
        }
        assert!(close(wash(&ride), wash_before), "wash: {} vs {wash_before}", wash(&ride));
    }

    #[test]
    fn dirt_spreads_the_spectrum() {
        // More FM index -> more zero crossings in the tail.
        let crossings = |dirt: f32| {
            let mut ride = Ride::new(SR);
            ride.trigger(1.0);
            let out = render(&mut ride, SR as usize / 2, 0.6, dirt, 0.0);
            out[SR as usize / 10..]
                .windows(2)
                .filter(|p| p[0] < 0.0 && p[1] >= 0.0)
                .count()
        };
        assert!(crossings(1.0) > crossings(0.0));
    }

    /// A long ride (`dirt`, `chop`) grabbed 300 ms after the hit at Grab `grab`,
    /// and the same ride left to ring.
    fn grabbed(velocity: f32, grab: f32, dirt: f32, chop: f32) -> (Vec<f32>, Vec<f32>, Ride) {
        let mut ride = Ride::new(SR);
        ride.trigger(1.0);
        let mut free = Ride::new(SR);
        free.trigger(1.0);
        let n = 3 * SR as usize / 10;
        let mut out = render(&mut ride, n, 0.9, dirt, chop);
        ride.choke(velocity, grab);
        out.extend(render(&mut ride, SR as usize, 0.9, dirt, chop));
        (out, render(&mut free, n + SR as usize, 0.9, dirt, chop), ride)
    }

    #[test]
    fn grab_chokes_the_ride() {
        // A soft hand leaves a little more of the bell.
        for &(velocity, dirt, chop, left) in
            &[(1.0, 0.0, 0.0, 0.01), (0.3, 0.0, 0.0, 0.03), (1.0, 1.0, 1.0, 0.01)]
        {
            let (choked, free, ride) = grabbed(velocity, GRAB_DEFAULT, dirt, chop);
            // 300 ms after the grab.
            let at = |x: &[f32]| rms(&x[28_800..31_200]);
            println!("velocity {velocity} dirt {dirt} chop {chop}: {:.5} vs {:.4}",
                at(&choked), at(&free));
            assert_eq!(choked[..14_400], free[..14_400], "the hit itself changed");
            assert!(at(&choked) < left * at(&free));
            assert!(choked.iter().all(|s| s.is_finite() && s.abs() <= 1.5));
            assert!(!ride.active, "still ringing a second after the grab");
        }
    }

    #[test]
    fn firmer_grabs_choke_faster() {
        // 100-150 ms into the grab.
        let tail =
            |velocity| rms(&grabbed(velocity, GRAB_DEFAULT, 0.0, 0.0).0[19_200..21_600]);
        assert!(tail(1.0) < 0.5 * tail(0.3), "{} vs {}", tail(1.0), tail(0.3));
    }

    #[test]
    fn the_grab_knob_sets_the_speed() {
        // 100-150 ms into the grab.
        let tail = |grab| rms(&grabbed(0.7, grab, 0.0, 0.0).0[19_200..21_600]);
        let (slow, default, sharp) = (tail(0.0), tail(GRAB_DEFAULT), tail(1.0));
        println!("grab 0: {slow:.5}, default: {default:.5}, 1: {sharp:.5}");
        assert!(slow > 2.0 * default);
        assert!(default > 2.0 * sharp);
    }

    #[test]
    fn the_bell_resists_the_hand() {
        let mut ride = Ride::new(SR);
        ride.trigger(1.0);
        render(&mut ride, 4_800, 0.9, 0.0, 0.0);
        let before = ride.partial_envs;
        ride.choke(1.0, GRAB_DEFAULT);
        render(&mut ride, 2_400, 0.9, 0.0, 0.0);
        // 50 ms on, what is left of the bell against the loudest bow partial.
        let left = |k: usize| ride.partial_envs[k] / before[k];
        assert!(left(0) > 0.3, "bell at {}", left(0));
        assert!(left(0) > 10.0 * left(5), "bell {} vs bow {}", left(0), left(5));
    }

    #[test]
    fn grabbing_a_still_ride_is_silent() {
        let mut ride = Ride::new(SR);
        ride.choke(1.0, GRAB_DEFAULT);
        assert!(!ride.is_grabbed());
        assert!(render(&mut ride, 512, 0.5, 0.0, 0.0).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn next_hit_lets_go() {
        let (_, _, mut ride) = grabbed(1.0, GRAB_DEFAULT, 0.0, 0.0);
        ride.trigger(1.0);
        assert!(!ride.is_grabbed());
        let mut fresh = Ride::new(SR);
        fresh.trigger(1.0);
        let after = render(&mut ride, 24_000, 0.9, 0.0, 0.0);
        let fresh = render(&mut fresh, 24_000, 0.9, 0.0, 0.0);
        let ratio = rms(&after[12_000..]) / rms(&fresh[12_000..]);
        assert!((ratio - 1.0).abs() < 0.1, "tail at {ratio} of a fresh hit");
    }
}
