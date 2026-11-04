//! Hi-Hat: a metallic cluster of six inharmonic band-limited squares, ring-modulated
//! in pairs (hundreds of dense partials, no note) plus a little air noise, shaped
//! by a band-pass and a high-pass. `Opening` glides from a bright choked tick to a
//! darker, long wash with plates rubbing against each other. `Pitch` shifts the
//! whole cluster and its filters. `Scraping` is a jittery sample-and-hold
//! downsampler with no anti-aliasing.
//!
//! A choke is the foot closing the pedal: the gap between the plates narrows,
//! faster and faster, and the air squeezed out through it hisses up into a
//! whistle; when they meet, whatever rang is clamped dead and the plates "chick".
//! The foot needs no stick hit: a silent hat chicks too.

use std::f32::consts::TAU;

use super::{blep_square, grab_time_scale, BandPass, HighPass, Noise, Variation};

// ---- Metallic cluster --------------------------------------------------------

/// Mutually inharmonic oscillator frequencies (Hz at Pitch 0). Only their upper
/// harmonics and intermodulation products survive the filters.
const CLUSTER_HZ: [f32; 6] = [317.0, 421.0, 529.0, 613.0, 787.0, 1_031.0];
/// Plain sum of the squares vs ring products of the pairs (0x1, 2x3, 4x5).
const SQUARE_MIX: f32 = 0.15;
const RING_MIX: f32 = 1.0;
/// Open hats are a metallic wash, not a chord: the cluster fades out by this much
/// as Opening goes across `CLUSTER_FADE_RANGE` (its low square partials ring like
/// a bell once the filters open). Closed and half-open hats keep it.
const CLUSTER_FADE: f32 = 0.85;
const CLUSTER_FADE_RANGE: (f32, f32) = (0.4, 0.8);
/// Metallic formants on the open wash: broad resonances (Hz at Pitch 0, Q, gain)
/// on the bumps of the open reference (peak at 4 kHz). Wide enough to stay noise
/// ("tsss" vowels), not notes. They fade in as the cluster fades out.
const FORMANTS: [(f32, f32, f32); 6] = [
    (2_050.0, 6.0, 1.0),
    (2_900.0, 6.0, 0.8),
    (3_700.0, 5.0, 0.8),
    (4_200.0, 4.0, 1.0),
    (5_600.0, 4.0, 0.7),
    (8_000.0, 3.0, 0.5),
];
/// Share of the open wash that goes through the formants; the rest stays plain
/// noise for the top end.
const FORMANT_SHARE: f32 = 0.75;
/// Makes up for the power the narrow formants take out of the noise.
const FORMANT_GAIN: f32 = 1.5;
/// Plates rattling against each other when open: random micro-contacts (Poisson,
/// this many per second, random strength) each start a tiny decay, and that
/// crackle modulates the wash (normalized to its mean, so only the texture
/// changes): grainy sizzle instead of smooth noise.
const GRAIN_RATE_HZ: f32 = 2_000.0;
const GRAIN_TAU_S: f32 = 0.0004;
const GRAIN_DEPTH: f32 = 0.6;
const GRAIN_CEILING: f32 = 2.5;
/// White noise for air between the partials, at closed and fully open.
const AIR_MIX: (f32, f32) = (0.8, 1.6);
/// Open plates shimmer: each oscillator's frequency wobbles randomly (noise
/// low-passed at this rate, up to this relative depth when fully open), which
/// smears every partial into a band instead of a chiming line.
const WOBBLE_HZ: f32 = 300.0;
const WOBBLE_DEPTH: f32 = 0.07;

// ---- Opening ---------------------------------------------------------------------

