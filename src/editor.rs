//! The Vizia editor. Layout and design choices are documented in `GUI_DESIGN.md`.
//!
//! The editor only holds `Arc`s to state shared with the audio thread (parameters, then the
//! pattern bank and the playhead), all of it atomic, so the GUI never blocks `process()`.
//! Parameter widgets never write the parameters themselves: they emit `ParamEvent`s, which
//! nih-plug forwards to the host as begin / set / end gestures (so drags record automation).

use nih_plug::prelude::*;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::*;
use nih_plug_vizia::{assets, create_vizia_editor, ViziaState, ViziaTheming};
use std::sync::Arc;

use crate::params::SackParams;
use crate::sequencer::PATTERN_NAMES;
use crate::NUM_VOICES;

/// Window size in logical pixels, before the user scale factor (75 % to 150 %).
pub const WINDOW_WIDTH: u32 = 1120;
pub const WINDOW_HEIGHT: u32 = 680;

#[derive(Lens)]
struct Data {
    params: Arc<SackParams>,
}

impl Model for Data {}

/// Selects one parameter in the shared params. Plain function pointers are `Copy + 'static`,
/// as the param widgets require, and let one row builder serve the 8 different voice structs.
type FloatMap = fn(&Arc<SackParams>) -> &FloatParam;
type BoolMap = fn(&Arc<SackParams>) -> &BoolParam;

/// A knob: its short panel label and its parameter.
type Knob = (&'static str, FloatMap);

/// One voice row, in output-bus order.
struct VoiceRow {
    label: &'static str,
    fx_on_out: BoolMap,
    /// Up to 4 knobs; the 4th slot holds Grab or a decorative artefact.
    knobs: [Option<Knob>; 4],
    level: FloatMap,
}

fn voice_rows() -> [VoiceRow; NUM_VOICES] {
    [
        VoiceRow {
            label: "KICK",
            fx_on_out: |p| &p.kick.fx_on_out,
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
fn rack_groups() -> [(&'static str, &'static [Knob]); 5] {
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

pub(crate) fn default_state() -> Arc<ViziaState> {
    ViziaState::new(|| (WINDOW_WIDTH, WINDOW_HEIGHT))
}

pub(crate) fn create(
    params: Arc<SackParams>,
    editor_state: Arc<ViziaState>,
) -> Option<Box<dyn Editor>> {
    create_vizia_editor(editor_state, ViziaTheming::Custom, move |cx, _| {
        assets::register_noto_sans_light(cx);

        if let Err(err) = cx.add_stylesheet(include_style!("src/editor/theme.css")) {
            nih_error!("Failed to load stylesheet: {err:?}")
        }

        Data {
            params: params.clone(),
        }
        .build(cx);

        VStack::new(cx, |cx| {
            header(cx);
            accent_row(cx);
            for row in voice_rows() {
                voice_row(cx, row);
            }
            global_rack(cx);
        })
        .id("root");
    })
}

fn header(cx: &mut Context) {
    HStack::new(cx, |cx| {
        Label::new(cx, "SACK THE DRUMMER").id("title");
        // Pattern selector and transport readout: placeholders until G2.
        HStack::new(cx, |cx| {
            Label::new(cx, "PATTERN").class("caption");
            for name in PATTERN_NAMES {
                Label::new(cx, name).class("placeholder").class("pattern-button");
            }
        })
        .id("pattern-selector");
        Label::new(cx, "PLAY --/16").class("placeholder").id("transport");
    })
    .id("header");
}

fn accent_row(cx: &mut Context) {
    HStack::new(cx, |cx| {
        Label::new(cx, "ACCENT").class("voice-name");
        // Beat ruler + accent toggles: placeholder until G2.
        Label::new(cx, "ACCENTS (G2)")
            .class("placeholder")
            .class("grid");
    })
    .class("accent-row");
}

fn voice_row(cx: &mut Context, row: VoiceRow) {
    HStack::new(cx, |cx| {
        HStack::new(cx, |cx| {
            Label::new(cx, row.label).class("voice-label");
            ParamButton::new(cx, Data::params, row.fx_on_out)
                .with_label("FX")
                .class("fx-toggle");
        })
        .class("voice-name");

        // Step grid: placeholder until G2.
        Label::new(cx, "16-STEP GRID (G2)")
            .class("placeholder")
            .class("grid");

        HStack::new(cx, |cx| {
            for knob in row.knobs {
                match knob {
                    Some((label, map)) => knob_cell(cx, label, map),
                    // Decorative artefact slot (rusted screw, sticker...), from G7.
                    None => {
                        Element::new(cx).class("artefact-slot");
                    }
                }
            }
        })
        .class("knobs");

        ParamSlider::new(cx, Data::params, row.level)
            .set_style(ParamSliderStyle::FromLeft)
            .class("level-fader");
    })
    .class("voice-row");
}

/// Stand-in for the custom knob of G3: a small caption over a compact slider.
fn knob_cell(cx: &mut Context, label: &'static str, map: FloatMap) {
    VStack::new(cx, |cx| {
        Label::new(cx, label).class("knob-label");
        ParamSlider::new(cx, Data::params, map).class("knob");
    })
    .class("knob-cell");
}

fn global_rack(cx: &mut Context) {
    HStack::new(cx, |cx| {
        for (name, knobs) in rack_groups() {
            VStack::new(cx, |cx| {
                Label::new(cx, name).class("caption");
                HStack::new(cx, |cx| {
                    for &(label, map) in knobs {
                        knob_cell(cx, label, map);
                    }
                })
                .class("rack-knobs");
            })
            .class("rack-group");
        }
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
            bound.push((row.level)(&params).as_ptr());
            bound.extend(row.knobs.iter().flatten().map(|(_, map)| map(&params).as_ptr()));
        }
        for (_, knobs) in rack_groups() {
            bound.extend(knobs.iter().map(|(_, map)| map(&params).as_ptr()));
        }

        let unique: HashSet<_> = bound.iter().collect();
        assert_eq!(unique.len(), bound.len(), "a parameter has two widgets");
        let all: HashSet<_> = params.param_map().into_iter().map(|(_, ptr, _)| ptr).collect();
        assert_eq!(unique.len(), 56);
        assert_eq!(unique, all.iter().collect(), "a parameter has no widget");
    }
}
