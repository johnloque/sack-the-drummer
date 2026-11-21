//! The Vizia editor. Layout and design choices are documented in `GUI_DESIGN.md`.
//!
//! The editor only holds `Arc`s to state shared with the audio thread (parameters, then the
//! pattern bank and the playhead), all of it atomic, so the GUI never blocks `process()`.
//! Parameter widgets never write the parameters themselves: they emit `ParamEvent`s, which
//! nih-plug forwards to the host as begin / set / end gestures (so drags record automation).

use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::{create_vizia_editor, ViziaState, ViziaTheming};
use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::Arc;

mod fader;
mod fonts;
mod fx_toggle;
mod gesture;
mod glow;
mod grime;
mod knob;
mod pad;
mod panel;
mod voice_switch;
mod wear;
mod worn;

use fader::Fader;
use fx_toggle::FxToggle;
use knob::Knob;
use pad::{Mark, StepPad};
use panel::Panel;
use voice_switch::VoiceSwitch;
use worn::WornLabel;

use crate::params::SackParams;
use crate::sequencer::{Step, NUM_STEPS, PATTERN_NAMES};
use crate::NUM_VOICES;

/// Window size in logical pixels, before the user scale factor (75 % to 150 %).
pub const WINDOW_WIDTH: u32 = 1120;
pub const WINDOW_HEIGHT: u32 = 680;

/// The GUI scales on offer, and their keys.
const SCALES: [(f64, &str); 4] = [(0.75, "75"), (1.0, "100"), (1.25, "125"), (1.5, "150")];

#[derive(Lens)]
struct Data {
    params: Arc<SackParams>,
    /// Pattern step playing, -1 when stopped. Written by the audio thread.
    playhead: Arc<AtomicI8>,
    /// Holds the GUI scale, saved with the project.
    editor_state: Arc<ViziaState>,
}

// The sequencer widgets bind lenses that read the atomics directly. The baseview backend
// re-evaluates every binding on every frame (~60 Hz) and restyles a view only when its value
// changed, so the grid follows the playhead and MIDI pattern switches with no polling of our own.
// (Vizia timers never fire in this backend.)

/// The state of a step of the active pattern.
fn step_state(voice: usize, step: usize) -> impl Lens<Target = Step> {
    Data::params.map(move |p| p.patterns.step(p.patterns.active_pattern(), voice, step))
}

fn is_accent(step: usize) -> impl Lens<Target = bool> {
    Data::params.map(move |p| p.patterns.is_accent(p.patterns.active_pattern(), step))
}

fn is_active_pattern(pattern: usize) -> impl Lens<Target = bool> {
    Data::params.map(move |p| p.patterns.active_pattern() == pattern)
}

fn playhead() -> impl Lens<Target = i8> {
    Data::playhead.map(|p| p.load(Ordering::Relaxed))
}

/// The GUI scale the window will open at next time.
fn stored_scale() -> impl Lens<Target = f64> {
    Data::editor_state.map(|state| state.user_scale_factor())
}

/// Sets the scale the window opens at. The pinned baseview never reports a resize of an open
/// window on macOS, so vizia would keep drawing at the old scale in a smaller view: the scale
/// only takes effect when the window is opened again. `set` is how nih-plug restores the state
/// from a project; it only copies the scale.
fn store_scale(state: &Arc<ViziaState>, scale: f64) {
    // A fresh state has no other owner, so unwrapping its `Arc` always succeeds.
    let new_state = ViziaState::new_with_default_scale_factor(default_size, scale);
    if let Ok(new_state) = Arc::try_unwrap(new_state) {
        state.set(new_state);
    }
}

enum GridEvent {
    /// A click on a step: off -> hit -> choke / roll -> off.
    CycleStep { voice: usize, step: usize },
    ToggleAccent(usize),
    SelectPattern(usize),
    /// A click on a scale key: the window opens at that scale next time.
    SelectScale(f64),
}

impl Model for Data {
    fn event(&mut self, _cx: &mut EventContext, event: &mut Event) {
        event.map(|grid_event, _| {
            // Edits go to the active pattern, the one on screen.
            let bank = &self.params.patterns;
            let pattern = bank.active_pattern();
            match *grid_event {
                GridEvent::CycleStep { voice, step } => bank.cycle_step(pattern, voice, step),
                GridEvent::ToggleAccent(step) => bank.toggle_accent(pattern, step),
                GridEvent::SelectPattern(pattern) => bank.set_active_pattern(pattern),
                GridEvent::SelectScale(scale) => store_scale(&self.editor_state, scale),
            }
        });
    }
}

/// Selects one parameter in the shared params. Plain function pointers are `Copy + 'static`,
/// as the param widgets require, and let one row builder serve the 8 different voice structs.
type FloatMap = fn(&Arc<SackParams>) -> &FloatParam;
type BoolMap = fn(&Arc<SackParams>) -> &BoolParam;

