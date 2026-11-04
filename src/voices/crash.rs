//! Crash: at `Abrasiveness` 0, a bank of 128 inharmonic metal modes, about
//! four per critical band of the ear so they fuse into a shimmering wash
//! instead of notes, over a little formant-shaped noise. Each mode rings only
//! briefly (lines a few Hz wide, like the countless coupled modes of a real
//! cymbal, not the pure lines of a bell): the stick strikes them all, then a
//! noise excitation keeps feeding each one with its own decay. The highs are
//! there from the hit; only the 1.5-4 kHz modes bloom (~+10 dB over ~150 ms),
//! and the low modes die out fast.
//!
//! Turning `Abrasiveness` up crossfades the modes into a chaotic FM cluster, both
//! grainy, through two groups of broad metallic formants: the low group (body)
//! peaks right on the hit and falls; the high group (wash) blooms by ~13 dB over
//! the first ~100 ms then fades slowly. It also adds bit-crushing (relative to
//! the envelope), asymmetrical clipping and high-frequency bite. `Grit-Buffer`
//! freezes micro-windows of the crash and loops them erratically.
//!
//! A choke (hand grab) damps the whole plate: the excitation dies within tens of
//! milliseconds and every mode gets the hand's damping on top of its own. Skin
//! damping grows with the plate's velocity, so with frequency: the highs go
//! first (a low-pass sliding down) and a brief low thud is left. The skin
//! touching the vibrating metal adds a short buzz.

use super::cymbal::{skin_damping, FmCluster, Grain};
use super::{
    asym_tanh, grab_time_scale, BandPass, DcBlocker, HighPass, Noise, Resonator, Stick, Variation,
};

// ---- Modes (clean metal) -------------------------------------------------------------

/// Number of modes, spread evenly on the ERB scale (equal critical bandwidths of
/// the ear) between these frequencies, each jittered by up to `MODE_JITTER` of
/// the spacing.
const MODE_COUNT: usize = 128;
const MODE_RANGE_HZ: (f32, f32) = (400.0, 14_000.0);
const MODE_JITTER: f32 = 0.4;
/// Mode gain (dB) along the spectrum, interpolated in log frequency, plus up to
/// `MODE_GAIN_SPREAD_DB` of random spread (acoustic reference: -40 / -20 dB at
/// 60-150 / 150-400 Hz, loud 400 Hz-1 kHz on the hit, flat 1.6-10 kHz, then falling).
const MODE_GAIN_DB: [(f32, f32); 7] = [
    (400.0, -14.0),
    (700.0, -7.0),
    (1_200.0, -14.0),
    (2_500.0, -2.0),
    (4_000.0, 0.0),
    (9_000.0, -6.0),
    (14_000.0, -13.0),
];
const MODE_GAIN_SPREAD_DB: f32 = 6.0;
/// Ring time of each mode, which sets the width of its line (1 / (pi * tau) Hz):
/// this at 1 kHz, shorter higher up (`(1 kHz / f)^MODE_RING_SLOPE`). Damping grows
/// with frequency on real metal, and wider lines keep the sparse high modes from
/// standing out as whistles.
const MODE_RING_S: f32 = 0.06;
const MODE_RING_SLOPE: f32 = 0.9;
/// Decay of each mode's excitation relative to the `Decay` time, along the
/// spectrum (reference: the 400 Hz-1 kHz hit fades within ~100 ms, 1.5-10 kHz
/// holds), plus a random factor within +/-
/// `MODE_TAU_SPREAD`.
const MODE_TAU_RATIO: [(f32, f32); 7] = [
    (400.0, 0.1),
    (700.0, 0.3),
    (1_500.0, 1.0),
    (3_000.0, 1.2),
    (6_000.0, 1.0),
    (9_000.0, 1.0),
    (14_000.0, 0.7),
];
const MODE_TAU_SPREAD: f32 = 0.3;
/// Bloom: how far under its final level each mode starts, peaking at 2.5 kHz
/// (reference: that band rises ~10 dB between the hit and 100-250 ms).
const MODE_BLOOM: [(f32, f32); 5] = [
    (1_200.0, 0.0),
    (1_800.0, 0.5),
    (2_500.0, 0.85),
    (4_500.0, 0.5),
    (7_000.0, 0.0),
];
/// The stick's strike: a short noise burst, so every mode starts with its own
/// random phase and strength, then the sustained excitation.
const STRIKE_TAU_S: f32 = 0.0003;
const STRIKE_LEVEL: f32 = 5.0;
/// Each resonator leaks a little low end; summed over 128 modes it would fill
/// the 60-400 Hz band (reference: -40 / -20 dB). Two one-pole high-passes.
const MODE_HP_HZ: f32 = 350.0;
const MODE_LEVEL: f32 = 0.009;
/// Formant noise under the modes at Abrasiveness 0, filling between them.
const CLEAN_NOISE_LEVEL: f32 = 0.3;

// ---- Metal source ------------------------------------------------------------------

const CLUSTER_HZ: [f32; 6] = [331.0, 487.0, 709.0, 953.0, 1_279.0, 1_621.0];
const CLUSTER_INDEX: f32 = 3.0;
const CLUSTER_DRIFT_HZ: f32 = 8.0;
const CLUSTER_DRIFT: f32 = 0.02;
const CLUSTER_MIX: f32 = 1.0;
const NOISE_MIX: f32 = 0.8;
const GRAIN_RATE_HZ: f32 = 800.0;
const GRAIN_TAU_S: f32 = 0.0005;
/// The grain sounds like dirt, so it belongs to `Abrasiveness`: depth = this * A^2.
const GRAIN_MAX_DEPTH: f32 = 0.6;