/// Amplitude decay time constant: choked tick (707 closed reference: -20 dB in
/// ~50 ms) to long open wash (RATM open reference: tau ~0.35 s at ~70%).
const DECAY_S: (f32, f32) = (0.018, 1.2);
/// Band-pass centre and Q: closed is bright and narrow (centroid ~11.5 kHz in the
/// reference), open darker and wider (centroid ~6 kHz, energy down to 2 kHz).
const BAND_HZ: (f32, f32) = (10_500.0, 5_000.0);
const BAND_Q: (f32, f32) = (0.9, 0.7);
/// Two one-pole high-passes in series.
const HIGH_PASS_HZ: (f32, f32) = (9_500.0, 800.0);
/// Plates rubbing when open: irregular amplitude modulation.
/// Bloom: the filters start at the closed setting on each hit and relax to the
/// Opening setting with this time constant, so the hit starts bright and the wash
/// widens down into the mids afterwards (reference: mids arrive after ~30 ms).
const BLOOM_TAU_S: f32 = 0.012;
const RUB_DEPTH: f32 = 0.35;
const RUB_PERIOD_S: f32 = 0.07;
const RUB_TAU_S: f32 = 0.025;
/// A full-velocity hit is the reference hat. Softer hits are darker: the whole
/// filter chain (band-pass and high-passes) is scaled by
/// `1 - VELOCITY_DARKEN * (1 - velocity)`, and a high shelf
/// `y = x - d * (x - lowpass(x))` cuts the top by `d = VEL_SHELF_DEPTH * (1 - v)`
/// (the air noise runs up to Nyquist: moving the filters alone leaves it bright).
/// They also ring shorter (decay time `v^VEL_DECAY_EXP`) and, open, swell slower
/// (attack time `v^-VEL_ATTACK_EXP`).
const VELOCITY_DARKEN: f32 = 0.35;
const VEL_SHELF_HZ: f32 = 7_000.0;
const VEL_SHELF_DEPTH: f32 = 0.8;
const VEL_DECAY_EXP: f32 = 0.3;
const VEL_ATTACK_EXP: f32 = 0.5;
/// Keeps the attack finite on a near-silent hit.
const MIN_VELOCITY: f32 = 0.05;
/// Humanized hits (`Variation`, unit deviation at full Randomness): the cluster
/// and its filters shift by a few cents, the ring time by a few percent (the
/// foot never holds the pedal quite the same), and `tone` is the part of the
/// stick that lands: the tip on the top ticks bright, the shoulder on the edge
/// is fuller and darker, so the whole filter chain glides by up to this much.
const VAR_PITCH_CENTS: f32 = 10.0;
const VAR_DECAY: f32 = 0.08;
const VAR_TONE_OCTAVES: f32 = 0.15;
/// Attack, linear in Opening squared: a choked hat ticks at once, open plates
/// bloom (reference at ~70%: -10 dB at 10 ms, peak at 20-40 ms). An instant open
/// attack sounds like a snare.
const ATTACK_S: (f32, f32) = (0.0001, 0.040);

// ---- Scraping ----------------------------------------------------------------------

/// Sample-and-hold period range in samples at 48 kHz (scaled with the sample rate):
/// full resolution to a ~3 kHz rate.
const HOLD_SAMPLES_48K: (f32, f32) = (1.0, 16.0);
/// Random change of each hold period, and slow drift of the rate ("scraped").
const HOLD_JITTER: f32 = 0.3;
const HOLD_DRIFT_DEPTH: f32 = 0.4;
const HOLD_DRIFT_PERIOD_S: f32 = 0.09;
const HOLD_DRIFT_TAU_S: f32 = 0.04;

// ---- Pedal closing (choke) ---------------------------------------------------------

/// Time the foot takes to bring the plates together, slow to fast foot, at the
/// default Grab (`grab_time_scale` scales it). The gap closes as `1 - (t / T)^2`:
/// the foot speeds up.
const CLOSE_S: (f32, f32) = (0.030, 0.018);
/// Air squeezed out through the narrowing gap: noise through a band-pass rising
/// in log frequency with the closure and narrowing into a whistle, louder as the
/// air speeds up (closure^1.5), cut when the plates meet.
const WHOOSH_HZ: (f32, f32) = (2_500.0, 10_000.0);
const WHOOSH_Q: (f32, f32) = (1.0, 6.0);
const WHOOSH_LEVEL: f32 = 0.25;
const WHOOSH_FADE_S: f32 = 0.002;
/// Plates clamped together: whatever rang dies this fast.
const CLAMP_TAU_S: f32 = 0.006;
/// The plates meeting: the metal through a band-pass, gone in a few ms.
const CHICK_HZ: f32 = 4_500.0;
const CHICK_Q: f32 = 0.9;
const CHICK_TAU_S: f32 = 0.007;
const CHICK_LEVEL: f32 = 0.25;

/// The open filters pass more of the cluster: trimmed by this glide over Opening
/// so a wide-open hat does not peak far above a closed one.
const OPENING_TRIM: (f32, f32) = (1.0, 0.38);
/// Output trim so peaks sit near the other voices.
const OUTPUT_GAIN: f32 = 1.8;
/// Oscillator and filter coefficients are refreshed at this control rate (in samples).
const CONTROL_PERIOD: u32 = 16;
/// Below this the envelope is inaudible (-80 dB) and the voice goes idle.
const SILENCE: f32 = 1e-4;
/// Keeps every filter well below Nyquist when Pitch pushes them up.
const MAX_FILTER_RATIO: f32 = 0.45;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pedal {
    Up,
    Closing,
    /// Plates clamped together, until the next stick hit.
    Shut,
}

pub struct HiHat {
    sample_rate: f32,
    attack_step: f32,
    wobble_coef: f32,
    /// Per control period, not per sample.
    bloom_coef: f32,
    bloom: f32,
    grain_chance: f32,
    grain_coef: f32,
    grain: f32,
    wobble_norm: f32,
    /// Opening squared: open-only behaviours stay out of closed and half-open hats.
    openness: f32,
    rub_coef: f32,
    rub_period: u32,
    drift_coef: f32,
    drift_period: u32,

