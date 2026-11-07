//! The Vizia editor. Layout and design choices are documented in `GUI_DESIGN.md`.
//!
//! The editor only holds `Arc`s to state shared with the audio thread (parameters, then the
//! pattern bank and the playhead), all of it atomic, so the GUI never blocks `process()`.

use nih_plug::prelude::Editor;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::{assets, create_vizia_editor, ViziaState, ViziaTheming};
use std::sync::Arc;

use crate::params::SackParams;

/// Window size in logical pixels, before the user scale factor (75 % to 150 %).
pub const WINDOW_WIDTH: u32 = 1120;
pub const WINDOW_HEIGHT: u32 = 680;

#[derive(Lens)]
struct Data {
    // Bound to the widgets from G1 on.
    #[allow(dead_code)]
    params: Arc<SackParams>,
}

impl Model for Data {}

pub(crate) fn default_state() -> Arc<ViziaState> {
    ViziaState::new(|| (WINDOW_WIDTH, WINDOW_HEIGHT))
}

pub(crate) fn create(
    params: Arc<SackParams>,
    editor_state: Arc<ViziaState>,
) -> Option<Box<dyn Editor>> {
    create_vizia_editor(editor_state, ViziaTheming::Custom, move |cx, _| {
        assets::register_noto_sans_light(cx);

        Data {
            params: params.clone(),
        }
        .build(cx);

        // G0 placeholder: an empty dark panel, replaced by the real zoning in G1.
        VStack::new(cx, |cx| {
            Label::new(cx, "SACK THE DRUMMER")
                .font_size(28.0)
                .color(Color::rgb(0xff, 0x6a, 0x1a));
        })
        .background_color(Color::rgb(0x16, 0x15, 0x14))
        .child_space(Stretch(1.0));
    })
}