/// Formants (Hz, Q, gain) on the bumps of the reference crash spectrum. Broad
/// enough to stay a wash, not notes.
const BODY_FORMANTS: [(f32, f32, f32); 4] = [
    (380.0, 1.0, 0.6),
    (650.0, 1.0, 1.2),
    (1_260.0, 4.0, 0.8),
    (1_780.0, 4.0, 1.0),
];
const WASH_FORMANTS: [(f32, f32, f32); 5] = [
    (2_520.0, 4.0, 1.0),
    (3_175.0, 4.0, 1.0),
    (4_000.0, 3.0, 1.0),
    (5_300.0, 3.0, 0.8),
    (8_900.0, 2.0, 0.25),
];
/// The broad body formants leak highs on their 6 dB/octave skirts, which would
/// fill the wash band before it blooms: two one-poles darken the body group.
const BODY_LP_HZ: f32 = 3_000.0;
/// Index of the first wash formant that `Abrasiveness` lifts (the bite).
const BITE_FROM: usize = 2;
const BITE_GAIN: f32 = 1.5;
/// Makes up for the power the narrow formants take out of the source.
const BODY_GAIN: f32 = 1.5;
const WASH_GAIN: f32 = 1.5;

// ---- Envelopes ---------------------------------------------------------------------

/// Wash decay time constant mapped by `Decay` (reference: ~10 dB/s, tau ~0.9 s).
const DECAY_S: (f32, f32) = (0.2, 2.5);
/// The wash starts this low (-20 dB) and blooms up to full level in ~150 ms.
const WASH_START: f32 = 0.1;
const BLOOM_TAU_S: f32 = 0.090;
/// The body falls fast to this share, then follows the wash.
const BODY_SUSTAIN: f32 = 0.45;
const BODY_FAST_RATIO: f32 = 0.1;
const BODY_FAST_TAU_S: (f32, f32) = (0.040, 0.150);
const ATTACK_S: f32 = 0.0005;

/// Stick on metal: a bright "tock".
const STICK_TOCK_HZ: f32 = 4_000.0;
const STICK_LEVEL: f32 = 0.3;

// ---- Velocity ----------------------------------------------------------------------

/// A full-velocity hit is the reference crash. Softer hits push less energy up
/// into the high modes: the spectrum tilts by `6 * VEL_TILT * (v - 1)` dB per
/// octave around the pivot (-2.2 dB/oct at 0.7), at the same power, so the
/// velocity gain alone sets the level. The bloom depth follows `v`, and the decay
/// time `v^VEL_DECAY_EXP`.
const VEL_TILT: f32 = 1.2;
const VEL_TILT_PIVOT_HZ: f32 = 2_000.0;
const VEL_DECAY_EXP: f32 = 0.3;
/// Keeps the tilt finite on a near-silent hit.
const MIN_VELOCITY: f32 = 0.05;

// ---- Humanized hits ----------------------------------------------------------------

/// `Variation`, unit deviation at full Randomness: the whole cymbal (modes,
/// formants, FM cluster) shifts by a few cents and the decay by a few percent.
/// `tone` is where the stick lands: on the edge the whole plate crashes, darker
/// and wider, on the bow it stays brighter, so it tilts the spectrum like a
/// softer hit, by `6 * VAR_TILT` dB per octave per unit.
const VAR_PITCH_CENTS: f32 = 10.0;
const VAR_DECAY: f32 = 0.08;
const VAR_TILT: f32 = 0.3;

// ---- Abrasiveness ------------------------------------------------------------------

/// Bit depth relative to the envelope, from nearly clean to crushed.
const BITS: (f32, f32) = (14.0, 3.0);
/// The crushed and clipped signals fade in over the first half of the knob.
const CRUSH_FADE: f32 = 2.0;
const CLIP_MAX_GAIN: f32 = 6.0;
const CLIP_MAX_BIAS: f32 = 0.2;

// ---- Grit-Buffer -------------------------------------------------------------------

/// Freezes per second at full knob (and the slowest rate just above 0).
const GRIT_RATE_HZ: (f32, f32) = (1.0, 12.0);
/// Window length and how many times it plays.
const GRIT_WINDOW_S: (f32, f32) = (0.005, 0.040);
const GRIT_REPEATS: (f32, f32) = (2.0, 12.0);
/// Chance, at each pass, that the read head jumps by up to a third of a window.
const GRIT_JUMP_CHANCE: f32 = 0.3;
/// Fades at each pass, so the loop buzzes rather than clicks.
const GRIT_FADE_S: f32 = 0.001;
/// Power of two, long enough for the longest window plus jumps at 192 kHz.
const GRIT_LEN: usize = 16_384;

// ---- Choke (hand grab) -------------------------------------------------------------

/// Time constant of the grab's damping, from the softest to the firmest grab, at
/// the default Grab (`grab_time_scale` scales it and the skin's damping).
const GRAB_TAU_S: (f32, f32) = (0.070, 0.030);
/// The hand's damping on the whole sound: a 12 dB/oct low-pass sliding, in log
/// frequency along with the grab, from the first to the second cutoff.
const GRAB_LP_HZ: (f32, f32) = (12_000.0, 400.0);
/// The skin buzzing on the vibrating metal: band-passed noise, as loud as the
/// cymbal was ringing.
const CONTACT_HZ: f32 = 700.0;
const CONTACT_Q: f32 = 0.8;
const CONTACT_TAU_S: f32 = 0.006;
const CONTACT_LEVEL: f32 = 0.5;

/// Brings the mix to a peak of ~0.4 before the abrasive clipper, where tanh is
/// still nearly linear: low Abrasiveness stays clean.
const MIX_GAIN: f32 = 0.075;
const OUTPUT_GAIN: f32 = 3.3;
const CONTROL_PERIOD: u32 = 16;
const SILENCE: f32 = 1e-4;