    active: bool,
    velocity: f32,
    /// Decay and attack time scales and high-shelf cut of the current hit.
    decay_scale: f32,
    /// Humanized deviations of the current hit: cluster pitch ratio and filter
    /// shift (`tone`).
    pitch_ratio: f32,
    tone_shift: f32,
    attack_scale: f32,
    shelf_depth: f32,
    shelf_a: f32,
    shelf_lp: f32,
    ramp: f32,
    env: f32,
    env_coef: f32,
    trim: f32,
    cluster_gain: f32,
    /// 0 for closed and half-open, 1 for open: cluster out, formants in.
    wash: f32,
    control_counter: u32,

    phases: [f32; CLUSTER_HZ.len()],
    wobbles: [f32; CLUSTER_HZ.len()],
    incs: [f32; CLUSTER_HZ.len()],

    rub: f32,
    rub_target: f32,
    rub_counter: u32,

    hold_phase: f32,
    hold_step: f32,
    held: f32,
    drift: f32,
    drift_target: f32,
    drift_counter: u32,

    noise: Noise,
    rng: Noise,
    wobble_noise: Noise,
    grain_noise: Noise,
    band: BandPass,
    formants: [BandPass; FORMANTS.len()],
    hp1: HighPass,
    hp2: HighPass,

    pedal: Pedal,
    /// Time through the closing, 0..1.
    close_pos: f32,
    close_step: f32,
    pedal_velocity: f32,
    whoosh: BandPass,
    whoosh_noise: Noise,
    /// Makes up for the power the narrowing band takes out of the noise.
    whoosh_gain: f32,
    whoosh_amp: f32,
    whoosh_fade_coef: f32,
    /// Extra decay of the envelope: 1 unless the plates are clamped.
    clamp_coef: f32,
    chick: BandPass,
    chick_env: f32,
    chick_coef: f32,
}

impl HiHat {
    pub fn new(sample_rate: f32) -> Self {
        let mut hat = Self {
            sample_rate,
            attack_step: 0.0,
            wobble_coef: 0.0,
            bloom_coef: 0.0,
            bloom: 0.0,
            grain_chance: 0.0,
            grain_coef: 0.0,
            grain: 0.0,
            wobble_norm: 0.0,
            openness: 0.0,
            rub_coef: 0.0,
            rub_period: 1,
            drift_coef: 0.0,
            drift_period: 1,
            active: false,
            velocity: 0.0,
            decay_scale: 1.0,
            pitch_ratio: 1.0,
            tone_shift: 1.0,
            attack_scale: 1.0,
            shelf_depth: 0.0,
            shelf_a: 0.0,
            shelf_lp: 0.0,
            ramp: 0.0,
            env: 0.0,
            env_coef: 0.0,
            trim: 0.0,
            cluster_gain: 1.0,
            wash: 0.0,
            control_counter: 0,
            // Spread start phases so the squares never all switch together.
            phases: [0.0, 0.17, 0.41, 0.63, 0.29, 0.83],
            incs: [0.0; CLUSTER_HZ.len()],
            wobbles: [0.0; CLUSTER_HZ.len()],
            rub: 0.0,
            rub_target: 0.0,
            rub_counter: 0,
            hold_phase: 0.0,
            hold_step: 1.0,
            held: 0.0,
            drift: 0.0,
            drift_target: 0.0,
            drift_counter: 0,
            noise: Noise::new(0x6869_6861),
            rng: Noise::new(0x7363_7270),
            wobble_noise: Noise::new(0x776f_6262),
            grain_noise: Noise::new(0x6772_6e73),
            band: BandPass::default(),
            formants: Default::default(),
            hp1: HighPass::default(),
            hp2: HighPass::default(),
            pedal: Pedal::Up,
            close_pos: 0.0,
            close_step: 0.0,
            pedal_velocity: 0.0,
            whoosh: BandPass::default(),
            whoosh_noise: Noise::new(0x7768_6f6f),
            whoosh_gain: 1.0,
            whoosh_amp: 0.0,
            whoosh_fade_coef: 0.0,
            clamp_coef: 1.0,
            chick: BandPass::default(),
            chick_env: 0.0,
            chick_coef: 0.0,
        };
        hat.set_sample_rate(sample_rate);
        hat
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.wobble_coef = 1.0 - (-TAU * WOBBLE_HZ / sample_rate).exp();
        self.bloom_coef = decay_coef(BLOOM_TAU_S, sample_rate / CONTROL_PERIOD as f32);
        self.grain_chance = GRAIN_RATE_HZ / sample_rate;
        self.grain_coef = decay_coef(GRAIN_TAU_S, sample_rate);
        // One-pole low-passed uniform noise has a variance of (1/3) * c / (2 - c):
        // normalize it to a unit standard deviation.
        let c = self.wobble_coef;
        self.wobble_norm = 1.0 / (c / (3.0 * (2.0 - c))).sqrt();
        self.rub_coef = 1.0 - decay_coef(RUB_TAU_S, sample_rate);
        self.rub_period = ((RUB_PERIOD_S * sample_rate) as u32).max(1);
        self.drift_coef = 1.0 - decay_coef(HOLD_DRIFT_TAU_S, sample_rate);
        self.drift_period = ((HOLD_DRIFT_PERIOD_S * sample_rate) as u32).max(1);
        self.shelf_a = 1.0 - (-TAU * VEL_SHELF_HZ / sample_rate).exp();
        self.whoosh_fade_coef = decay_coef(WHOOSH_FADE_S, sample_rate);
        self.chick.set(CHICK_HZ, CHICK_Q, sample_rate);
        self.chick_coef = decay_coef(CHICK_TAU_S, sample_rate);
        // Force a coefficient refresh on the next sample.
        self.control_counter = 0;
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.env = 0.0;
        self.held = 0.0;
        self.shelf_lp = 0.0;
        self.band.reset();
        self.formants.iter_mut().for_each(BandPass::reset);
        self.hp1.reset();
        self.hp2.reset();
        self.pedal = Pedal::Up;
        self.clamp_coef = 1.0;
        self.whoosh.reset();
        self.whoosh_amp = 0.0;
        self.chick.reset();
        self.chick_env = 0.0;
    }

