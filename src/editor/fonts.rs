//! The embedded typefaces (all SIL Open Font License, see `assets/fonts/OFL-*.txt`), loaded once
//! when the editor opens. The stylesheet picks them by family name.
//!
//! - Saira Stencil One: title and section names, stencilled on the case.
//! - Barlow Condensed (Medium, SemiBold): labels, DIN style, legible down to 75 % scale.
//! - Electrolize: knob captions, in lowercase, a clean techno print like a sci-fi panel.
//! - Rajdhani (SemiBold): knob values, narrow enough for the small knobs.
//! - Share Tech Mono: the fader readout and the transport, like a small LCD.

use nih_plug_vizia::vizia::prelude::*;

pub const LABEL: &str = "Barlow Condensed";

const FONTS: [&[u8]; 6] = [
    include_bytes!("../../assets/fonts/SairaStencilOne-Regular.ttf"),
    include_bytes!("../../assets/fonts/BarlowCondensed-Medium.ttf"),
    include_bytes!("../../assets/fonts/BarlowCondensed-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/ShareTechMono-Regular.ttf"),
    include_bytes!("../../assets/fonts/Electrolize-Regular.ttf"),
    include_bytes!("../../assets/fonts/Rajdhani-SemiBold.ttf"),
];

pub fn register(cx: &mut Context) {
    for font in FONTS {
        cx.add_font_mem(font);
    }
    cx.set_default_font(&[LABEL]);
}