#[derive(Debug)]
pub struct Crash {
    sample_rate: f32,
    attack_step: f32,
    bloom_coef: f32,
    body_lp_a: f32,

    control_counter: u32,
    wash_coef: f32,
    body_fast_coef: f32,
    crush_levels: f32,

    active: bool,
    /// Decay time scale of the current hit (velocity and variation).
    decay_scale: f32,
    /// Pitch ratio the modes, formants and cluster are tuned to.
    pitch_ratio: f32,
    velocity: f32,
    ramp: f32,
    wash_env: f32,
    bloom: f32,
    body_fast: f32,
    body_lp: [f32; 2],
    strike: f32,
    strike_coef: f32,
    /// Decay time the mode coefficients were computed for.
    mode_decay_s: f32,

    modes: [Resonator; MODE_COUNT],
    mode_hz: [f32; MODE_COUNT],
    mode_gain: [f32; MODE_COUNT],
    /// `ln(f / VEL_TILT_PIVOT_HZ)` of each mode, for the velocity tilt.
    mode_log_hz: [f32; MODE_COUNT],
    /// `sum(mode_gain^2)`: the power the tilt keeps.
    mode_power: f32,
    /// `mode_gain` tilted for the current hit's velocity.
    hit_gain: [f32; MODE_COUNT],
    mode_tau_ratio: [f32; MODE_COUNT],
    mode_ring: [f32; MODE_COUNT],
    mode_env: [f32; MODE_COUNT],
    mode_env_coef: [f32; MODE_COUNT],
    mode_bloom: [f32; MODE_COUNT],
    mode_hp: [HighPass; 2],

    cluster: FmCluster,
    noise: Noise,
    grain: Grain,
    stick: Stick,
    body: [BandPass; BODY_FORMANTS.len()],
    wash: [BandPass; WASH_FORMANTS.len()],
    /// Velocity tilt of each formant.
    body_tilt: [f32; BODY_FORMANTS.len()],
    wash_tilt: [f32; WASH_FORMANTS.len()],
    dc: DcBlocker,

    grit: Box<[f32]>,
    grit_pos: usize,
    grit_rng: Noise,
    /// Remaining passes of the current loop (0 = not looping).
    grit_passes: u32,
    grit_start: usize,
    grit_len: usize,
    grit_index: usize,
    grit_fade: usize,
    out_level: f32,

    /// Damping of the hand on the plate: 1 while free, falling to 0 once grabbed.
    grab: f32,
    /// Per-sample decay of `grab`: 1 while free.
    grab_coef: f32,
    /// The grab's low-pass, following the output while free.
    damp_a: f32,
    damp_lp: [f32; 2],
    contact: BandPass,
    contact_env: f32,
    contact_coef: f32,
}

impl Crash {
    pub fn new(sample_rate: f32) -> Self {
        let mut crash = Self {
            sample_rate,
            attack_step: 0.0,
            bloom_coef: 0.0,
            body_lp_a: 0.0,
            control_counter: 0,
            wash_coef: 0.0,
            body_fast_coef: 0.0,
            crush_levels: 0.0,
            active: false,
            decay_scale: 1.0,
            pitch_ratio: 1.0,
            velocity: 0.0,
            ramp: 0.0,
            wash_env: 0.0,
            bloom: 0.0,
            body_fast: 0.0,
            body_lp: [0.0; 2],
            strike: 0.0,
            strike_coef: 0.0,
            mode_decay_s: f32::NAN,
            modes: std::array::from_fn(|_| Resonator::default()),
            mode_hz: [0.0; MODE_COUNT],
            mode_gain: [0.0; MODE_COUNT],
            mode_log_hz: [0.0; MODE_COUNT],
            mode_power: 0.0,
            hit_gain: [0.0; MODE_COUNT],
            mode_tau_ratio: [0.0; MODE_COUNT],
            mode_ring: [MODE_RING_S; MODE_COUNT],
            mode_env: [0.0; MODE_COUNT],
            mode_env_coef: [1.0; MODE_COUNT],
            mode_bloom: [0.0; MODE_COUNT],
            mode_hp: Default::default(),
            cluster: FmCluster::new(0x6372_7368),
            noise: Noise::new(0x6e6f_6973),
            grain: Grain::new(GRAIN_RATE_HZ, GRAIN_TAU_S, 0x6772_6169),
            stick: Stick::new(STICK_TOCK_HZ),
            body: Default::default(),
            wash: Default::default(),
            body_tilt: [1.0; BODY_FORMANTS.len()],
            wash_tilt: [1.0; WASH_FORMANTS.len()],
            dc: DcBlocker::default(),
            grit: vec![0.0; GRIT_LEN].into_boxed_slice(),
            grit_pos: 0,
            grit_rng: Noise::new(0x6772_6974),
            grit_passes: 0,
            grit_start: 0,
            grit_len: 1,
            grit_index: 0,
            grit_fade: 1,
            out_level: 0.0,
            grab: 1.0,
            grab_coef: 1.0,
            damp_a: 1.0,
            damp_lp: [0.0; 2],
            contact: BandPass::default(),
            contact_env: 0.0,
            contact_coef: 0.0,
        };
        crash.lay_out_modes();
        crash.set_sample_rate(sample_rate);
        crash
    }