    /// How long the foot takes to close the pedal at `velocity` and Grab `grab`:
    /// the engine starts a choke this early so the chick lands on the step.
    pub fn closing_samples(&self, velocity: f32, grab: f32) -> u32 {
        (closing_s(velocity, grab) * self.sample_rate).round() as u32
    }

    /// The foot closes the pedal, faster at higher `velocity` and `grab` (the
    /// Grab knob).
    pub fn choke(&mut self, velocity: f32, grab: f32) {
        if self.pedal == Pedal::Closing {
            return;
        }
        if !self.active {
            self.active = true;
            self.env = 0.0;
        }
        self.pedal = Pedal::Closing;
        self.close_pos = 0.0;
        self.close_step = 1.0 / (closing_s(velocity, grab) * self.sample_rate);
        self.pedal_velocity = velocity.clamp(MIN_VELOCITY, 1.0);
        self.control_counter = 0;
    }

    pub fn is_closing(&self) -> bool {
        self.pedal == Pedal::Closing
    }

    /// Restarts the envelope: a machine hit. The oscillators keep running, so a
    /// new hit chokes the previous one without a click, like a real hi-hat.
    pub fn trigger(&mut self, velocity: f32) {
        self.trigger_with(velocity, Variation::NONE);
    }

    /// Restarts the envelope with a humanized hit's deviations.
    pub fn trigger_with(&mut self, velocity: f32, variation: Variation) {
        self.active = true;
        self.velocity = velocity;
        let v = velocity.max(MIN_VELOCITY);
        self.decay_scale = v.powf(VEL_DECAY_EXP) * (1.0 + VAR_DECAY * variation.decay).max(0.5);
        self.pitch_ratio = (VAR_PITCH_CENTS * variation.pitch / 1200.0).exp2();
        self.tone_shift = (-VAR_TONE_OCTAVES * variation.tone).exp2();
        self.attack_scale = v.powf(-VEL_ATTACK_EXP);
        self.shelf_depth = VEL_SHELF_DEPTH * (1.0 - velocity.clamp(0.0, 1.0));
        // The stick lifts the plates off each other.
        self.pedal = Pedal::Up;
        self.clamp_coef = 1.0;
        self.ramp = 0.0;
        self.env = 1.0;
        self.bloom = 1.0;
        self.control_counter = 0;
    }

