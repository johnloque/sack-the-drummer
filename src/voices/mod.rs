//! The 8 synthesized drum voices and the DSP building blocks they share.
//!
//! Every voice is preallocated in `Plugin::initialize()`; rendering never allocates.

use std::f32::consts::{PI, TAU};

use crate::params::SackParams;
use crate::NUM_VOICES;

pub mod crash;
pub mod cymbal;
pub mod high_tom;
pub mod hihat;
pub mod kick;
pub mod low_tom;
pub mod ride;
pub mod snare;
pub mod tambourine;
pub mod tom;

use crash::Crash;
use high_tom::HighTom;
use hihat::HiHat;
use kick::Kick;
use low_tom::LowTom;
use ride::Ride;
use snare::{Snare, Sympathy};
use tambourine::Tambourine;

/// Output-bus index of each voice, matching `VOICE_NAMES`.
pub const KICK: usize = 0;
pub const SNARE: usize = 1;
pub const HIHAT: usize = 2;
pub const HIGH_TOM: usize = 3;
pub const LOW_TOM: usize = 4;
pub const CRASH: usize = 5;
pub const RIDE: usize = 6;
pub const TAMBOURINE: usize = 7;

/// Voices with a choke step: the hand grabs the crash or ride, the hi-hat's two
/// cymbals snap shut.
pub fn can_choke(voice: usize) -> bool {
    matches!(voice, HIHAT | CRASH | RIDE)
}

/// Voices with a roll step: a double stroke, the main stroke and its bounce.
pub fn can_roll(voice: usize) -> bool {
    voice == SNARE
}

/// Grab knob position at which a choke takes its reference time.
pub const GRAB_DEFAULT: f32 = 0.5;

/// How much longer a choke takes at Grab `grab` (0..1): x4 for a hand barely
/// touching the cymbal (or a slow foot), x1 at `GRAB_DEFAULT`, x0.25 for a sharp
/// pinch. Exponential, since durations are heard as ratios.
pub fn grab_time_scale(grab: f32) -> f32 {
    (2.0 - 4.0 * grab.clamp(0.0, 1.0)).exp2()
}

/// Per-hit deviations of a humanized hit, at unit variance times Randomness (all
/// 0 for a machine hit). Each voice maps them to its own depths:
/// - `pitch`: a few cents, where the stick loads the head's tension;
/// - `decay`: a few percent of ring time (hand, head settling);
/// - `tone`: where the stick lands (centre / edge, bow / edge), which modes it
///   excites: the largest change from hit to hit.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Variation {
    pub pitch: f32,
    pub decay: f32,
    pub tone: f32,
}

impl Variation {
    pub const NONE: Self = Self {
        pitch: 0.0,
        decay: 0.0,
        tone: 0.0,
    };
}

pub struct Voices {
    pub kick: Kick,
    pub snare: Snare,
    pub hihat: HiHat,
    pub high_tom: HighTom,
    pub low_tom: LowTom,
    pub crash: Crash,
    pub ride: Ride,
    pub tambourine: Tambourine,
    /// The snare's wires buzzing along with the kick and toms.
    pub sympathy: Sympathy,
}

