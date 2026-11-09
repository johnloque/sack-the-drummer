//! A step pad seen from above: a worn rubber key sitting in a well of the panel, with an LED
//! under it. Each pad is cut and worn its own way (offset, uneven corners, a slight twist,
//! dust, scratches, finger grease, sometimes a fingerprint), and the pads on the beat, struck
//! the most, are the most polished and the least dusty. The pattern keys A-D are the same
//! keys, with their letter printed on.
//!
//! Lit, the LED shines through the translucent rubber: its colour is mixed into the rubber's
//! rather than painted over it, brightest in a hot spot. Chokes and rolls are scribbled on the
//! key in marker. The hover and playhead frames glow like the knobs' and faders' LEDs.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use std::f32::consts::PI;

use super::glow;
use super::wear::Wear;
use super::worn::WornLabel;

/// Radius of the well's corners, in logical pixels.
const WELL_RADIUS: f32 = 3.0;
/// Gap between the well's edge and the key, in logical pixels.
const INSET: f32 = 2.5;
/// How much of the LED's colour reaches the whole face, and the hot spot on top of it.
const DIFFUSE: f32 = 0.65;
const HOT_SPOT: f32 = 0.4;
/// How far a frame's halo reaches past the well, in logical pixels: half the gap between two
/// pads, so a neighbour drawn later never cuts one side of it.
const HALO_REACH: f32 = 2.0;

/// Its colours come from the stylesheet (`step-pad`): `background-color` for the rubber,
/// `caret-color` for the LED (its alpha is the brightness, transparent when off),
/// `selection-color` for dust and scratches, `border-color` for the frame, `outline-color` for
/// its halo (transparent when idle).
pub struct StepPad {
    seed: u32,
    /// How often the pad gets struck, from 0 (16ths) to 1 (on the beat).
    usage: f32,
}

impl StepPad {
    /// The pad of a step in a row of the grid (voices, then the accents).
    pub fn new(cx: &mut Context, row: usize, step: usize) -> Handle<'_, Self> {
        Self::pad(row, step).build(cx, |_| {})
    }

    /// The same, with the step's mark scribbled on it.
    pub fn with_mark(
        cx: &mut Context,
        row: usize,
        step: usize,
        mark: impl Lens<Target = Mark>,
    ) -> Handle<'_, Self> {
        let pad = Self::pad(row, step);
        let seed = pad.seed;
        pad.build(cx, move |cx| {
            Binding::new(cx, mark, move |cx, mark| {
                Scribble { mark: mark.get(cx), seed }
                    .build(cx, |_| {})
                    .position_type(PositionType::SelfDirected)
                    .width(Percentage(100.0))
                    .height(Percentage(100.0))
                    .hoverable(false);
            });
        })
    }

    /// The same, with a label printed on it.
    pub fn with_label<'a>(
        cx: &'a mut Context,
        row: usize,
        step: usize,
        text: &'static str,
    ) -> Handle<'a, Self> {
        Self::pad(row, step).build(cx, move |cx| {
            WornLabel::new(cx, text).hoverable(false);
        })
    }

    fn pad(row: usize, step: usize) -> Self {
        let usage = match step % 4 {
            0 => 1.0,
            2 => 0.6,
            _ => 0.25,
        };
        let seed = ((row as u32) << 8 | step as u32) ^ 0x57E9_9AD0;
        Self { seed, usage }
    }
}

/// The key's outline: a rectangle with four different corners.
#[derive(Clone, Copy)]
struct Key {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radii: [f32; 4],
}

impl Key {
    fn path(&self, dy: f32) -> vg::Path {
        let [tl, tr, br, bl] = self.radii;
        let mut path = vg::Path::new();
        path.rounded_rect_varying(self.x, self.y + dy, self.w, self.h, tl, tr, br, bl);
        path
    }

    fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

fn rgba(color: vg::Color, alpha: f32) -> vg::Color {
    vg::Color::rgbaf(color.r, color.g, color.b, alpha)
}

/// `color` moved towards `target` by `amount`, keeping its alpha.
fn mix(color: vg::Color, target: vg::Color, amount: f32) -> vg::Color {
    let lerp = |a: f32, b: f32| a + (b - a) * amount;
    let (r, g, b) = (lerp(color.r, target.r), lerp(color.g, target.g), lerp(color.b, target.b));
    vg::Color::rgbaf(r, g, b, color.a)
}

impl View for StepPad {
    fn element(&self) -> Option<&'static str> {
        Some("step-pad")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }

        // Bounds are in physical pixels; the wear is drawn in logical pixels times `scale`.
        let scale = cx.scale_factor();
        let rubber: vg::Color = cx.background_color().into();
        let led: vg::Color = cx.caret_color().into();
        let dust: vg::Color = cx.selection_color().into();
        let frame: vg::Color = cx.border_color().into();
        let frame_width = cx.border_width();
        let halo: vg::Color = cx.outline_color().into();
        let black = vg::Color::rgbaf(0.0, 0.0, 0.0, 1.0);
        let white = vg::Color::rgbaf(1.0, 1.0, 1.0, 1.0);
        // Brightness of the LED.
        let light = led.a;

        // The well, sunk into the panel.
        let well_radius = WELL_RADIUS * scale;
        let mut well = vg::Path::new();
        well.rounded_rect(bounds.x, bounds.y, bounds.w, bounds.h, well_radius);
        canvas.fill_path(&well, &vg::Paint::color(mix(rubber, black, 0.65)));

        // The key: off centre, uneven corners, a slight twist.
        let mut cut = Wear::new(self.seed);
        let inset = INSET * scale;
        let (w, h) = (
            bounds.w - 2.0 * inset + cut.signed() * 0.5 * scale,
            bounds.h - 2.0 * inset + cut.signed() * 0.5 * scale,
        );
        let max_radius = w.min(h) / 2.0;
        let mut radius = || (cut.range(2.5, 5.0) * scale).min(max_radius);
        let radii = [radius(), radius(), radius(), radius()];
        let key = Key {
            x: bounds.x + (bounds.w - w) / 2.0 + cut.signed() * 0.5 * scale,
            y: bounds.y + (bounds.h - h) / 2.0 + cut.signed() * 0.5 * scale,
            w,
            h,
            radii,
        };
        let twist = cut.signed() * 0.012;
        let (cx_key, cy_key) = key.center();
        let path = key.path(0.0);

        canvas.save();
        canvas.intersect_scissor(bounds.x, bounds.y, bounds.w, bounds.h);
        canvas.translate(cx_key, cy_key);
        canvas.rotate(twist);
        canvas.translate(-cx_key, -cy_key);

        // Contact shadow, then the face: lit from above, the rubber's sides falling away.
        canvas.fill_path(&key.path(1.2 * scale), &vg::Paint::color(rgba(black, 0.55)));
        canvas.fill_path(
            &path,
            &vg::Paint::linear_gradient(
                key.x,
                key.y,
                key.x,
                key.y + key.h,
                mix(rubber, white, 0.06),
                mix(rubber, black, 0.2),
            ),
        );

        // The LED under the rubber: diffused over the whole face, a hot spot slightly off centre.
        if light > 0.0 {
            canvas.fill_path(&path, &vg::Paint::color(rgba(led, DIFFUSE * light)));
            let (x, y) = (
                cx_key + cut.signed() * 0.1 * key.w,
                cy_key + cut.signed() * 0.1 * key.h,
            );
            let reach = 0.6 * key.w.max(key.h);
            canvas.fill_path(
                &path,
                &vg::Paint::radial_gradient(
                    x,
                    y,
                    0.0,
                    reach,
                    rgba(led, HOT_SPOT * light),
                    rgba(led, 0.0),
                ),
            );
        }

        let mut wear = Wear::new(self.seed ^ 0xD057);

        // Finger grease: a glossy patch a little below the centre, where the fingers land.
        let (x, y) = (
            cx_key + wear.signed() * 0.15 * key.w,
            cy_key + wear.range(0.0, 0.2) * key.h,
        );
        let reach = wear.range(0.3, 0.45) * key.w;
        canvas.fill_path(
            &path,
            &vg::Paint::radial_gradient(
                x,
                y,
                0.0,
                reach,
                rgba(white, 0.03 + 0.07 * self.usage),
                rgba(white, 0.0),
            ),
        );

        // The rounded edge: dark all around, with a thin highlight along the top.
        let edge = 1.5 * scale;
        canvas.fill_path(
            &path,
            &vg::Paint::box_gradient(
                key.x + edge,
                key.y + edge,
                key.w - 2.0 * edge,
                key.h - 2.0 * edge,
                key.radii[0].max(key.radii[1]),
                3.5 * scale,
                rgba(black, 0.0),
                rgba(black, 0.38 - 0.12 * light),
            ),
        );
        let mut rim = vg::Path::new();
        rim.move_to(key.x + key.radii[0], key.y + 0.8 * scale);
        rim.line_to(key.x + key.w - key.radii[1], key.y + 0.8 * scale);
        let mut paint = vg::Paint::color(rgba(white, 0.1));
        paint.set_line_width(0.8 * scale);
        canvas.stroke_path(&rim, &paint);