    /// Renders one sample. `opening` and `scraping` are normalized 0..1, `pitch`
    /// is in semitones.
    pub fn next_sample(&mut self, opening: f32, pitch: f32, scraping: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        if self.control_counter == 0 {
            self.update_coefficients(opening, pitch);
        }
        self.control_counter = (self.control_counter + 1) % CONTROL_PERIOD;

        // ---- Metallic cluster ------------------------------------------------
        let mut squares = [0.0; CLUSTER_HZ.len()];
        let depth = WOBBLE_DEPTH * self.openness * self.wobble_norm;
        for (((sq, phase), wobble), &inc) in
            squares.iter_mut().zip(&mut self.phases).zip(&mut self.wobbles).zip(&self.incs)
        {
            let inc = if depth > 0.0 {
                *wobble += self.wobble_coef * (self.wobble_noise.next_sample() - *wobble);
                inc * (1.0 + depth * *wobble)
            } else {
                inc
            };
            *sq = blep_square(*phase, inc);
            *phase += inc;
            if *phase >= 1.0 {
                *phase -= 1.0;
            }
        }
        let sum: f32 = squares.iter().sum::<f32>() / CLUSTER_HZ.len() as f32;
        let ring = (squares[0] * squares[1] + squares[2] * squares[3] + squares[4] * squares[5]) / 3.0;
        let air = AIR_MIX.0 + (AIR_MIX.1 - AIR_MIX.0) * self.openness;
        let cluster = (sum * SQUARE_MIX + ring * RING_MIX) * self.cluster_gain;
        let air = self.noise.next_sample() * air;
        let air = if self.wash > 0.0 {
            let mut voiced = 0.0;
            for (f, &(_, _, gain)) in self.formants.iter_mut().zip(&FORMANTS) {
                voiced += f.process(air) * gain;
            }
            air + (voiced * FORMANT_GAIN - air) * self.wash * FORMANT_SHARE
        } else {
            air
        };
        let air = if self.wash > 0.0 {
            // Mean of the crackle: rate * tau * mean strength (1/2).
            let mean = GRAIN_RATE_HZ * GRAIN_TAU_S * 0.5;
            if 0.5 + 0.5 * self.grain_noise.next_sample() < self.grain_chance {
                self.grain += 0.5 + 0.5 * self.grain_noise.next_sample();
            }
            self.grain *= self.grain_coef;
            let depth = GRAIN_DEPTH * self.wash;
            // Soft ceiling: pile-ups of contacts would otherwise spike the peak.
            let crackle = GRAIN_CEILING * (self.grain / mean / GRAIN_CEILING).tanh();
            air * (1.0 - depth + depth * crackle)
        } else {
            air
        };
        let metal = cluster + air;

        let shaped = self.hp2.process(self.hp1.process(self.band.process(metal)));
        // The low-pass keeps running so a re-hit at another velocity does not click.
        self.shelf_lp += self.shelf_a * (shaped - self.shelf_lp);
        let shaped = shaped - self.shelf_depth * (shaped - self.shelf_lp);

        // ---- Envelope, with the plates rubbing when open ----------------------
        self.ramp = (self.ramp + self.attack_step).min(1.0);
        self.rub_counter += 1;
        if self.rub_counter >= self.rub_period {
            self.rub_counter = 0;
            self.rub_target = 0.5 + 0.5 * self.rng.next_sample();
        }
        self.rub += self.rub_coef * (self.rub_target - self.rub);
        let rub = 1.0 - RUB_DEPTH * opening * self.rub;
        let out = shaped * self.ramp * self.env * rub * self.velocity * self.trim;
        self.env *= self.env_coef * self.clamp_coef;
        let out = out + self.pedal_sample(metal);

        // ---- Scraping: jittery sample-and-hold ----------------------------------
        let out = if scraping > 0.0 { self.scrape(out, scraping) } else { out };

        if self.env < SILENCE
            && self.pedal != Pedal::Closing
            && self.whoosh_amp < SILENCE
            && self.chick_env < SILENCE
        {
            self.active = false;
        }
        out
    }

    /// The air hissing out of the closing gap, then the chick of the plates
    /// meeting (`metal` is the hat's own source).
    fn pedal_sample(&mut self, metal: f32) -> f32 {
        if self.pedal == Pedal::Closing {
            self.close_pos += self.close_step;
            if self.close_pos >= 1.0 {
                self.pedal = Pedal::Shut;
                self.clamp_coef = decay_coef(CLAMP_TAU_S, self.sample_rate);
                self.chick_env = CHICK_LEVEL * self.pedal_velocity;
            }
        }
        let mut out = 0.0;
        if self.pedal == Pedal::Closing {
            let closure = self.close_pos * self.close_pos;
            self.whoosh_amp = WHOOSH_LEVEL * self.pedal_velocity * closure * closure.sqrt();
        } else {
            self.whoosh_amp *= self.whoosh_fade_coef;
        }
        if self.whoosh_amp > SILENCE * SILENCE {
            let hiss = self.whoosh.process(self.whoosh_noise.next_sample());
            out += hiss * self.whoosh_gain * self.whoosh_amp;
        }
        if self.chick_env > SILENCE * SILENCE {
            out += self.chick.process(metal) * self.chick_env;
            self.chick_env *= self.chick_coef;
        }
        out * OUTPUT_GAIN
    }

