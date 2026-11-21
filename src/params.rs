//! Host-automatable parameters.
//!
//! Parameter IDs are part of the saved DAW state: never rename an `#[id]` or
//! `id_prefix` once a build has been used in a project.

use nih_plug::prelude::*;
use nih_plug_vizia::ViziaState;
use std::sync::Arc;

use crate::sequencer::PatternBank;
use crate::voices::{CRASH, GRAB_DEFAULT, HIHAT, RIDE};

/// Normalized 0..1 control, displayed as a percentage. Each DSP model maps it to
/// its own internal range.
fn percent(name: impl Into<String>, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

/// Voice Level range, in dB. Nobody mixes a voice lower than -32 dB, so the fader's travel
/// is spent on the useful part.
const LEVEL_MIN_DB: f32 = -32.0;
const LEVEL_MAX_DB: f32 = 6.0;

/// Voice mix level (linear gain, displayed in dB). Shown as a fader in the GUI,
/// unlike the 3 sculpting controls which are knobs.
fn level(voice: &str) -> FloatParam {
    FloatParam::new(
        format!("{voice} Level"),
        util::db_to_gain(-6.0),
        FloatRange::Skewed {
            min: util::db_to_gain(LEVEL_MIN_DB),
            max: util::db_to_gain(LEVEL_MAX_DB),
            factor: FloatRange::gain_skew_factor(LEVEL_MIN_DB, LEVEL_MAX_DB),
        },
    )
    .with_smoother(SmoothingStyle::Logarithmic(20.0))
    .with_unit(" dB")
    .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
    .with_string_to_value(formatters::s2v_f32_gain_to_db())
}

fn fx_on_out(voice: &str) -> BoolParam {
    BoolParam::new(format!("{voice} FX on Out"), false)
}

fn mute(voice: &str) -> BoolParam {
    BoolParam::new(format!("{voice} Mute"), false)
}

/// Range of the HPF and LPF cutoffs. At its end stop each filter is bypassed.
pub const CUTOFF_MIN_HZ: f32 = 20.0;
pub const CUTOFF_MAX_HZ: f32 = 20_000.0;

fn cutoff(name: &str, default: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min: CUTOFF_MIN_HZ,
            max: CUTOFF_MAX_HZ,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_smoother(SmoothingStyle::Logarithmic(50.0))
    .with_value_to_string(formatters::v2s_f32_hz_then_khz(1))
    .with_string_to_value(formatters::s2v_f32_hz_then_khz())
}

// ---- Voices ----------------------------------------------------------------
// Each voice has a mix `level` (fader) plus exactly 3 sculpting controls (knobs).
// The cymbals that choke also get a `grab` knob: the speed of their chokes.

#[derive(Params)]
pub struct KickParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Sub-bass tail length, short punk thud to long rave 808 sub.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Asymmetrical waveshaping distortion.
    #[id = "drive"]
    pub drive: FloatParam,
    /// Chaotic FM feedback loop on the oscillator (blown-out speaker).
    #[id = "detonate"]
    pub detonate: FloatParam,
}

#[derive(Params)]
pub struct SnareParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Envelope length of both the oscillator snap and the noise tail.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Tight punk snare to ringing, metallic, un-tuned trash can.
    #[id = "garage"]
    pub garageness: FloatParam,
    /// Micro-delay feedback line inside the noise generator.
    #[id = "slag"]
    pub slag: FloatParam,
}

#[derive(Params)]
pub struct HiHatParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Choked tick to long sizzling open hat (acts as the hat's decay).
    #[id = "opening"]
    pub opening: FloatParam,
    /// Shifts the metallic cluster frequencies, in semitones.
    #[id = "pitch"]
    pub pitch: FloatParam,
    /// Sample-and-hold downsampler grit.
    #[id = "scraping"]
    pub scraping: FloatParam,
    /// Speed of the foot closing the pedal on a choke step, slow to sharp.
    #[id = "grab"]
    pub grab: FloatParam,
}