    /// Picks the modes once: same seed, same cymbal.
    fn lay_out_modes(&mut self) {
        let mut rng = Noise::new(0x6d6f_6465);
        let (lo, hi) = (erb_number(MODE_RANGE_HZ.0), erb_number(MODE_RANGE_HZ.1));
        let step = (hi - lo) / MODE_COUNT as f32;
        for k in 0..MODE_COUNT {
            let erb = lo + step * (k as f32 + 0.5 + MODE_JITTER * rng.next_sample());
            let hz = erb_to_hz(erb);
            self.mode_hz[k] = hz;
            let db = interp_log(&MODE_GAIN_DB, hz) + 0.5 * MODE_GAIN_SPREAD_DB * rng.next_sample();
            let ring = MODE_RING_S * (1_000.0 / hz).powf(MODE_RING_SLOPE);
            self.mode_ring[k] = ring;
            // Driven by noise, a resonator's level grows as sqrt(ring time): even
            // that out so the gain table alone shapes the spectrum.
            self.mode_gain[k] = 10f32.powf(db / 20.0) * (MODE_RING_S / ring).sqrt();
            self.mode_log_hz[k] = (hz / VEL_TILT_PIVOT_HZ).ln();
            self.mode_tau_ratio[k] =
                interp_log(&MODE_TAU_RATIO, hz) * (1.0 + MODE_TAU_SPREAD * rng.next_sample());
            self.mode_bloom[k] = interp_log(&MODE_BLOOM, hz);
        }
        self.mode_power = self.mode_gain.iter().map(|g| g * g).sum();
        self.hit_gain = self.mode_gain;
    }