    /// Recomputes oscillator increments, filters and decay from the knobs.
    fn update_coefficients(&mut self, opening: f32, pitch: f32) {
        let sr = self.sample_rate;
        let ratio = (pitch / 12.0).exp2() * self.pitch_ratio;
        for (inc, &hz) in self.incs.iter_mut().zip(&CLUSTER_HZ) {
            *inc = hz * ratio / sr;
        }
        let max_hz = MAX_FILTER_RATIO * sr;
        let brightness = (1.0 - VELOCITY_DARKEN * (1.0 - self.velocity)) * self.tone_shift;
        // Filter setting, blooming from closed towards `opening` after each hit.
        let tone = opening * (1.0 - self.bloom * opening * opening);
        self.bloom *= self.bloom_coef;
        let band_hz = (glide(BAND_HZ, tone) * ratio * brightness).min(max_hz);
        let q = BAND_Q.0 + (BAND_Q.1 - BAND_Q.0) * tone;
        self.band.set(band_hz, q, sr);
        let hp_hz = (glide(HIGH_PASS_HZ, tone) * ratio * brightness).min(max_hz);
        self.hp1.set(hp_hz, sr);
        self.hp2.set(hp_hz, sr);
        self.env_coef = decay_coef(glide(DECAY_S, opening) * self.decay_scale, sr);
        self.openness = opening * opening;
        let attack_s = (ATTACK_S.0 + (ATTACK_S.1 - ATTACK_S.0) * self.openness) * self.attack_scale;
        self.attack_step = 1.0 / (attack_s * sr);
        self.trim = glide(OPENING_TRIM, opening) * OUTPUT_GAIN;
        let (lo, hi) = CLUSTER_FADE_RANGE;
        let t = ((opening - lo) / (hi - lo)).clamp(0.0, 1.0);
        self.wash = t * t * (3.0 - 2.0 * t);
        self.cluster_gain = 1.0 - CLUSTER_FADE * self.wash;
        for (f, &(hz, q, _)) in self.formants.iter_mut().zip(&FORMANTS) {
            f.set((hz * ratio).min(max_hz), q, sr);
        }
        if self.pedal == Pedal::Closing {
            let closure = self.close_pos * self.close_pos;
            let q = WHOOSH_Q.0 + (WHOOSH_Q.1 - WHOOSH_Q.0) * closure;
            self.whoosh.set(glide(WHOOSH_HZ, closure).min(max_hz), q, sr);
            self.whoosh_gain = (q / WHOOSH_Q.0).sqrt();
        }
    }

    /// Holds the input for a jittered, drifting number of samples.
    fn scrape(&mut self, input: f32, scraping: f32) -> f32 {
        self.drift_counter += 1;
        if self.drift_counter >= self.drift_period {
            self.drift_counter = 0;
            self.drift_target = self.rng.next_sample();
        }
        self.drift += self.drift_coef * (self.drift_target - self.drift);

        self.hold_phase += self.hold_step;
        if self.hold_phase >= 1.0 {
            self.hold_phase -= 1.0;
            self.held = input;
            let scale = self.sample_rate / 48_000.0;
            let period = glide(HOLD_SAMPLES_48K, scraping)
                * scale
                * (1.0 + HOLD_JITTER * self.rng.next_sample())
                * (1.0 + HOLD_DRIFT_DEPTH * scraping * self.drift);
            self.hold_step = 1.0 / period.max(1.0);
        }
        self.held
    }
}

fn closing_s(velocity: f32, grab: f32) -> f32 {
    (CLOSE_S.0 + (CLOSE_S.1 - CLOSE_S.0) * velocity.clamp(0.0, 1.0)) * grab_time_scale(grab)
}