/// A knob: its short panel label and its parameter.
type KnobSpec = (&'static str, FloatMap);

/// One voice row, in output-bus order.
struct VoiceRow {
    label: &'static str,
    fx_on_out: BoolMap,
    mute: BoolMap,
    /// Up to 4 knobs; the 4th slot holds Grab or a decorative artefact.
    knobs: [Option<KnobSpec>; 4],
    level: FloatMap,
}

fn voice_rows() -> [VoiceRow; NUM_VOICES] {
    [
        VoiceRow {
            label: "KICK",
            fx_on_out: |p| &p.kick.fx_on_out,
            mute: |p| &p.kick.mute,
            knobs: [
                Some(("DECAY", |p| &p.kick.decay)),
                Some(("DRIVE", |p| &p.kick.drive)),
                Some(("DETON", |p| &p.kick.detonate)),
                None,
            ],
            level: |p| &p.kick.level,
        },
        VoiceRow {
            label: "SNARE",
            fx_on_out: |p| &p.snare.fx_on_out,
            mute: |p| &p.snare.mute,
            knobs: [
                Some(("DECAY", |p| &p.snare.decay)),
                Some(("GARAGE", |p| &p.snare.garageness)),
                Some(("SLAG", |p| &p.snare.slag)),
                None,
            ],
            level: |p| &p.snare.level,
        },
        VoiceRow {
            label: "HI-HAT",
            fx_on_out: |p| &p.hihat.fx_on_out,
            mute: |p| &p.hihat.mute,
            knobs: [
                Some(("OPEN", |p| &p.hihat.opening)),
                Some(("PITCH", |p| &p.hihat.pitch)),
                Some(("SCRAPE", |p| &p.hihat.scraping)),
                Some(("GRAB", |p| &p.hihat.grab)),
            ],
            level: |p| &p.hihat.level,
        },
        VoiceRow {
            label: "H.TOM",
            fx_on_out: |p| &p.high_tom.fx_on_out,
            mute: |p| &p.high_tom.mute,
            knobs: [
                Some(("DECAY", |p| &p.high_tom.decay)),
                Some(("TENSION", |p| &p.high_tom.tension)),
                Some(("DISLOC", |p| &p.high_tom.dislocate)),
                None,
            ],
            level: |p| &p.high_tom.level,
        },
        VoiceRow {
            label: "L.TOM",
            fx_on_out: |p| &p.low_tom.fx_on_out,
            mute: |p| &p.low_tom.mute,
            knobs: [
                Some(("DECAY", |p| &p.low_tom.decay)),
                Some(("TENSION", |p| &p.low_tom.tension)),
                Some(("SUB-MUT", |p| &p.low_tom.sub_mutate)),
                None,
            ],
            level: |p| &p.low_tom.level,
        },
        VoiceRow {
            label: "CRASH",
            fx_on_out: |p| &p.crash.fx_on_out,
            mute: |p| &p.crash.mute,
            knobs: [
                Some(("DECAY", |p| &p.crash.decay)),
                Some(("ABRASIV", |p| &p.crash.abrasiveness)),
                Some(("GRIT", |p| &p.crash.grit_buffer)),
                Some(("GRAB", |p| &p.crash.grab)),
            ],
            level: |p| &p.crash.level,
        },
        VoiceRow {
            label: "RIDE",
            fx_on_out: |p| &p.ride.fx_on_out,
            mute: |p| &p.ride.mute,
            knobs: [
                Some(("DECAY", |p| &p.ride.decay)),
                Some(("DIRT", |p| &p.ride.dirt)),
                Some(("CHOP", |p| &p.ride.chop)),
                Some(("GRAB", |p| &p.ride.grab)),
            ],
            level: |p| &p.ride.level,
        },
        VoiceRow {
            label: "TAMB",
            fx_on_out: |p| &p.tambourine.fx_on_out,
            mute: |p| &p.tambourine.mute,
            knobs: [
                Some(("DECAY", |p| &p.tambourine.decay)),
                Some(("JANGLE", |p| &p.tambourine.jangle)),
                Some(("RUST", |p| &p.tambourine.rattle_rust)),
                None,
            ],
            level: |p| &p.tambourine.level,
        },
    ]
}

/// The global rack groups, left to right.
fn rack_groups() -> [(&'static str, &'static [KnobSpec]); 5] {
    [
        ("FILTER", &[("HPF", |p| &p.hpf_cutoff), ("LPF", |p| &p.lpf_cutoff)]),
        (
            "GROOVE",
            &[
                ("SWING", |p| &p.swing),
                ("RANDOM", |p| &p.randomness),
                ("ARTILL", |p| &p.artillery),
            ],
        ),
        ("DIRT", &[("SAT", |p| &p.saturation), ("CLIP", |p| &p.clipper)]),
        (
            "SPACE",
            &[
                ("ROOM", |p| &p.room_amount),
                ("SIZE", |p| &p.room_size),
                ("OVHD", |p| &p.overheads),
                ("BLEED", |p| &p.bleed),
                ("BUZZ", |p| &p.snare_buzz),
            ],
        ),
        ("OUT", &[("MASTER", |p| &p.master_gain)]),
    ]
}

fn default_size() -> (u32, u32) {
    (WINDOW_WIDTH, WINDOW_HEIGHT)
}

pub(crate) fn default_state() -> Arc<ViziaState> {
    ViziaState::new(default_size)
}

pub(crate) fn create(
    params: Arc<SackParams>,
    playhead: Arc<AtomicI8>,
    editor_state: Arc<ViziaState>,
) -> Option<Box<dyn Editor>> {
    create_vizia_editor(editor_state.clone(), ViziaTheming::Custom, move |cx, _| {
        fonts::register(cx);

        if let Err(err) = cx.add_stylesheet(include_style!("src/editor/theme.css")) {
            nih_error!("Failed to load stylesheet: {err:?}")
        }

        // This closure runs each time the window opens, at the scale stored then.
        let open_scale = editor_state.user_scale_factor();
        Data {
            params: params.clone(),
            playhead: playhead.clone(),
            editor_state: editor_state.clone(),
        }
        .build(cx);

        VStack::new(cx, |cx| {
            // First, so everything else is drawn over the metal.
            Panel::new(cx);
            header(cx, open_scale);
            accent_row(cx);
            for (voice, row) in voice_rows().into_iter().enumerate() {
                voice_row(cx, voice, row);
            }
            global_rack(cx);
        })
        .id("root");
    })
}

fn header(cx: &mut Context, open_scale: f64) {
    HStack::new(cx, |cx| {
        WornLabel::glowing(cx, "SACK THE DRUMMER").id("title");
        HStack::new(cx, |cx| {
            WornLabel::new(cx, "PATTERN").class("caption");
            for (pattern, name) in PATTERN_NAMES.into_iter().enumerate() {
                // The keys' wear is drawn from a row of its own, after the accents.
                StepPad::with_label(cx, NUM_VOICES + 1, pattern, name)
                    .class("pattern-button")
                    .class(["pattern-a", "pattern-b", "pattern-c", "pattern-d"][pattern])
                    .toggle_class("active", is_active_pattern(pattern))
                    .on_press_down(move |cx| cx.emit(GridEvent::SelectPattern(pattern)));
            }
        })
        .id("pattern-selector");
        scale_selector(cx, open_scale);
        Label::new(
            cx,
            playhead().map(|&step| match step {
                step if step >= 0 => format!("PLAY {:02}/{NUM_STEPS}", step + 1),
                _ => String::from("STOP"),
            }),
        )
        .id("transport");
    })
    .id("header");
}

/// The GUI scale keys. The stored scale is lit; while it differs from the scale the window is
/// open at, a note says the window must be reopened.
fn scale_selector(cx: &mut Context, open_scale: f64) {
    HStack::new(cx, |cx| {
        WornLabel::new(cx, "SCALE").class("caption");
        for (scale, name) in SCALES {
            Label::new(cx, name)
                .class("scale-key")
                .toggle_class("selected", stored_scale().map(move |&s| s == scale))
                .on_press_down(move |cx| cx.emit(GridEvent::SelectScale(scale)));
        }
        Label::new(cx, "REOPEN")
            .id("scale-reopen")
            .toggle_class("pending", stored_scale().map(move |&s| s != open_scale));
    })
    .id("scale-selector");
}

fn accent_row(cx: &mut Context) {
    HStack::new(cx, |cx| {
        WornLabel::new(cx, "ACCENT").class("voice-name");
        VStack::new(cx, |cx| {
            // Beat ruler: the beat number on its first 16th, dots on the others.
            HStack::new(cx, |cx| {
                for step in 0..NUM_STEPS {
                    let mark = match step % 4 {
                        0 => (step / 4 + 1).to_string(),
                        _ => String::from("·"),
                    };
                    step_cell(Label::new(cx, &mark), step).class("ruler-mark");
                }
            })
            .class("ruler");
            HStack::new(cx, |cx| {
                for step in 0..NUM_STEPS {
                    step_cell(StepPad::new(cx, NUM_VOICES, step), step)
                        .class("accent")
                        .toggle_class("on", is_accent(step))
                        .on_press_down(move |cx| cx.emit(GridEvent::ToggleAccent(step)));
                }
            })
            .class("accent-steps");
        })
        .class("grid");
    })
    .class("accent-row");
}

/// The step grid of one voice: hit = lit pad, choke = dimmer red pad with a scribbled cross,
/// roll = lit pad with a scribbled double bar (shapes, not only colours).
fn step_grid(cx: &mut Context, voice: usize) {
    HStack::new(cx, |cx| {
        for step in 0..NUM_STEPS {
            let state = step_state(voice, step);
            let mark = state.map(|step| match step {
                Step::Choke => Mark::Cross,
                Step::Roll => Mark::Bars,
                Step::Off | Step::Hit => Mark::None,
            });
            step_cell(StepPad::with_mark(cx, voice, step, mark), step)
                .class("step")
                .toggle_class("hit", state.map(|&s| s == Step::Hit))
                .toggle_class("choke", state.map(|&s| s == Step::Choke))
                .toggle_class("roll", state.map(|&s| s == Step::Roll))
                .on_press_down(move |cx| cx.emit(GridEvent::CycleStep { voice, step }));
        }
    })
    .class("grid");
}

/// Styling shared by every cell of a step column: its subdivision colour, the gap before each
/// beat, and the playhead.
fn step_cell<V: View>(handle: Handle<'_, V>, step: usize) -> Handle<'_, V> {
    handle
        .class("cell")
        .toggle_class("beat-start", step.is_multiple_of(4) && step > 0)
        .class(match step % 4 {
            0 => "quarter",
            2 => "eighth",
            _ => "sixteenth",
        })
        .toggle_class("playing", playhead().map(move |&p| p == step as i8))
}

fn voice_row(cx: &mut Context, voice: usize, row: VoiceRow) {
    HStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            VoiceSwitch::new(cx, row.label, Data::params, row.mute);
            FxToggle::new(cx, Data::params, row.fx_on_out);
        })
        .class("voice-name");

        step_grid(cx, voice);

        HStack::new(cx, |cx| {
            for knob in row.knobs {
                match knob {
                    Some((label, map)) => {
                        Knob::new(cx, Data::params, map, label);
                    }
                    // Decorative artefact slot (rusted screw, sticker...), from G7.
                    None => {
                        Element::new(cx).class("artefact-slot");
                    }
                }
            }
        })
        .class("knobs");

        Fader::new(cx, Data::params, row.level);
    })
    .class("voice-row");
}