#[derive(Params)]
pub struct HighTomParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Ring time of the resonant body.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Depth and speed of the initial pitch drop.
    #[id = "tension"]
    pub tension: FloatParam,
    /// Hard-sync to an internal high-frequency clock.
    #[id = "dislocate"]
    pub dislocate: FloatParam,
}

#[derive(Params)]
pub struct LowTomParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Sub-frequency decay and room.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Pitch drop depth and low-end resonance focus.
    #[id = "tension"]
    pub tension: FloatParam,
    /// Sub-octave square wave clipper driven into the body.
    #[id = "submutate"]
    pub sub_mutate: FloatParam,
}

#[derive(Params)]
pub struct CrashParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Wash and fadeout length.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Digital dirt, clipping and high-frequency bite.
    #[id = "abrasive"]
    pub abrasiveness: FloatParam,
    /// Frozen micro-window of noise looped erratically (sampler read error).
    #[id = "gritbuf"]
    pub grit_buffer: FloatParam,
    /// Speed of the hand grabbing the cymbal on a choke step, slow to sharp.
    #[id = "grab"]
    pub grab: FloatParam,
}

#[derive(Params)]
pub struct RideParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Ring and decay of the cymbal body.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Inharmonic FM modulation depth.
    #[id = "dirt"]
    pub dirt: FloatParam,
    /// Audio-rate square-wave gating of the tail.
    #[id = "chop"]
    pub chop: FloatParam,
    /// Speed of the hand grabbing the cymbal on a choke step, slow to sharp.
    #[id = "grab"]
    pub grab: FloatParam,
}

#[derive(Params)]
pub struct TambourineParams {
    /// Mix level of the voice on its own output and on the Master bus.
    #[id = "level"]
    pub level: FloatParam,
    /// Also run the global FX on the voice's individual output (the Master
    /// always gets them).
    #[id = "fxout"]
    pub fx_on_out: BoolParam,
    /// Silences the voice everywhere: its output, the Master and the other mics' bleed.
    #[id = "mute"]
    pub mute: BoolParam,
    /// Overall decay of the roll or hit.
    #[id = "decay"]
    pub decay: FloatParam,
    /// Loose hand-shaker roll to harsh, dense tambourine ring.
    #[id = "jangle"]
    pub jangle: FloatParam,
    /// Ring modulation at unstable frequencies.
    #[id = "rust"]
    pub rattle_rust: FloatParam,
}

// ---- Root ------------------------------------------------------------------

#[derive(Params)]
pub struct SackParams {
    // Voices, in output-bus order (see `VOICE_NAMES`).
    #[nested(id_prefix = "kick", group = "Kick")]
    pub kick: KickParams,
    #[nested(id_prefix = "snare", group = "Snare")]
    pub snare: SnareParams,
    #[nested(id_prefix = "hihat", group = "Hi-Hat")]
    pub hihat: HiHatParams,
    #[nested(id_prefix = "htom", group = "High Tom")]
    pub high_tom: HighTomParams,
    #[nested(id_prefix = "ltom", group = "Low Tom")]
    pub low_tom: LowTomParams,
    #[nested(id_prefix = "crash", group = "Crash")]
    pub crash: CrashParams,
    #[nested(id_prefix = "ride", group = "Ride")]
    pub ride: RideParams,
    #[nested(id_prefix = "tamb", group = "Tambourine")]
    pub tambourine: TambourineParams,

    // ---- Global FX -----------------------------------------------------------
    /// Master high-pass cutoff.
    #[id = "hpf"]
    pub hpf_cutoff: FloatParam,

    /// Master low-pass cutoff.
    #[id = "lpf"]
    pub lpf_cutoff: FloatParam,

    /// Global wave-shaper / clipper amount.
    #[id = "saturation"]
    pub saturation: FloatParam,

    /// Hard clipper after the saturation: threshold from 0 down to -24 dBFS.
    #[id = "clipper"]
    pub clipper: FloatParam,

    /// Wet level of the room ambience.
    #[id = "room"]
    pub room_amount: FloatParam,