/// Exponential knob mapping between `range.0` and `range.1`.
fn glide(range: (f32, f32), x: f32) -> f32 {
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

    fn render(hat: &mut HiHat, n: usize, opening: f32, pitch: f32, scraping: f32) -> Vec<f32> {
        (0..n).map(|_| hat.next_sample(opening, pitch, scraping)).collect()
    }

    fn hit(n: usize, opening: f32, pitch: f32, scraping: f32) -> Vec<f32> {
        let mut hat = HiHat::new(SR);
        hat.trigger(1.0);
        render(&mut hat, n, opening, pitch, scraping)
    }

    #[test]
    fn silent_until_triggered() {
        let mut hat = HiHat::new(SR);
        assert!(render(&mut hat, 512, 0.5, 0.0, 0.5).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn output_is_bounded_and_finite() {
        for &(opening, pitch, scraping) in
            &[(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 12.0, 1.0), (1.0, -12.0, 1.0)]
        {
            let out = hit(SR as usize, opening, pitch, scraping);
            let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.05, "no signal at {opening}/{pitch}/{scraping}");
            assert!(out.iter().all(|x| x.is_finite()) && peak <= 1.5, "{peak} at {opening}/{pitch}/{scraping}");
        }
    }

    #[test]
    fn closed_goes_idle_quickly() {
        let mut hat = HiHat::new(SR);
        hat.trigger(1.0);
        render(&mut hat, SR as usize / 4, 0.0, 0.0, 0.0);
        assert!(!hat.active);
    }

    #[test]
    fn opening_lengthens_the_tail() {
        let tail = |opening: f32| {
            let out = hit(SR as usize / 2, opening, 0.0, 0.0);
            out[SR as usize / 10..].iter().map(|s| s * s).sum::<f32>()
        };
        assert!(tail(1.0) > 100.0 * tail(0.1));
    }

    #[test]
    fn open_plates_bloom_while_closed_ticks_at_once() {
        // Peak over the first 2 ms relative to the whole hit's peak.
        let early = |opening: f32| {
            let out = hit(SR as usize / 10, opening, 0.0, 0.0);
            let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            peak(&out[..(SR * 0.002) as usize]) / peak(&out)
        };
        assert!(early(0.0) > 0.5);
        assert!(early(1.0) < 0.2);
    }

    #[test]
    fn open_wash_is_grainy() {
        // Kurtosis of the differentiated signal: 3 for smooth Gaussian noise,
        // higher when the plates crackle (measured ~5, open reference ~4.7).
        let out = hit(SR as usize / 3, 0.8, 0.0, 0.0);
        let d: Vec<f32> = out[SR as usize / 30..].windows(2).map(|p| p[1] - p[0]).collect();
        let m2 = d.iter().map(|v| v * v).sum::<f32>() / d.len() as f32;
        let m4 = d.iter().map(|v| v.powi(4)).sum::<f32>() / d.len() as f32;
        assert!(m4 / (m2 * m2) > 4.0, "kurtosis {}", m4 / (m2 * m2));
    }

    /// RMS frequency (the spectrum's second moment): independent of the gain.
    fn brightness(x: &[f32]) -> f32 {
        let power: f32 = x.iter().map(|s| s * s).sum();
        let diff: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        SR / TAU * (diff / power).sqrt()
    }

    fn hit_at(velocity: f32, opening: f32) -> Vec<f32> {
        let mut hat = HiHat::new(SR);
        hat.trigger(velocity);
        render(&mut hat, SR as usize / 2, opening, 0.0, 0.0)
    }

    #[test]
    fn full_velocity_is_the_reference_tone() {
        let mut hat = HiHat::new(SR);
        hat.trigger(1.0);
        assert_eq!([hat.decay_scale, hat.attack_scale], [1.0; 2]);
        assert_eq!(hat.shelf_depth, 0.0);
        assert_eq!(1.0 - VELOCITY_DARKEN * (1.0 - hat.velocity), 1.0);
    }

    #[test]
    fn softer_hits_are_darker() {
        for opening in [0.2, 0.8] {
            let [soft, normal, hard] =
                [0.25, 0.7, 1.0].map(|v| brightness(&hit_at(v, opening)[..SR as usize / 10]));
            println!("opening {opening}: {soft:.0} < {normal:.0} < {hard:.0} Hz");
            assert!(soft < normal && normal < hard);
            assert!(hard > 1.2 * soft);
        }
    }

    #[test]
    fn softer_hits_ring_shorter() {
        // Tail against head, so the velocity gain cancels out.
        let rms = |x: &[f32]| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
        let sustain = |velocity: f32| {
            let x = hit_at(velocity, 0.8);
            // The head starts after a soft hit's slower swell.
            rms(&x[SR as usize / 4..]) / rms(&x[SR as usize / 20..SR as usize / 10])
        };
        let (soft, hard) = (sustain(0.25), sustain(1.0));
        assert!(hard > 1.2 * soft, "{hard} vs {soft}");
    }

    #[test]
    fn soft_open_hats_swell_slower() {
        // Time to reach half the hit's peak.
        let rise = |velocity: f32| {
            let x = hit_at(velocity, 1.0);
            let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            x.iter().position(|s| s.abs() > 0.5 * peak).unwrap()
        };
        let (soft, hard) = (rise(0.25), rise(1.0));
        assert!(soft as f32 > 1.3 * hard as f32, "{soft} vs {hard}");
    }

    #[test]
    fn machine_hits_ignore_variation() {
        let mut plain = HiHat::new(SR);
        let mut varied = HiHat::new(SR);
        plain.trigger(0.7);
        varied.trigger_with(0.7, Variation::NONE);
        let a = render(&mut plain, 4_800, 0.4, 2.0, 0.2);
        assert_eq!(a, render(&mut varied, 4_800, 0.4, 2.0, 0.2));
    }

    #[test]
    fn shoulder_hits_are_darker_than_tip_hits() {
        let hit = |tone: f32| {
            let mut hat = HiHat::new(SR);
            hat.trigger_with(1.0, Variation { tone, ..Variation::NONE });
            brightness(&render(&mut hat, SR as usize / 10, 0.2, 0.0, 0.0))
        };
        let (shoulder, tip) = (hit(1.0), hit(-1.0));
        println!("shoulder {shoulder:.0} Hz < tip {tip:.0} Hz");
        assert!(tip > 1.05 * shoulder);
    }

    #[test]
    fn variation_shifts_pitch_and_ring_time() {
        let hit = |pitch: f32, decay: f32| {
            let mut hat = HiHat::new(SR);
            hat.trigger_with(1.0, Variation { pitch, decay, tone: 0.0 });
            hat
        };
        let (up, down) = (hit(1.0, 1.0), hit(-1.0, -1.0));
        let cents = 1200.0 * (up.pitch_ratio / down.pitch_ratio).log2();
        assert!((cents - 2.0 * VAR_PITCH_CENTS).abs() < 0.01, "{cents} cents");
        assert!(up.decay_scale > 1.0 && down.decay_scale < 1.0);
    }

    #[test]
    fn pitch_raises_the_spectrum() {
        // More zero crossings when the cluster and its filters move up.
        let crossings = |pitch: f32| {
            let out = hit(SR as usize / 10, 0.8, pitch, 0.0);
            out.windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count()
        };
        assert!(crossings(12.0) > crossings(-12.0));
    }

    #[test]
    fn scraping_holds_samples() {
        let repeats = |scraping: f32| {
            let out = hit(SR as usize / 10, 0.8, 0.0, scraping);
            out.windows(2).filter(|p| p[0] == p[1]).count()
        };
        assert_eq!(repeats(0.0), 0);
        assert!(repeats(1.0) > SR as usize / 20);
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn the_foot_chicks_a_silent_hat() {
        let mut hat = HiHat::new(SR);
        hat.choke(1.0, GRAB_DEFAULT);
        let t = hat.closing_samples(1.0, GRAB_DEFAULT) as usize;
        let out = render(&mut hat, SR as usize / 4, 0.2, 0.0, 0.0);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.5));
        // The chick is the loudest moment, right as the plates meet.
        let peak = (0..out.len()).max_by(|&a, &b| out[a].abs().total_cmp(&out[b].abs())).unwrap();
        assert!((t..t + 480).contains(&peak), "peak at {peak}, contact at {t}");
        let (hiss, chick) = (rms(&out[2 * t / 3..t]), rms(&out[t..t + 240]));
        assert!(hiss > 0.01, "no hiss before the chick");
        assert!(chick > 1.3 * hiss, "chick {chick} over hiss {hiss}");
        assert!(!hat.active, "still sounding 250 ms on");
    }

    #[test]
    fn the_hiss_rises_into_a_whistle() {
        let mut hat = HiHat::new(SR);
        hat.choke(0.0, GRAB_DEFAULT);
        let t = hat.closing_samples(0.0, GRAB_DEFAULT) as usize;
        let out = render(&mut hat, t, 0.2, 0.0, 0.0);
        let (early, late) = (&out[t / 3..t / 2], &out[5 * t / 6..]);
        assert!(rms(late) > 3.0 * rms(early), "{} vs {}", rms(late), rms(early));
        assert!(brightness(late) > 1.5 * brightness(early),
            "{} Hz vs {} Hz", brightness(late), brightness(early));
    }

    #[test]
    fn a_faster_foot_closes_sooner() {
        let hat = HiHat::new(SR);
        assert!(hat.closing_samples(1.0, GRAB_DEFAULT) < hat.closing_samples(0.3, GRAB_DEFAULT));
    }

    #[test]
    fn the_grab_knob_sets_the_foot_speed() {
        let hat = HiHat::new(SR);
        let t = |grab| hat.closing_samples(0.5, grab) as f32;
        assert!((t(0.0) / t(GRAB_DEFAULT) - 4.0).abs() < 0.01);
        assert!((t(GRAB_DEFAULT) / t(1.0) - 4.0).abs() < 0.01);
    }

    #[test]
    fn closing_clamps_an_open_hat() {
        let ring = |choke: bool| {
            let mut hat = HiHat::new(SR);
            hat.trigger(1.0);
            let mut out = render(&mut hat, 9_600, 0.9, 0.0, 0.0);
            if choke {
                hat.choke(1.0, GRAB_DEFAULT);
            }
            out.extend(render(&mut hat, 9_600, 0.9, 0.0, 0.0));
            (out, hat)
        };
        let ((choked, hat), (free, _)) = (ring(true), ring(false));
        // 50-100 ms after the plates meet.
        let tail = 9_600 + hat.closing_samples(1.0, GRAB_DEFAULT) as usize + 2_400..19_200;
        assert!(rms(&choked[tail.clone()]) < 0.01 * rms(&free[tail]));
        assert!(!hat.active);
    }

    #[test]
    fn a_stick_hit_lifts_the_plates() {
        let mut hat = HiHat::new(SR);
        hat.choke(1.0, GRAB_DEFAULT);
        render(&mut hat, 2_400, 0.9, 0.0, 0.0);
        hat.trigger(1.0);
        let after = render(&mut hat, 9_600, 0.9, 0.0, 0.0);
        let fresh = hit(9_600, 0.9, 0.0, 0.0);
        // Phases and random sources differ from a fresh hat: only the clamp
        // (tens of dB) would show.
        let ratio = rms(&after[4_800..]) / rms(&fresh[4_800..]);
        assert!((ratio - 1.0).abs() < 0.25, "tail at {ratio} of a fresh hit");
    }
}