    /// Tilts the modes and formants for a hit at `velocity` landing at `tone`
    /// (128 exponentials, once per hit), keeping their power.
    fn set_hit_tone(&mut self, velocity: f32, tone: f32) {
        let slope = VEL_TILT * (velocity.max(MIN_VELOCITY) - 1.0) - VAR_TILT * tone;
        let mut power = 0.0;
        for k in 0..MODE_COUNT {
            let g = self.mode_gain[k] * (slope * self.mode_log_hz[k]).exp();
            self.hit_gain[k] = g;
            power += g * g;
        }
        let norm = (self.mode_power / power.max(1e-20)).sqrt();
        self.hit_gain.iter_mut().for_each(|g| *g *= norm);

        let tilt = |hz: f32| (hz / VEL_TILT_PIVOT_HZ).powf(slope);
        let formants = BODY_FORMANTS.iter().chain(&WASH_FORMANTS);
        let (plain, tilted) = formants.fold((0.0, 0.0), |(p, t), &(hz, _, gain)| {
            (p + gain * gain, t + (gain * tilt(hz)).powi(2))
        });
        let norm = (plain / f32::max(tilted, 1e-20)).sqrt();
        for (t, &(hz, _, _)) in self.body_tilt.iter_mut().zip(&BODY_FORMANTS) {
            *t = tilt(hz) * norm;
        }
        for (t, &(hz, _, _)) in self.wash_tilt.iter_mut().zip(&WASH_FORMANTS) {
            *t = tilt(hz) * norm;
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.attack_step = 1.0 / (ATTACK_S * sample_rate);
        self.bloom_coef = decay_coef(BLOOM_TAU_S, sample_rate);
        self.body_lp_a = 1.0 - (-std::f32::consts::TAU * BODY_LP_HZ / sample_rate).exp();
        self.strike_coef = decay_coef(STRIKE_TAU_S, sample_rate);
        self.mode_decay_s = f32::NAN;
        for hp in self.mode_hp.iter_mut() {
            hp.set(MODE_HP_HZ, sample_rate);
        }
        self.tune();
        self.grain.set_sample_rate(sample_rate);
        self.stick.set_sample_rate(sample_rate);
        self.dc.set_sample_rate(sample_rate);
        self.grit_fade = ((GRIT_FADE_S * sample_rate) as usize).max(1);
        self.contact.set(CONTACT_HZ, CONTACT_Q, sample_rate);
        self.contact_coef = decay_coef(CONTACT_TAU_S, sample_rate);
        self.control_counter = 0;
    }

    /// Tunes the modes, formants and FM cluster to `pitch_ratio`. None of them
    /// clears its state, so a ringing cymbal can be retuned by a new hit.
    fn tune(&mut self) {
        let (sr, ratio) = (self.sample_rate, self.pitch_ratio);
        for k in 0..MODE_COUNT {
            self.modes[k].set(self.mode_hz[k] * ratio, self.mode_ring[k], sr);
        }
        self.cluster.set(CLUSTER_HZ.map(|hz| hz * ratio), CLUSTER_DRIFT_HZ, sr);
        for (bp, &(hz, q, _)) in self.body.iter_mut().zip(&BODY_FORMANTS) {
            bp.set(hz * ratio, q, sr);
        }
        for (bp, &(hz, q, _)) in self.wash.iter_mut().zip(&WASH_FORMANTS) {
            bp.set(hz * ratio, q, sr);
        }
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.wash_env = 0.0;
        self.body_fast = 0.0;
        self.body_lp = [0.0; 2];
        self.strike = 0.0;
        self.modes.iter_mut().for_each(Resonator::reset);
        self.mode_env = [0.0; MODE_COUNT];
        self.mode_hp.iter_mut().for_each(HighPass::reset);
        self.cluster.reset();
        self.stick.reset();
        self.body.iter_mut().for_each(BandPass::reset);
        self.wash.iter_mut().for_each(BandPass::reset);
        self.dc.reset();
        self.grit.fill(0.0);
        self.grit_passes = 0;
        self.out_level = 0.0;
        self.release();
        self.contact.reset();
        self.contact_env = 0.0;
    }

    /// Lets go of the cymbal: the modes get their own ring times back.
    fn release(&mut self) {
        if self.is_grabbed() {
            self.grab = 1.0;
            self.grab_coef = 1.0;
            self.tune();
        }
    }

    /// Low-pass cutoff for the current `grab`.
    fn set_damping(&mut self) {
        let (start, end) = GRAB_LP_HZ;
        let hz = end * (start / end).powf(self.grab);
        self.damp_a = 1.0 - (-std::f32::consts::TAU * hz / self.sample_rate).exp();
    }

    pub fn is_grabbed(&self) -> bool {
        self.grab_coef < 1.0
    }

    /// The hand grabs the cymbal, firmer and faster at higher `velocity` and
    /// sharper at higher `grab` (the Grab knob). A crash that is not ringing stays
    /// silent; the next hit lets go.
    pub fn choke(&mut self, velocity: f32, grab: f32) {
        if !self.active || self.is_grabbed() {
            return;
        }
        let v = velocity.clamp(0.0, 1.0);
        let scale = grab_time_scale(grab);
        let tau = (GRAB_TAU_S.0 + (GRAB_TAU_S.1 - GRAB_TAU_S.0) * v) * scale;
        self.grab_coef = decay_coef(tau, self.sample_rate);
        self.set_damping();
        // The hand damps every mode, the highs most (128 coefficients, once per grab).
        let (sr, ratio) = (self.sample_rate, self.pitch_ratio);
        for k in 0..MODE_COUNT {
            let hz = self.mode_hz[k] * ratio;
            let tau = 1.0 / (1.0 / self.mode_ring[k] + skin_damping(hz) / scale);
            self.modes[k].set(hz, tau, sr);
        }
        // As loud as the plate was moving under the hand.
        self.contact_env = CONTACT_LEVEL * v.max(MIN_VELOCITY) * self.wash_env * self.velocity;
        // The loop playing now ends, no new one starts.
        self.grit_passes = self.grit_passes.min(1);
    }

    /// Strikes the cymbal again: a machine hit. The filters keep ringing, the
    /// envelopes restart from the current level so a re-hit adds to the wash.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// Strikes the cymbal again with a humanized hit's deviations.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        if !self.active {
            self.ramp = 0.0;
        }
        self.active = true;
        self.release();
        self.velocity = velocity;
        self.decay_scale = velocity.max(MIN_VELOCITY).powf(VEL_DECAY_EXP)
            * (1.0 + VAR_DECAY * variation.decay).max(0.5);
        self.set_hit_tone(velocity, variation.tone);
        let ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        // ~140 coefficients: only when the pitch moves.
        if ratio != self.pitch_ratio {
            self.pitch_ratio = ratio;
            self.tune();
        }
        self.wash_env = 1.0;
        self.bloom = 1.0;
        self.body_fast = 1.0;
        self.strike = 1.0;
        self.mode_env = [1.0; MODE_COUNT];
        self.stick.strike(velocity, self.sample_rate);
        self.control_counter = 0;
    }

    /// Renders one sample. `decay`, `abrasiveness` and `grit` are normalized 0..1.
    pub fn next_sample(&mut self, decay: f32, abrasiveness: f32, grit: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let sr = self.sample_rate;
        let a = abrasiveness;
        if self.control_counter == 0 {
            let decay_s = exp_map(DECAY_S, decay) * self.decay_scale;
            self.wash_coef = decay_coef(decay_s, sr);
            let fast = (decay_s * BODY_FAST_RATIO).clamp(BODY_FAST_TAU_S.0, BODY_FAST_TAU_S.1);
            self.body_fast_coef = decay_coef(fast, sr);
            self.crush_levels = (BITS.0 + (BITS.1 - BITS.0) * a).exp2() * 0.5;
            // 128 exponentials: only when the knob moves or a hit changes velocity.
            if (decay_s - self.mode_decay_s).abs() > 1e-3 * decay_s || self.mode_decay_s.is_nan() {
                self.mode_decay_s = decay_s;
                for (coef, &ratio) in self.mode_env_coef.iter_mut().zip(&self.mode_tau_ratio) {
                    *coef = decay_coef(decay_s * ratio, sr);
                }
            }
            if self.is_grabbed() {
                self.set_damping();
            }
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        // ---- Metal source ------------------------------------------------------
        let white = self.noise.next_sample();
        // Abrasiveness crossfades the clean modes into the FM cluster.
        let fm = a;
        let cluster = if fm > 0.0 {
            self.cluster.next_sample(CLUSTER_INDEX, CLUSTER_DRIFT) * CLUSTER_MIX * fm
        } else {
            0.0
        };
        let metal = (cluster + white * NOISE_MIX)
            * self.grain.next_gain(GRAIN_MAX_DEPTH * a * a);

        let mut body = 0.0;
        for ((bp, &(_, _, gain)), tilt) in
            self.body.iter_mut().zip(&BODY_FORMANTS).zip(self.body_tilt)
        {
            body += bp.process(metal) * gain * tilt;
        }
        self.body_lp[0] += self.body_lp_a * (body - self.body_lp[0]);
        self.body_lp[1] += self.body_lp_a * (self.body_lp[0] - self.body_lp[1]);
        let body = self.body_lp[1];
        let mut wash = 0.0;
        for (k, (bp, &(_, _, gain))) in self.wash.iter_mut().zip(&WASH_FORMANTS).enumerate() {
            let bite = if k >= BITE_FROM {
                1.0 + BITE_GAIN * a
            } else {
                1.0
            };
            wash += bp.process(metal) * gain * bite * self.wash_tilt[k];
        }

        // ---- Envelopes -------------------------------------------------------------
        self.ramp = (self.ramp + self.attack_step).min(1.0);
        let level = self.ramp * self.velocity;
        // The formant wash only blooms with the FM cluster: clean highs are there at
        // once. Softer hits bloom less.
        let bloom = self.bloom * self.velocity;
        let wash_amp = self.wash_env * (1.0 - (1.0 - WASH_START) * bloom * fm);
        let body_amp = self.wash_env * BODY_SUSTAIN + self.body_fast * (1.0 - BODY_SUSTAIN);
        let (body_amp, wash_amp) = (body_amp * self.grab, wash_amp * self.grab);
        self.wash_env *= self.wash_coef;
        self.bloom *= self.bloom_coef;
        self.body_fast *= self.body_fast_coef;

        // ---- Modes ------------------------------------------------------------------
        let modal = if fm < 1.0 {
            let hit = self.strike * STRIKE_LEVEL;
            // A grab stops feeding the modes, which then ring out on their own.
            let excitation = white * self.grab;
            let mut sum = 0.0;
            for k in 0..MODE_COUNT {
                // Blooming modes start under their final level and rise as `bloom` falls.
                let drive = (hit + self.mode_env[k]) * (1.0 - self.mode_bloom[k] * bloom);
                sum += self.modes[k].process(excitation * drive * self.hit_gain[k]);
                self.mode_env[k] *= self.mode_env_coef[k];
            }
            let sum = self.mode_hp.iter_mut().fold(sum, |x, hp| hp.process(x));
            sum * self.velocity * MODE_LEVEL * (1.0 - fm)
        } else {
            0.0
        };
        self.strike *= self.strike_coef;
        self.grab *= self.grab_coef;

        let contact = if self.contact_env > SILENCE * SILENCE {
            let c = self.contact.process(white) * self.contact_env;
            self.contact_env *= self.contact_coef;
            c
        } else {
            0.0
        };

        let noise_level = CLEAN_NOISE_LEVEL + (1.0 - CLEAN_NOISE_LEVEL) * fm;
        let stick = self.stick.process(white) * STICK_LEVEL;
        let mut out = ((body * body_amp * BODY_GAIN + wash * wash_amp * WASH_GAIN)
            * level
            * noise_level
            + modal
            + stick * self.velocity
            + contact)
            * MIX_GAIN;

        // ---- Abrasiveness ------------------------------------------------------------
        if a > 0.0 {
            // Crush relative to the envelope, so the tail stays as dirty as the hit.
            // Both the crush and the clipper fade in over the first quarter of the
            // knob, so leaving 0 does not jump.
            let fade = (a * CRUSH_FADE).min(1.0);
            let scale = (self.wash_env * self.grab * self.velocity * MIX_GAIN).max(1e-6);
            let crushed = (out / scale * self.crush_levels).round() / self.crush_levels * scale;
            out += (crushed - out) * fade;
            // Dividing by sqrt(gain) keeps the peaks within ~2 dB across the knob.
            let gain = 1.0 + CLIP_MAX_GAIN * a * a;
            let clipped = asym_tanh(out, gain, CLIP_MAX_BIAS * a) / gain.sqrt();
            out += (clipped - out) * fade;
            out = self.dc.process(out);
        }

        // ---- Hand damping ------------------------------------------------------------
        let out = if self.is_grabbed() {
            self.damp_lp[0] += self.damp_a * (out - self.damp_lp[0]);
            self.damp_lp[1] += self.damp_a * (self.damp_lp[0] - self.damp_lp[1]);
            self.damp_lp[1]
        } else {
            // Ready to take over without a jump.
            self.damp_lp = [out; 2];
            out
        };

        // ---- Grit-Buffer -------------------------------------------------------------
        let out = self.grit_buffer(out, grit);

        let out = out * OUTPUT_GAIN;
        self.out_level = out.abs().max(self.out_level * 0.999);
        // The longest modes outlast the wash envelope: wait for the output too.
        if self.wash_env * self.grab < SILENCE
            && self.out_level < SILENCE
            && self.contact_env < SILENCE
            && !self.stick.in_contact()
            && self.grit_passes == 0
        {
            self.active = false;
        }
        out
    }

    /// Records `input` and, at random moments, replays a frozen micro-window of
    /// it several times, its read head jumping now and then.
    fn grit_buffer(&mut self, input: f32, grit: f32) -> f32 {
        let mask = GRIT_LEN - 1;
        self.grit[self.grit_pos] = input;
        self.grit_pos = (self.grit_pos + 1) & mask;
        if grit <= 0.0 && self.grit_passes == 0 {
            return input;
        }
        let sr = self.sample_rate;
        let unit = |rng: &mut Noise| 0.5 + 0.5 * rng.next_sample();

        if self.grit_passes == 0 {
            if self.is_grabbed() {
                return input;
            }
            let rate = GRIT_RATE_HZ.0 + (GRIT_RATE_HZ.1 - GRIT_RATE_HZ.0) * grit;
            if unit(&mut self.grit_rng) >= rate / sr {
                return input;
            }
            let window =
                GRIT_WINDOW_S.0 + (GRIT_WINDOW_S.1 - GRIT_WINDOW_S.0) * unit(&mut self.grit_rng);
            self.grit_len = ((window * sr) as usize).max(4 * self.grit_fade);
            self.grit_start = (self.grit_pos + GRIT_LEN - self.grit_len) & mask;
            let repeats = GRIT_REPEATS.0 + (GRIT_REPEATS.1 - GRIT_REPEATS.0) * grit;
            self.grit_passes = (repeats * (0.5 + unit(&mut self.grit_rng))) as u32 + 1;
            self.grit_index = 0;
        }

        let i = self.grit_index;
        let edge = i.min(self.grit_len - 1 - i).min(self.grit_fade) as f32 / self.grit_fade as f32;
        let looped = self.grit[(self.grit_start + i) & mask];
        self.grit_index += 1;
        if self.grit_index >= self.grit_len {
            self.grit_index = 0;
            self.grit_passes -= 1;
            if unit(&mut self.grit_rng) < GRIT_JUMP_CHANCE {
                // Jump back by up to a third of a window, never into unrecorded future.
                let jump = (unit(&mut self.grit_rng) * self.grit_len as f32 / 3.0) as usize;
                self.grit_start = (self.grit_start + GRIT_LEN - jump) & mask;
            }
        }
        // Crossfade with the live crash at the window edges.
        input + (looped - input) * edge
    }
}