/// The effect groups zigzag (one column per knob, every other knob lower); OUT has the
/// biggest knob, centred in the space left on the right.
fn global_rack(cx: &mut Context) {
    let [groups @ .., (out_name, out_knobs)] = rack_groups();
    HStack::new(cx, |cx| {
        for (name, knobs) in groups {
            VStack::new(cx, |cx| {
                WornLabel::glowing(cx, name).class("caption");
                HStack::new(cx, |cx| {
                    for (i, &(label, map)) in knobs.iter().enumerate() {
                        Knob::new(cx, Data::params, map, label)
                            .class("large")
                            .toggle_class("zag", i % 2 == 1);
                    }
                })
                .class("rack-knobs");
            })
            .class("rack-group");
        }
        VStack::new(cx, |cx| {
            WornLabel::glowing(cx, out_name).class("caption");
            for &(label, map) in out_knobs {
                Knob::new(cx, Data::params, map, label).class("master");
            }
        })
        .class("rack-group")
        .id("out");
    })
    .id("rack");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_parameter_has_exactly_one_widget() {
        let params = Arc::new(SackParams::default());
        let mut bound = Vec::new();
        for row in voice_rows() {
            bound.push((row.fx_on_out)(&params).as_ptr());
            bound.push((row.mute)(&params).as_ptr());
            bound.push((row.level)(&params).as_ptr());
            bound.extend(row.knobs.iter().flatten().map(|(_, map)| map(&params).as_ptr()));
        }
        for (_, knobs) in rack_groups() {
            bound.extend(knobs.iter().map(|(_, map)| map(&params).as_ptr()));
        }

        let unique: HashSet<_> = bound.iter().collect();
        assert_eq!(unique.len(), bound.len(), "a parameter has two widgets");
        let all: HashSet<_> = params.param_map().into_iter().map(|(_, ptr, _)| ptr).collect();
        assert_eq!(unique.len(), 64);
        assert_eq!(unique, all.iter().collect(), "a parameter has no widget");
    }

    #[test]
    fn a_stored_scale_sizes_the_next_window() {
        let state = default_state();
        assert_eq!(state.scaled_logical_size(), (WINDOW_WIDTH, WINDOW_HEIGHT));
        for (scale, _) in SCALES {
            store_scale(&state, scale);
            assert_eq!(state.user_scale_factor(), scale);
        }
        store_scale(&state, 0.75);
        assert_eq!(state.scaled_logical_size(), (840, 510));
    }
}