        // A fingerprint now and then: broken ridges around a slanted oval.
        if wear.next() < 0.2 + 0.35 * self.usage {
            let (x, y) = (
                key.x + wear.range(0.25, 0.75) * key.w,
                key.y + wear.range(0.3, 0.8) * key.h,
            );
            let squash = wear.range(0.65, 0.85);
            let slant = wear.signed() * PI / 4.0;
            let (sin, cos) = slant.sin_cos();
            let ridges = 5 + (wear.next() * 3.0) as usize;
            let mut print = vg::Path::new();
            for ridge in 0..ridges {
                let r = (1.2 + 0.85 * ridge as f32) * scale;
                let from = wear.next() * 2.0 * PI;
                let span = wear.range(0.9, 1.8) * PI;
                let mut drawing = false;
                for i in 0..=12 {
                    let a = from + span * i as f32 / 12.0;
                    let (u, v) = (a.cos() * r, a.sin() * r * squash);
                    let (px, py) = (x + u * cos - v * sin, y + u * sin + v * cos);
                    let skip = wear.next() < 0.15;
                    if drawing && !skip {
                        print.line_to(px, py);
                    } else {
                        print.move_to(px, py);
                    }
                    drawing = !skip;
                }
            }
            canvas.save();
            canvas.intersect_scissor(key.x, key.y, key.w, key.h);
            let mut paint = vg::Paint::color(rgba(dust, 0.1 + 0.06 * light));
            paint.set_line_width(0.45 * scale);
            canvas.stroke_path(&print, &paint);
            canvas.restore();
        }

        // Scratches across the face, more on the pads struck the most.
        let mut scratches = vg::Path::new();
        let count = 1 + (wear.next() * (1.0 + 2.5 * self.usage)) as usize;
        for _ in 0..count {
            let (x, y) = (
                key.x + wear.range(0.15, 0.85) * key.w,
                key.y + wear.range(0.15, 0.85) * key.h,
            );
            let length = wear.range(3.0, 9.0) * scale;
            let angle = wear.next() * PI;
            scratches.move_to(x, y);
            scratches.line_to(x + angle.cos() * length, y + angle.sin() * length);
        }
        let mut paint = vg::Paint::color(rgba(dust, wear.range(0.15, 0.3)));
        paint.set_line_width(0.5 * scale);
        canvas.stroke_path(&scratches, &paint);

        // Dust, more on the pads left alone: mostly packed in the gap around the key, some on
        // the face. Now and then a fibre lies across a corner.
        let mut specks = vg::Path::new();
        let count = 4 + (wear.next() * 12.0 * (1.0 - self.usage) + 3.0) as usize;
        for _ in 0..count {
            let (x, y) = if wear.next() < 0.7 {
                // A point of the key's edge, pushed out into the gap.
                let along = wear.next() * 2.0 * (key.w + key.h);
                let out = wear.range(0.0, 1.8) * scale;
                match along {
                    t if t < key.w => (key.x + t, key.y - out),
                    t if t < key.w + key.h => (key.x + key.w + out, key.y + t - key.w),
                    t if t < 2.0 * key.w + key.h => {
                        (key.x + t - key.w - key.h, key.y + key.h + out)
                    }
                    t => (key.x - out, key.y + t - 2.0 * key.w - key.h),
                }
            } else {
                (key.x + wear.next() * key.w, key.y + wear.next() * key.h)
            };
            specks.circle(x, y, wear.range(0.25, 0.6) * scale);
        }
        canvas.fill_path(&specks, &vg::Paint::color(rgba(dust, 0.4)));
        if wear.next() < 0.12 {
            let corner_x = if wear.next() < 0.5 { key.x } else { key.x + key.w };
            let corner_y = if wear.next() < 0.5 { key.y } else { key.y + key.h };
            let mut fibre = vg::Path::new();
            fibre.move_to(corner_x + wear.signed() * 6.0 * scale, corner_y);
            fibre.quad_to(
                corner_x + wear.signed() * 3.0 * scale,
                corner_y + wear.signed() * 3.0 * scale,
                corner_x,
                corner_y + wear.signed() * 6.0 * scale,
            );
            let mut paint = vg::Paint::color(rgba(dust, 0.35));
            paint.set_line_width(0.4 * scale);
            canvas.stroke_path(&fibre, &paint);
        }

        canvas.restore();

        // The frame stays crisp over its halo. (No text: vizia would draw its caret in the
        // LED's `caret-color`.)
        if frame_width > 0.0 && frame.a > 0.0 {
            let mut path = vg::Path::new();
            let half = frame_width / 2.0;
            path.rounded_rect(
                bounds.x + half,
                bounds.y + half,
                bounds.w - frame_width,
                bounds.h - frame_width,
                well_radius,
            );
            if halo.a > 0.0 {
                let reach = HALO_REACH * scale;
                canvas.save();
                canvas.intersect_scissor(
                    bounds.x - reach,
                    bounds.y - reach,
                    bounds.w + 2.0 * reach,
                    bounds.h + 2.0 * reach,
                );
                glow::stroke(canvas, &path, halo, frame_width.max(2.0 * scale));
                canvas.restore();
            }
            let mut paint = vg::Paint::color(frame);
            paint.set_line_width(frame_width);
            canvas.stroke_path(&path, &paint);
        }
    }
}