    /// Rehearsal room to large live room.
    #[id = "roomsize"]
    pub room_size: FloatParam,

    /// Kit stereo image on the Master: from a centred mono kit to a spaced pair
    /// of overhead mics.
    #[id = "overheads"]
    pub overheads: FloatParam,

    /// Spill of the kit into each voice's close mic, on the Master.
    #[id = "bleed"]
    pub bleed: FloatParam,

    /// Snare wires buzzing along with the kick and toms.
    #[id = "snarebuzz"]
    pub snare_buzz: FloatParam,

    /// Final master output gain, applied after saturation.
    #[id = "master"]
    pub master_gain: FloatParam,

    // ---- Groove & humanization -----------------------------------------------
    /// Delay applied to off-beat 16ths. 0% = straight, 100% = full triplet feel.
    #[id = "swing"]
    pub swing: FloatParam,

    /// Random micro-timing (and velocity) deviation per hit.
    #[id = "random"]
    pub randomness: FloatParam,

    /// Macro: scales velocity and accent contrast from a soft player to a
    /// heavy-hitting punk drummer.
    #[id = "artillery"]
    pub artillery: FloatParam,

    // ---- Sequencer -----------------------------------------------------------
    /// The 4 patterns (A-D), saved in the DAW project. Not automatable.
    #[persist = "patterns"]
    pub patterns: Arc<PatternBank>,

    // ---- Editor ----------------------------------------------------------------
    /// Editor window state (user scale factor), saved in the DAW project. Not automatable.
    #[persist = "editor-state"]
    pub editor_state: Arc<ViziaState>,
}

impl Default for SackParams {
    fn default() -> Self {
        Self {
            kick: KickParams {
                level: level("Kick"),
                fx_on_out: fx_on_out("Kick"),
                mute: mute("Kick"),
                decay: percent("Kick Decay", 0.2),
                drive: percent("Kick Drive", 0.0),
                detonate: percent("Kick Detonate", 0.0),
            },
            snare: SnareParams {
                level: level("Snare"),
                fx_on_out: fx_on_out("Snare"),
                mute: mute("Snare"),
                decay: percent("Snare Decay", 0.3),
                garageness: percent("Snare Garageness", 0.0),
                slag: percent("Snare Slag/Shrapnel", 0.0),
            },
            hihat: HiHatParams {
                level: level("Hi-Hat"),
                fx_on_out: fx_on_out("Hi-Hat"),
                mute: mute("Hi-Hat"),
                opening: percent("Hi-Hat Opening", 0.2),
                pitch: FloatParam::new(
                    "Hi-Hat Pitch",
                    0.0,
                    FloatRange::Linear {
                        min: -12.0,
                        max: 12.0,
                    },
                )
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_step_size(0.01)
                .with_unit(" st"),
                scraping: percent("Hi-Hat Scraping", 0.0),
                grab: percent("Hi-Hat Grab", GRAB_DEFAULT),
            },
            high_tom: HighTomParams {
                level: level("High Tom"),
                fx_on_out: fx_on_out("High Tom"),
                mute: mute("High Tom"),
                decay: percent("High Tom Decay", 0.4),
                tension: percent("High Tom Tension", 0.5),
                dislocate: percent("High Tom Dislocate", 0.0),
            },
            low_tom: LowTomParams {
                level: level("Low Tom"),
                fx_on_out: fx_on_out("Low Tom"),
                mute: mute("Low Tom"),
                decay: percent("Low Tom Decay", 0.5),
                tension: percent("Low Tom Tension", 0.5),
                sub_mutate: percent("Low Tom Sub-Mutate", 0.0),
            },
            crash: CrashParams {
                level: level("Crash"),
                fx_on_out: fx_on_out("Crash"),
                mute: mute("Crash"),
                decay: percent("Crash Decay", 0.5),
                abrasiveness: percent("Crash Abrasiveness", 0.0),
                grit_buffer: percent("Crash Grit-Buffer", 0.0),
                grab: percent("Crash Grab", GRAB_DEFAULT),
            },
            ride: RideParams {
                level: level("Ride"),
                fx_on_out: fx_on_out("Ride"),
                mute: mute("Ride"),
                decay: percent("Ride Decay", 0.5),
                dirt: percent("Ride Dirt", 0.2),
                chop: percent("Ride Chop/Gating", 0.0),
                grab: percent("Ride Grab", GRAB_DEFAULT),
            },
            tambourine: TambourineParams {
                level: level("Tambourine"),
                fx_on_out: fx_on_out("Tambourine"),
                mute: mute("Tambourine"),
                decay: percent("Tambourine Decay", 0.3),
                jangle: percent("Tambourine Jangle/Density", 0.3),
                rattle_rust: percent("Tambourine Rattle-Rust", 0.0),
            },

            hpf_cutoff: cutoff("HPF Cutoff", CUTOFF_MIN_HZ),
            lpf_cutoff: cutoff("LPF Cutoff", CUTOFF_MAX_HZ),
            saturation: percent("Saturation", 0.0),
            clipper: percent("Clipper", 0.0),
            room_amount: percent("Room Amount", 0.15),
            room_size: percent("Room Size", 0.3),
            overheads: percent("Overheads", 0.0),
            bleed: percent("Bleed", 0.0),
            snare_buzz: percent("Snare Buzz", 0.0),
            master_gain: FloatParam::new(
                "Master Gain",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-60.0),
                    max: util::db_to_gain(6.0),
                    factor: FloatRange::gain_skew_factor(-60.0, 6.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(50.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),

            swing: percent("Swing", 0.0),
            randomness: percent("Randomness", 0.0),
            artillery: percent("Artillery", 0.5),

            patterns: Arc::new(PatternBank::default()),

            editor_state: crate::editor::default_state(),
        }
    }
}

impl SackParams {
    /// Whether the global FX also run on this voice's individual output.
    pub fn fx_on_out(&self, voice: usize) -> bool {
        [
            &self.kick.fx_on_out,
            &self.snare.fx_on_out,
            &self.hihat.fx_on_out,
            &self.high_tom.fx_on_out,
            &self.low_tom.fx_on_out,
            &self.crash.fx_on_out,
            &self.ride.fx_on_out,
            &self.tambourine.fx_on_out,
        ][voice]
            .value()
    }

