//! LED halo: light spilling around a lit stroke. A true blur would render each widget to an
//! image first; instead the stroke is laid down wider and fainter underneath, the alpha falling
//! with the distance like the edge of a blur. Drawn before the crisp stroke.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

/// (width as a multiple of the lit stroke's, alpha), widest first.
const LAYERS: [(f32, f32); 2] = [(4.5, 0.07), (2.6, 0.18)];

/// Strokes the halo of `path`, lit in `color` with a stroke `width` physical px wide.
pub fn stroke(canvas: &mut Canvas, path: &vg::Path, color: vg::Color, width: f32) {
    for (spread, alpha) in LAYERS {
        let mut paint = vg::Paint::color(vg::Color::rgbaf(color.r, color.g, color.b, alpha));
        paint.set_line_width(width * spread);
        paint.set_line_cap(vg::LineCap::Round);
        canvas.stroke_path(path, &paint);
    }
}