/// What is scribbled on a step pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub enum Mark {
    None,
    /// A choke: a cross.
    Cross,
    /// A roll: a double bar.
    Bars,
}

/// A mark scribbled on the key in marker, in the pad's `color`, a little off centre and
/// different on every pad: wobbly, slightly bent strokes, the ink bleeding into the rubber,
/// heavier where the felt lands and thinner where it lifts off.
struct Scribble {
    mark: Mark,
    seed: u32,
}

impl View for Scribble {
    fn element(&self) -> Option<&'static str> {
        Some("step-mark")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if self.mark == Mark::None || bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }
        let scale = cx.scale_factor();
        let ink: vg::Color = cx.font_color().into();
        let mut hand = Wear::new(self.seed ^ 0x3A4C);
        let (x, y) = bounds.center();
        let x = x + hand.signed() * 1.2 * scale;
        let y = y + hand.signed() * 1.2 * scale;
        // Logical offsets from the mark's centre to physical points.
        let at = |dx: f32, dy: f32| (x + dx * scale, y + dy * scale);

        match self.mark {
            Mark::Cross => {
                let (from, to) = (
                    at(-hand.range(4.5, 6.5), -hand.range(5.0, 7.0)),
                    at(hand.range(4.5, 6.5), hand.range(5.0, 7.0)),
                );
                marker(canvas, &mut hand, from, to, ink, scale);
                let (from, to) = (
                    at(hand.range(4.5, 6.5), -hand.range(5.0, 7.0)),
                    at(-hand.range(4.5, 6.5), hand.range(5.0, 7.0)),
                );
                marker(canvas, &mut hand, from, to, ink, scale);
            }
            Mark::Bars => {
                for side in [-1.0, 1.0] {
                    let bar = side * hand.range(2.5, 3.3);
                    let lean = hand.signed() * 1.2;
                    let (from, to) = (
                        at(bar - lean, -hand.range(5.5, 7.5)),
                        at(bar + lean, hand.range(5.5, 7.5)),
                    );
                    marker(canvas, &mut hand, from, to, ink, scale);
                }
            }
            Mark::None => {}
        }
    }
}

/// One marker stroke from `from` to `to` (physical pixels).
fn marker(
    canvas: &mut Canvas,
    hand: &mut Wear,
    from: (f32, f32),
    to: (f32, f32),
    ink: vg::Color,
    scale: f32,
) {
    const POINTS: usize = 10;
    let width = hand.range(2.0, 2.6) * scale;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = (dx * dx + dy * dy).sqrt().max(1.0);
    // Unit normal, to bend and shake the stroke across its direction.
    let (nx, ny) = (-dy / length, dx / length);
    let bend = hand.signed() * 1.8 * scale;
    let control = (from.0 + dx / 2.0 + nx * bend, from.1 + dy / 2.0 + ny * bend);

    // Samples of the quadratic Bézier, the inner ones shaken a little.
    let mut points = [(0.0, 0.0); POINTS + 1];
    for (i, point) in points.iter_mut().enumerate() {
        let t = i as f32 / POINTS as f32;
        let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
        let shake = if i == 0 || i == POINTS { 0.0 } else { hand.signed() * 0.25 * scale };
        *point = (
            a * from.0 + b * control.0 + c * to.0 + nx * shake,
            a * from.1 + b * control.1 + c * to.1 + ny * shake,
        );
    }
    let polyline = |range: &[(f32, f32)]| {
        let mut path = vg::Path::new();
        path.move_to(range[0].0, range[0].1);
        for &(x, y) in &range[1..] {
            path.line_to(x, y);
        }
        path
    };
    let stroke = |canvas: &mut Canvas, path: &vg::Path, alpha: f32, width: f32| {
        let mut paint = vg::Paint::color(rgba(ink, ink.a * alpha));
        paint.set_line_width(width);
        paint.set_line_cap(vg::LineCap::Round);
        paint.set_line_join(vg::LineJoin::Round);
        canvas.stroke_path(path, &paint);
    };

    let whole = polyline(&points);
    // The ink bleeding into the rubber, then the stroke, thinning out as the felt lifts off.
    stroke(canvas, &whole, 0.25, width * 1.7);
    stroke(canvas, &polyline(&points[..=POINTS - 2]), 0.9, width);
    stroke(canvas, &polyline(&points[POINTS - 3..]), 0.9, width * 0.6);
    // A blot where the felt lands.
    let mut blot = vg::Path::new();
    blot.circle(from.0, from.1, width * 0.62);
    canvas.fill_path(&blot, &vg::Paint::color(rgba(ink, ink.a * 0.9)));
}
