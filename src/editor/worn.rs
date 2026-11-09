//! Worn print: a label drawn like screen-printed ink on a used panel, so the text never looks
//! typeset. The ink bleeds a little (faint copies around the print, a cheap blur), then the
//! panel shows through specks, a worn-off patch and a scratch or two, drawn on top in the
//! panel colour (`outline-color` in the stylesheet; `caret-color` stays transparent, or vizia
//! draws a text caret in it). The wear is seeded with the text, so each label keeps its own
//! damage at every GUI scale. Value readouts are never worn.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use super::wear::{self, Wear};

/// The ink bleed: one faint copy at each offset, in logical px.
const BLEED: [(f32, f32); 4] = [(0.6, 0.0), (-0.6, 0.0), (0.0, 0.6), (0.0, -0.6)];
const BLEED_ALPHA: f32 = 0.16;
/// One speck per this many logical px² of the label.
const SPECK_AREA: f32 = 30.0;
/// The font size the wear is sized for: bigger print, bigger chips.
const BASE_FONT_SIZE: f32 = 11.0;
/// The LED halo of a glowing label: rings of faint copies around the print, (copies, radius in
/// logical px of an 11 px print, alpha of each copy), outermost first.
const HALO: [(usize, f32, f32); 2] = [(12, 2.2, 0.035), (8, 1.0, 0.07)];

pub struct WornLabel {
    seed: u32,
    /// The label itself, to read its font size when drawing.
    entity: Entity,
    glow: bool,
}

impl WornLabel {
    /// Styled like a vizia `Label` (same element), plus the `worn` class.
    pub fn new<'a>(cx: &'a mut Context, text: &str) -> Handle<'a, Self> {
        Self::build_label(cx, text, false)
    }

    /// A label lit like an LED: its ink colour spills around it as a soft halo.
    pub fn glowing<'a>(cx: &'a mut Context, text: &str) -> Handle<'a, Self> {
        Self::build_label(cx, text, true)
    }

    fn build_label<'a>(cx: &'a mut Context, text: &str, glow: bool) -> Handle<'a, Self> {
        let label = Self { seed: wear::seed(text), entity: Entity::null(), glow };
        let handle = label.build(cx, |_| {});
        let entity = handle.entity();
        handle.modify(|label| label.entity = entity).text(&text.to_owned()).class("worn")
    }
}

impl View for WornLabel {
    fn element(&self) -> Option<&'static str> {
        Some("label")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }
        let scale = cx.scale_factor();
        // Chip sizes, in physical px per logical px of an 11 px print.
        let chip = cx.font_size(self.entity) / BASE_FONT_SIZE;

        // A faint copy of the print, `dx` / `dy` physical px away.
        let copy = |cx: &mut DrawContext, canvas: &mut Canvas, dx: f32, dy: f32| {
            canvas.save();
            canvas.translate(dx, dy);
            cx.draw_text_and_selection(canvas);
            canvas.restore();
        };

        canvas.save();
        if self.glow {
            for (copies, radius, alpha) in HALO {
                canvas.set_global_alpha(alpha);
                for i in 0..copies {
                    let (sin, cos) = (i as f32 / copies as f32 * std::f32::consts::TAU).sin_cos();
                    copy(cx, canvas, cos * radius * chip, sin * radius * chip);
                }
            }
        }
        canvas.set_global_alpha(BLEED_ALPHA);
        for (dx, dy) in BLEED {
            copy(cx, canvas, dx * scale, dy * scale);
        }
        canvas.restore();
        cx.draw_text_and_selection(canvas);

        let panel: vg::Color = cx.outline_color().into();
        let mut wear = Wear::new(self.seed);

        // Specks: small irregular chips, some cutting through a stroke.
        let specks = (bounds.w * bounds.h / (chip * chip) / SPECK_AREA) as usize;
        for _ in 0..specks {
            let (x, y) = (bounds.x + wear.next() * bounds.w, bounds.y + wear.next() * bounds.h);
            let radius = wear.range(0.3, 0.85) * chip;
            let mut path = vg::Path::new();
            path.ellipse(x, y, radius * wear.range(0.8, 1.6), radius);
            let mut color = panel;
            color.a = wear.range(0.6, 1.0);
            canvas.fill_path(&path, &vg::Paint::color(color));
        }

        // A worn-off patch: the ink rubbed thin under a thumb, soft edged.
        let (x, y) = (bounds.x + wear.next() * bounds.w, bounds.y + wear.next() * bounds.h);
        let radius = wear.range(2.5, 5.0) * chip;
        let mut faded = panel;
        faded.a = wear.range(0.25, 0.5);
        let mut clear = panel;
        clear.a = 0.0;
        let mut path = vg::Path::new();
        path.circle(x, y, radius);
        canvas.fill_path(&path, &vg::Paint::radial_gradient(x, y, 0.0, radius, faded, clear));

        // Scratches across the print, slightly off horizontal.
        for _ in 0..1 + (wear.next() * 2.0) as usize {
            let (x, y) = (bounds.x + wear.next() * bounds.w, bounds.y + wear.next() * bounds.h);
            let half = wear.range(0.15, 0.35) * bounds.w;
            let slope = wear.signed() * 0.25;
            let mut path = vg::Path::new();
            path.move_to(x - half, y - half * slope);
            path.line_to(x + half, y + half * slope);
            let mut color = panel;
            color.a = wear.range(0.5, 0.85);
            let mut paint = vg::Paint::color(color);
            paint.set_line_width(wear.range(0.4, 0.7) * chip);
            canvas.stroke_path(&path, &paint);
        }
    }
}