/// ERB number (Glasberg & Moore): how many critical bands lie below `hz`.
fn erb_number(hz: f32) -> f32 {
    21.4 * (4.37 * hz / 1000.0 + 1.0).log10()
}

fn erb_to_hz(erb: f32) -> f32 {
    (10f32.powf(erb / 21.4) - 1.0) * 1000.0 / 4.37
}

/// Piecewise-linear in log frequency through `(Hz, value)` points, held flat
/// outside them.
fn interp_log(points: &[(f32, f32)], hz: f32) -> f32 {
    let first = points[0];
    let last = points[points.len() - 1];
    if hz <= first.0 {
        return first.1;
    }
    if hz >= last.0 {
        return last.1;
    }
    let i = points.iter().position(|p| p.0 > hz).unwrap_or(points.len() - 1);
    let (a, b) = (points[i - 1], points[i]);
    let t = (hz / a.0).ln() / (b.0 / a.0).ln();
    a.1 + (b.1 - a.1) * t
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

    fn render(crash: &mut Crash, n: usize, decay: f32, abrasive: f32, grit: f32) -> Vec<f32> {
        (0..n)
            .map(|_| crash.next_sample(decay, abrasive, grit))
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn silent_until_triggered() {
        let mut crash = Crash::new(SR);
        assert!(render(&mut crash, 512, 0.5, 0.5, 0.5)
            .iter()
            .all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(abrasive, grit) in &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let mut crash = Crash::new(SR);
            crash.trigger(1.0);
            let out = render(&mut crash, 2 * SR as usize, 1.0, abrasive, grit);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            println!("abrasive {abrasive} grit {grit}: peak {peak:.2}");
            assert!(peak > 0.05 && peak <= 1.5);
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }

    #[test]
    fn short_decay_goes_idle() {
        let mut crash = Crash::new(SR);
        crash.trigger(1.0);
        render(&mut crash, 4 * SR as usize, 0.0, 0.2, 0.0);
        assert!(!crash.active);
    }

    #[test]
    fn longer_decay_keeps_more_tail() {
        let tail = |decay: f32| {
            let mut crash = Crash::new(SR);
            crash.trigger(1.0);
            rms(&render(&mut crash, 2 * SR as usize, decay, 0.0, 0.0)[SR as usize..])
        };
        // The modes with the longest excitation (up to 1.3x the Decay time) narrow
        // the gap a little.
        let (long, short) = (tail(1.0), tail(0.3));
        assert!(long > 5.0 * short, "{long} vs {short}");
    }

    #[test]
    fn wash_blooms_after_the_hit() {
        let wash_amp = |crash: &Crash| crash.wash_env * (1.0 - (1.0 - WASH_START) * crash.bloom);
        let mut crash = Crash::new(SR);
        crash.trigger(1.0);
        render(&mut crash, 1, 0.6, 0.0, 0.0);
        let early = wash_amp(&crash);
        render(&mut crash, 4_800, 0.6, 0.0, 0.0);
        // ~+11 dB by 100 ms (blooming from -13 dB while the decay starts).
        assert!(wash_amp(&crash) > 3.0 * early);
    }

    /// RMS frequency (the spectrum's second moment): independent of the gain.
    fn brightness(x: &[f32]) -> f32 {
        let power: f32 = x.iter().map(|s| s * s).sum();
        let diff: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        SR / std::f32::consts::TAU * (diff / power).sqrt()
    }

    fn hit(velocity: f32, abrasive: f32) -> Vec<f32> {
        let mut crash = Crash::new(SR);
        crash.trigger(velocity);
        render(&mut crash, 2 * SR as usize, 0.5, abrasive, 0.0)
    }

    #[test]
    fn full_velocity_is_the_reference_tone() {
        let mut crash = Crash::new(SR);
        crash.trigger(1.0);
        let gains = crash.hit_gain.iter().zip(&crash.mode_gain);
        assert!(gains.into_iter().all(|(h, g)| (h - g).abs() < 1e-6 * g));
        let tilts = crash.body_tilt.iter().chain(&crash.wash_tilt);
        assert!(tilts.into_iter().all(|t| (t - 1.0).abs() < 1e-6));
        assert_eq!(crash.decay_scale, 1.0);
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = Crash::new(SR);
        let mut varied = Crash::new(SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        let a = render(&mut plain, 4_800, 0.5, 0.3, 0.2);
        assert_eq!(a, render(&mut varied, 4_800, 0.5, 0.3, 0.2));
    }

    #[test]
    fn edge_hits_are_darker_than_bow_hits() {
        let tone_hit = |tone: f32| {
            let mut crash = Crash::new(SR);
            crash.trigger_with(1.0, Variation { tone, ..Variation::NONE });
            brightness(&render(&mut crash, SR as usize / 2, 0.5, 0.0, 0.0))
        };
        let (edge, bow) = (tone_hit(1.0), tone_hit(-1.0));
        println!("edge {edge:.0} Hz < bow {bow:.0} Hz");
        assert!(bow > 1.05 * edge);
    }

    #[test]
    fn variation_retunes_the_cymbal() {
        let mut crash = Crash::new(SR);
        crash.trigger_with(1.0, Variation { pitch: 1.0, decay: 1.0, tone: 0.0 });
        let cents = 1200.0 * crash.pitch_ratio.log2();
        assert!((cents - VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        assert!(crash.decay_scale > 1.0);
        // A machine hit tunes it back.
        crash.trigger(1.0);
        assert_eq!(crash.pitch_ratio, 1.0);
    }

    #[test]
    fn softer_hits_are_darker() {
        for abrasive in [0.0, 1.0] {
            let [soft, normal, hard] =
                [0.25, 0.7, 1.0].map(|v| brightness(&hit(v, abrasive)[..SR as usize / 2]));
            println!("abrasive {abrasive}: {soft:.0} < {normal:.0} < {hard:.0} Hz");
            assert!(soft < normal && normal < hard);
            assert!(hard > 1.2 * soft);
        }
    }

    #[test]
    fn softer_hits_fade_sooner() {
        // Tail against head, so the velocity gain cancels out.
        let sustain = |velocity: f32| {
            let x = hit(velocity, 0.0);
            rms(&x[SR as usize..]) / rms(&x[..SR as usize / 10])
        };
        let (soft, hard) = (sustain(0.25), sustain(1.0));
        assert!(hard > 1.5 * soft, "{hard} vs {soft}");
    }

    #[test]
    fn grit_buffer_repeats_windows() {
        // With the knob up the output holds exact repeats of earlier material.
        let mut crash = Crash::new(SR);
        crash.trigger(1.0);
        let out = render(&mut crash, SR as usize, 0.6, 0.0, 1.0);
        let mut clean = Crash::new(SR);
        clean.trigger(1.0);
        let dry = render(&mut clean, SR as usize, 0.6, 0.0, 0.0);
        let changed = out.iter().zip(&dry).filter(|(a, b)| a != b).count();
        assert!(changed > SR as usize / 20, "only {changed} samples looped");
    }

    #[test]
    fn grit_off_never_loops() {
        let mut crash = Crash::new(SR);
        crash.trigger(1.0);
        for _ in 0..SR as usize {
            crash.next_sample(0.6, 0.3, 0.0);
            assert_eq!(crash.grit_passes, 0);
        }
    }

    /// A long crash (`abrasive`, `grit`) grabbed 100 ms after the hit at Grab
    /// `grab`, and the same crash left to ring.
    fn grabbed(
        velocity: f32,
        grab: f32,
        abrasive: f32,
        grit: f32,
    ) -> (Vec<f32>, Vec<f32>, Crash) {
        let mut crash = Crash::new(SR);
        crash.trigger(1.0);
        let mut free = Crash::new(SR);
        free.trigger(1.0);
        let n = SR as usize / 10;
        let mut out = render(&mut crash, n, 0.9, abrasive, grit);
        crash.choke(velocity, grab);
        out.extend(render(&mut crash, SR as usize, 0.9, abrasive, grit));
        (
            out,
            render(&mut free, n + SR as usize, 0.9, abrasive, grit),
            crash,
        )
    }

    #[test]
    fn grab_chokes_the_crash() {
        for &(abrasive, grit) in &[(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)] {
            let (choked, free, crash) = grabbed(1.0, GRAB_DEFAULT, abrasive, grit);
            let at = |x: &[f32], ms: usize| rms(&x[ms * 48..(ms + 50) * 48]);
            println!(
                "abrasive {abrasive} grit {grit}: {:.4} vs {:.4} at 300 ms",
                at(&choked, 300),
                at(&free, 300)
            );
            // The hit itself is untouched.
            assert_eq!(choked[..4_800], free[..4_800]);
            assert!(at(&choked, 300) < 0.01 * at(&free, 300));
            assert!(choked.iter().all(|s| s.is_finite() && s.abs() <= 1.5));
            assert!(!crash.active, "still ringing a second after the grab");
        }
    }

    #[test]
    fn firmer_grabs_choke_faster() {
        let tail =
            |velocity| rms(&grabbed(velocity, GRAB_DEFAULT, 0.0, 0.0).0[7_200..9_600]);
        assert!(
            tail(1.0) < 0.5 * tail(0.3),
            "{} vs {}",
            tail(1.0),
            tail(0.3)
        );
    }

    #[test]
    fn the_grab_knob_sets_the_speed() {
        // 50-100 ms into the grab.
        let tail = |grab| rms(&grabbed(0.7, grab, 0.0, 0.0).0[7_200..9_600]);
        let (slow, default, sharp) = (tail(0.0), tail(GRAB_DEFAULT), tail(1.0));
        println!("grab 0: {slow:.5}, default: {default:.5}, 1: {sharp:.5}");
        assert!(slow > 2.0 * default);
        assert!(default > 2.0 * sharp);
    }

    #[test]
    fn highs_die_first() {
        // 20-40 ms into the grab against the same time of the free crash.
        let (choked, free, _) = grabbed(0.7, GRAB_DEFAULT, 0.0, 0.0);
        let window = 5_760..6_720;
        let (choked, free) = (&choked[window.clone()], &free[window]);
        assert!(
            brightness(choked) < 0.6 * brightness(free),
            "{} Hz vs {} Hz",
            brightness(choked),
            brightness(free)
        );
    }

    #[test]
    fn grabbing_a_still_crash_is_silent() {
        let mut crash = Crash::new(SR);
        crash.choke(1.0, GRAB_DEFAULT);
        assert!(!crash.is_grabbed());
        assert!(render(&mut crash, 512, 0.5, 0.0, 0.0)
            .iter()
            .all(|&s| s == 0.0));
    }

    #[test]
    fn next_hit_lets_go() {
        let (_, _, mut crash) = grabbed(1.0, GRAB_DEFAULT, 0.0, 0.0);
        crash.trigger(1.0);
        assert!(!crash.is_grabbed());
        let mut fresh = Crash::new(SR);
        fresh.trigger(1.0);
        let (after, fresh) = (
            render(&mut crash, 24_000, 0.9, 0.0, 0.0),
            render(&mut fresh, 24_000, 0.9, 0.0, 0.0),
        );
        let ratio = rms(&after[12_000..]) / rms(&fresh[12_000..]);
        assert!((ratio - 1.0).abs() < 0.1, "tail at {ratio} of a fresh hit");
    }
}