impl Voices {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            kick: Kick::new(sample_rate),
            snare: Snare::new(sample_rate),
            hihat: HiHat::new(sample_rate),
            high_tom: HighTom::new(sample_rate),
            low_tom: LowTom::new(sample_rate),
            crash: Crash::new(sample_rate),
            ride: Ride::new(sample_rate),
            tambourine: Tambourine::new(sample_rate),
            sympathy: Sympathy::new(sample_rate),
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.kick.set_sample_rate(sample_rate);
        self.snare.set_sample_rate(sample_rate);
        self.hihat.set_sample_rate(sample_rate);
        self.high_tom.set_sample_rate(sample_rate);
        self.low_tom.set_sample_rate(sample_rate);
        self.crash.set_sample_rate(sample_rate);
        self.ride.set_sample_rate(sample_rate);
        self.tambourine.set_sample_rate(sample_rate);
        self.sympathy.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        self.kick.reset();
        self.snare.reset();
        self.hihat.reset();
        self.high_tom.reset();
        self.low_tom.reset();
        self.crash.reset();
        self.ride.reset();
        self.tambourine.reset();
        self.sympathy.reset();
    }

    pub fn trigger(&mut self, voice: usize, velocity: f32, variation: Variation) {
        match voice {
            KICK => self.kick.trigger_with(velocity, variation),
            SNARE => self.snare.trigger_with(velocity, variation),
            HIHAT => self.hihat.trigger_with(velocity, variation),
            HIGH_TOM => self.high_tom.trigger_with(velocity, variation),
            LOW_TOM => self.low_tom.trigger_with(velocity, variation),
            CRASH => self.crash.trigger_with(velocity, variation),
            RIDE => self.ride.trigger_with(velocity, variation),
            TAMBOURINE => self.tambourine.trigger_with(velocity, variation),
            // Remaining voices land one at a time in Phase 3.
            _ => {}
        }
    }

    /// Chokes a ringing cymbal at Grab `grab`. Voices without a choke ignore it.
    pub fn choke(&mut self, voice: usize, velocity: f32, grab: f32) {
        match voice {
            CRASH => self.crash.choke(velocity, grab),
            RIDE => self.ride.choke(velocity, grab),
            HIHAT => self.hihat.choke(velocity, grab),
            _ => {}
        }
    }

    /// How early a choke must start for its sound to land on time: the hi-hat's
    /// plates take a while to meet.
    pub fn choke_lead(&self, voice: usize, velocity: f32, grab: f32) -> u32 {
        if voice == HIHAT {
            self.hihat.closing_samples(velocity, grab)
        } else {
            0
        }
    }

    /// Renders one sample of every voice, already scaled by its Level.
    /// Smoothers are advanced every sample, even for idle voices, so automation
    /// never lags behind.
    pub fn next_frame(&mut self, params: &SackParams) -> [f32; NUM_VOICES] {
        // Each voice before its Level, which the snare's sympathetic buzz hears.
        let mut raw = [0.0; NUM_VOICES];
        let mut levels = [0.0; NUM_VOICES];

        let p = &params.kick;
        levels[KICK] = p.level.smoothed.next();
        raw[KICK] = self.kick.next_sample(
            p.decay.smoothed.next(),
            p.drive.smoothed.next(),
            p.detonate.smoothed.next(),
        );

        let p = &params.snare;
        levels[SNARE] = p.level.smoothed.next();
        let garageness = p.garageness.smoothed.next();
        raw[SNARE] =
            self.snare.next_sample(p.decay.smoothed.next(), garageness, p.slag.smoothed.next());

        let p = &params.hihat;
        levels[HIHAT] = p.level.smoothed.next();
        raw[HIHAT] = self.hihat.next_sample(
            p.opening.smoothed.next(),
            p.pitch.smoothed.next(),
            p.scraping.smoothed.next(),
        );

        let p = &params.high_tom;
        levels[HIGH_TOM] = p.level.smoothed.next();
        raw[HIGH_TOM] = self.high_tom.next_sample(
            p.decay.smoothed.next(),
            p.tension.smoothed.next(),
            p.dislocate.smoothed.next(),
        );

        let p = &params.low_tom;
        levels[LOW_TOM] = p.level.smoothed.next();
        raw[LOW_TOM] = self.low_tom.next_sample(
            p.decay.smoothed.next(),
            p.tension.smoothed.next(),
            p.sub_mutate.smoothed.next(),
        );

        let p = &params.crash;
        levels[CRASH] = p.level.smoothed.next();
        raw[CRASH] = self.crash.next_sample(
            p.decay.smoothed.next(),
            p.abrasiveness.smoothed.next(),
            p.grit_buffer.smoothed.next(),
        );

        let p = &params.ride;
        levels[RIDE] = p.level.smoothed.next();
        raw[RIDE] = self.ride.next_sample(
            p.decay.smoothed.next(),
            p.dirt.smoothed.next(),
            p.chop.smoothed.next(),
        );

        let p = &params.tambourine;
        levels[TAMBOURINE] = p.level.smoothed.next();
        raw[TAMBOURINE] = self.tambourine.next_sample(
            p.decay.smoothed.next(),
            p.jangle.smoothed.next(),
            p.rattle_rust.smoothed.next(),
        );

        // The snare's wires, set buzzing by the kick and toms: its own sound.
        let buzz = params.snare_buzz.smoothed.next();
        if buzz > 0.0 {
            raw[SNARE] += buzz * self.sympathy.process(&raw, garageness);
        }

        std::array::from_fn(|voice| levels[voice] * raw[voice])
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

/// `(tanh(g*x + b) - tanh(b)) / (1 + tanh(b))`: the bias adds even harmonics,
/// subtracting `tanh(b)` keeps 0 -> 0, and the divisor bounds the output to [-1, 1].
pub fn asym_tanh(x: f32, gain: f32, bias: f32) -> f32 {
    let tb = bias.tanh();
    ((gain * x + bias).tanh() - tb) / (1.0 + tb)
}

/// Two-pole modal resonator: `y[n] = x[n] + 2r*cos(w)*y[n-1] - r^2*y[n-2]`.
/// The output is scaled by `sin(w)` so an impulse rings at the same amplitude
/// whatever the decay time.
#[derive(Debug, Default, Clone)]
pub struct Resonator {
    b1: f32,
    b2: f32,
    norm: f32,
    y1: f32,
    y2: f32,
}

impl Resonator {
    /// `tau_s` is the amplitude decay time constant of the ringing.
    pub fn set(&mut self, freq_hz: f32, tau_s: f32, sample_rate: f32) {
        let w = TAU * freq_hz.min(0.45 * sample_rate) / sample_rate;
        let r = (-1.0 / (tau_s * sample_rate)).exp();
        self.b1 = 2.0 * r * w.cos();
        self.b2 = -r * r;
        self.norm = w.sin();
    }

    pub fn reset(&mut self) {
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = x + self.b1 * self.y1 + self.b2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y * self.norm
    }
}

/// One-pole high-pass: `y[n] = a * (y[n-1] + x[n] - x[n-1])`.
#[derive(Debug, Default)]
pub struct HighPass {
    a: f32,
    prev_in: f32,
    prev_out: f32,
}

impl HighPass {
    pub fn set(&mut self, cutoff_hz: f32, sample_rate: f32) {
        let rc = 1.0 / (TAU * cutoff_hz);
        self.a = rc / (rc + 1.0 / sample_rate);
    }

    pub fn reset(&mut self) {
        self.prev_in = 0.0;
        self.prev_out = 0.0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.a * (self.prev_out + x - self.prev_in);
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

/// Stick contact: the force is a half-sine lasting Tc, and the sound follows its
/// derivative (a click with no DC). Harder hits bounce off sooner, so the
/// contact shortens with velocity and the click gets brighter on its own.
const STICK_CONTACT_S: (f32, f32) = (0.0009, 0.0004);
/// Wood-on-head "tock": a heavily damped resonance struck by the same force.
const STICK_TOCK_TAU_S: f32 = 0.0025;
const STICK_TOCK_MIX: f32 = 1.0;
/// Contact roughness: noise shaped by the force.
const STICK_GRIT_MIX: f32 = 0.3;

/// The stick hitting a head, shared by the snare and the toms: click, "tock" and
/// grit, at a peak of roughly 1 before the drum's own level.
#[derive(Debug)]
pub struct Stick {
    tock_hz: f32,
    pos: f32,
    step: f32,
    force: f32,
    tock: Resonator,
}

impl Stick {
    pub fn new(tock_hz: f32) -> Self {
        Self { tock_hz, pos: 1.0, step: 0.0, force: 0.0, tock: Resonator::default() }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.tock.set(self.tock_hz, STICK_TOCK_TAU_S, sample_rate);
    }

    pub fn reset(&mut self) {
        self.pos = 1.0;
        self.force = 0.0;
        self.tock.reset();
    }

    pub fn strike(&mut self, velocity: f32, sample_rate: f32) {
        let contact_s = STICK_CONTACT_S.0 + (STICK_CONTACT_S.1 - STICK_CONTACT_S.0) * velocity;
        self.pos = 0.0;
        self.step = 1.0 / (contact_s * sample_rate);
    }

    pub fn in_contact(&self) -> bool {
        self.pos < 1.0
    }

    /// `white` is the voice's noise sample, used for the grit.
    pub fn process(&mut self, white: f32) -> f32 {
        let force = if self.pos < 1.0 { (PI * self.pos).sin() } else { 0.0 };
        self.pos = (self.pos + self.step).min(1.0);
        // Derivative normalized to a peak of ~1 whatever the contact time.
        let click = (force - self.force) / (PI * self.step);
        self.force = force;
        let tock = self.tock.process(force);
        click + tock * STICK_TOCK_MIX + white * force * STICK_GRIT_MIX
    }
}

/// Band-limited square (PolyBLEP): `phase` in [0, 1), `inc` = frequency / sample rate.
pub fn blep_square(phase: f32, inc: f32) -> f32 {
    let naive = if phase < 0.5 { 1.0 } else { -1.0 };
    naive + poly_blep(phase, inc) - poly_blep((phase + 0.5) % 1.0, inc)
}

/// Polynomial correction around a discontinuity at phase 0.
pub fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let t = t / dt;
        2.0 * t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + 2.0 * t + 1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Voices whose `trigger_with` maps the per-hit `Variation`.
    const VARIED: [usize; NUM_VOICES] =
        [KICK, SNARE, HIHAT, HIGH_TOM, LOW_TOM, CRASH, RIDE, TAMBOURINE];

    /// One voice's own output at its default knobs.
    fn render_one(voices: &mut Voices, voice: usize, n: usize) -> Vec<f32> {
        (0..n)
            .map(|_| match voice {
                KICK => voices.kick.next_sample(0.2, 0.0, 0.0),
                SNARE => voices.snare.next_sample(0.3, 0.0, 0.0),
                HIHAT => voices.hihat.next_sample(0.2, 0.0, 0.0),
                HIGH_TOM => voices.high_tom.next_sample(0.4, 0.5, 0.0),
                LOW_TOM => voices.low_tom.next_sample(0.5, 0.5, 0.0),
                CRASH => voices.crash.next_sample(0.5, 0.0, 0.0),
                RIDE => voices.ride.next_sample(0.5, 0.2, 0.0),
                TAMBOURINE => voices.tambourine.next_sample(0.5, 0.5, 0.0),
                _ => unreachable!("no variation on voice {voice}"),
            })
            .collect()
    }

    #[test]
    fn variation_reaches_every_varied_voice() {
        let varied = Variation {
            pitch: 1.0,
            decay: 1.0,
            tone: 1.0,
        };
        for voice in VARIED {
            let hit = |variation: Variation| {
                let mut voices = Voices::new(48_000.0);
                voices.trigger(voice, 1.0, variation);
                render_one(&mut voices, voice, 4_800)
            };
            assert_ne!(hit(Variation::NONE), hit(varied), "voice {voice} ignores its variation");
        }
    }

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
    fn resonator_rings_at_its_frequency_and_decays() {
        let sr = 48_000.0;
        let mut res = Resonator::default();
        res.set(200.0, 0.05, sr);
        let out: Vec<f32> = (0..9_600)
            .map(|n| res.process(if n == 0 { 1.0 } else { 0.0 }))
            .collect();
        // Impulse-normalized: first peak close to 1 regardless of decay.
        let first_peak = out[..240].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((first_peak - 1.0).abs() < 0.1, "first peak {first_peak}");
        // 200 Hz over 0.1 s -> 20 upward zero crossings.
        let ups = out[..4_800].windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count();
        assert!((19..=21).contains(&ups), "{ups} crossings");
        // tau = 50 ms: about e^-3.75 ~ 0.023 left after 0.19 s.
        assert!(out[9_000..].iter().all(|s| s.abs() < 0.03));
    }

    #[test]
    fn dc_blocker_removes_offset() {
        let mut dc = DcBlocker::default();
        dc.set_sample_rate(48_000.0);
        let last = (0..48_000).map(|_| dc.process(0.5)).last().unwrap();
        assert!(last.abs() < 1e-3);
    }
}