    pub fn muted(&self, voice: usize) -> bool {
        [
            &self.kick.mute,
            &self.snare.mute,
            &self.hihat.mute,
            &self.high_tom.mute,
            &self.low_tom.mute,
            &self.crash.mute,
            &self.ride.mute,
            &self.tambourine.mute,
        ][voice]
            .value()
    }

    /// The Grab knob of a voice with a choke step (`GRAB_DEFAULT` for the others).
    pub fn grab(&self, voice: usize) -> f32 {
        match voice {
            HIHAT => self.hihat.grab.value(),
            CRASH => self.crash.grab.value(),
            RIDE => self.ride.grab.value(),
            _ => GRAB_DEFAULT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn level_three_params_fx_toggle_and_mute_per_voice_and_unique_ids() {
        let params = SackParams::default();
        let map = params.param_map();
        let ids: HashSet<_> = map.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(ids.len(), map.len(), "duplicate parameter IDs");

        for prefix in ["kick", "snare", "hihat", "htom", "ltom", "crash", "ride", "tamb"] {
            let count = ids.iter().filter(|id| id.starts_with(&format!("{prefix}_"))).count();
            // The cymbals that choke add their Grab.
            let chokes = matches!(prefix, "hihat" | "crash" | "ride");
            assert_eq!(
                count,
                6 + chokes as usize,
                "{prefix} should expose Level + 3 parameters + FX on Out + Mute (+ Grab)"
            );
            assert!(ids.contains(format!("{prefix}_level").as_str()));
            assert!(ids.contains(format!("{prefix}_fxout").as_str()));
            assert!(ids.contains(format!("{prefix}_mute").as_str()));
            assert_eq!(ids.contains(format!("{prefix}_grab").as_str()), chokes);
        }
    }
}
