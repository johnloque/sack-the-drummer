//! Horizontal Level fader bound to a gain parameter, drawn procedurally, with a mark at 0 dB.
//! The rail and the cap are worn (rough edges, scratches, chipped corners), each fader its own
//! way; the cap's centre line stays sharp. The 0 dB mark is hand-made, a chalk stroke or a
//! strip of tape, unique to each fader.
//!
//! Same gestures as the knobs, horizontally: relative drag (the cap stays under the mouse, Shift
//! for fine adjustment), double-click, right-click or Cmd+click to reset. The value is shown
//! above the rail while the fader is hovered or dragged. Every change goes through
//! `ParamWidgetBase`, so the host records automation.

use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::f32::consts::{FRAC_PI_2, PI};

use super::gesture::{self, Drag};
use super::glow;
use super::wear::{self, Wear};

/// Width of the cap, in logical pixels. The cap travels between the ends of the face, so the
/// travel is the face width minus the cap width.
const CAP_WIDTH: f32 = 14.0;
/// Radius of the cap's filed-down corners, in logical pixels.
const CAP_RADIUS: f32 = 4.0;

#[derive(Lens)]
pub struct Fader {
    param_base: ParamWidgetBase,
    drag: Option<Drag>,
    hovered: bool,
    show_value: bool,
}

impl Fader {
    pub fn new<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Copy,
        Params: 'static,
        P: Param<Plain = f32> + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        let param_base = ParamWidgetBase::new(cx, params, params_to_param);
        // A linear gain of 1 is 0 dB.
        let unity = param_base.preview_normalized(1.0);
        let seed = wear::seed(param_base.name());

        Self { param_base, drag: None, hovered: false, show_value: false }.build(
            cx,
            ParamWidgetBase::build_view(params, params_to_param, move |cx, param_data| {
                let value = param_data.make_lens(|param| param.unmodulated_normalized_value());
                let value_text = param_data.make_lens(|param| {
                    param.normalized_value_to_string(param.unmodulated_normalized_value(), true)
                });

                ZStack::new(cx, |cx| {
                    Label::new(cx, value_text).display(Fader::show_value);
                })
                .class("fader-readout")
                .hoverable(false);

                Binding::new(cx, value, move |cx, value| {
                    FaderFace { value: value.get(cx), unity, seed }
                        .build(cx, |_| {})
                        .hoverable(false);
                });
            }),
        )
    }
}

impl View for Fader {
    fn element(&self) -> Option<&'static str> {
        Some("fader")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseEnter => self.hovered = true,
            WindowEvent::MouseLeave => self.hovered = false,
            WindowEvent::MouseDown(MouseButton::Left) if !cx.modifiers().command() => {
                self.drag = Some(Drag::start(
                    cx.mouse().cursorx,
                    self.param_base.unmodulated_normalized_value(),
                    cx.modifiers().shift(),
                ));
                cx.capture();
                cx.set_active(true);
                self.param_base.begin_set_parameter(cx);
                meta.consume();
            }
            WindowEvent::MouseDown(MouseButton::Left)
            | WindowEvent::MouseDoubleClick(MouseButton::Left)
            | WindowEvent::MouseDown(MouseButton::Right) => {
                gesture::reset(&self.param_base, cx);
                meta.consume();
            }
            WindowEvent::MouseMove(x, _) => {
                if let Some(drag) = &mut self.drag {
                    // The full range is the cap's travel: the cap follows the mouse.
                    let travel = cx.physical_to_logical(cx.bounds().w) - CAP_WIDTH;
                    let value = drag.update(cx, *x, cx.modifiers().shift(), travel.max(1.0));
                    self.param_base.set_normalized_value(cx, value);
                }
            }
            WindowEvent::MouseUp(MouseButton::Left) if self.drag.is_some() => {
                self.drag = None;
                cx.release();
                cx.set_active(false);
                self.param_base.end_set_parameter(cx);
                meta.consume();
            }
            _ => {}
        });

        self.show_value = self.hovered || self.drag.is_some();
    }
}

/// The drawn part of a fader. Its colours come from the stylesheet (`fader-face`):
/// `border-color` for the rail, `color` for the fill and the cap's centre line,
/// `outline-color` for a chalk 0 dB mark, `caret-color` for a tape one, `background-color` for
/// the cap, `selection-color` for the bare metal showing through scratches and chips.
struct FaderFace {
    value: f32,
    /// Normalized position of 0 dB.
    unity: f32,
    /// Picks this fader's wear.
    seed: u32,
}

impl View for FaderFace {
    fn element(&self) -> Option<&'static str> {
        Some("fader-face")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }

        // Bounds are in physical pixels; the wear is drawn in logical pixels times `scale`, so
        // it looks the same at every GUI scale.
        let scale = cx.scale_factor();
        let cap_width = CAP_WIDTH * scale;
        let rail_height = 4.0 * scale;
        let left = bounds.x + cap_width / 2.0;
        let travel = (bounds.w - cap_width).max(0.0);
        let center_y = bounds.y + bounds.h / 2.0;
        let position = |normalized: f32| left + normalized * travel;
        let cap_x = position(self.value);

        let rail: vg::Color = cx.border_color().into();
        let accent: vg::Color = cx.font_color().into();
        let chalk: vg::Color = cx.outline_color().into();
        let tape: vg::Color = cx.caret_color().into();
        let cap: vg::Color = cx.background_color().into();
        let metal: vg::Color = cx.selection_color().into();
        let metal_alpha = |alpha: f32| vg::Color::rgbaf(metal.r, metal.g, metal.b, alpha);
        let hairline = |canvas: &mut Canvas, from: (f32, f32), to: (f32, f32), color, width| {
            let mut path = vg::Path::new();
            path.move_to(from.0, from.1);
            path.line_to(to.0, to.1);
            let mut paint = vg::Paint::color(color);
            paint.set_line_width(width);
            canvas.stroke_path(&path, &paint);
        };

        // Rail: rough top and bottom edges, a point every 6 logical px. The fill is the same
        // shape, clipped at the cap.
        let mut edges = Wear::new(self.seed);
        let segments = ((travel / scale) / 6.0).ceil().max(1.0) as usize;
        let edge_x = |i: usize| left + travel * i as f32 / segments as f32;
        let (top, bottom) = (center_y - rail_height / 2.0, center_y + rail_height / 2.0);
        let mut rail_path = vg::Path::new();
        rail_path.move_to(left, top + edges.signed() * 0.6 * scale);
        for i in 1..=segments {
            rail_path.line_to(edge_x(i), top + edges.signed() * 0.6 * scale);
        }
        for i in (0..=segments).rev() {
            rail_path.line_to(edge_x(i), bottom + edges.signed() * 0.6 * scale);
        }
        rail_path.close();
        // The fill is lit like an LED: its halo goes under the rail.
        if cap_x - left > 0.5 {
            let mut lit = vg::Path::new();
            lit.move_to(left, center_y);
            lit.line_to(cap_x, center_y);
            glow::stroke(canvas, &lit, accent, rail_height);
        }
        canvas.fill_path(&rail_path, &vg::Paint::color(rail));
        if cap_x - left > 0.5 {
            canvas.save();
            canvas.intersect_scissor(left, bounds.y, cap_x - left, bounds.h);
            canvas.fill_path(&rail_path, &vg::Paint::color(accent));
            canvas.restore();
        }

        // Scratches across the rail and its paint, slightly slanted.
        let mut scratches = Wear::new(self.seed ^ 0x5CA7);
        for _ in 0..9 {
            let x = left + scratches.next() * travel;
            let y = center_y + scratches.signed() * 1.5 * scale;
            let length = scratches.range(6.0, 20.0) * scale;
            let slant = scratches.signed() * 1.5 * scale;
            let alpha = scratches.range(0.35, 0.75);
            hairline(canvas, (x, y), (x + length, y + slant), metal_alpha(alpha), 0.6 * scale);
        }

        // The 0 dB mark sits over the rail, so it stays readable over the fill.
        let mark = UnityMark::new(self.seed, position(self.unity), center_y, scale);
        mark.draw(canvas, chalk, tape, scale);

        // Cap: polished in the middle where the fingers go, grimy at the edges.
        let (cap_left, cap_top) = (cap_x - cap_width / 2.0, bounds.y + scale);
        let (cap_right, cap_bottom) = (cap_left + cap_width, bounds.y + bounds.h - scale);
        let grime = vg::Color::rgbaf(cap.r * 0.45, cap.g * 0.45, cap.b * 0.45, cap.a);
        let cap_radius = CAP_RADIUS * scale;
        let mut path = vg::Path::new();
        path.rounded_rect(cap_left, cap_top, cap_width, cap_bottom - cap_top, cap_radius);
        canvas.fill_path(
            &path,
            &vg::Paint::box_gradient(
                cap_left + 2.0 * scale,
                cap_top + 2.0 * scale,
                cap_width - 4.0 * scale,
                cap_bottom - cap_top - 4.0 * scale,
                cap_radius,
                4.0 * scale,
                cap,
                grime,
            ),
        );
        let mut paint = vg::Paint::color(rail);
        paint.set_line_width(1.0 * scale);
        canvas.stroke_path(&path, &paint);

        // Chipped corners: a crescent of bare metal hugging part of the rounded corner, on about
        // 3 corners out of 5. Each corner's centre, and where its quarter arc starts (femtovg
        // angles grow clockwise from 3 o'clock).
        let mut chips = Wear::new(self.seed ^ 0xC41B);
        let corners = [
            (cap_left + cap_radius, cap_top + cap_radius, PI),
            (cap_right - cap_radius, cap_top + cap_radius, 1.5 * PI),
            (cap_right - cap_radius, cap_bottom - cap_radius, 0.0),
            (cap_left + cap_radius, cap_bottom - cap_radius, 0.5 * PI),
        ];
        for (x, y, quarter) in corners {
            let chipped = chips.next() < 0.6;
            let from = quarter + chips.range(0.0, 0.3) * FRAC_PI_2;
            let to = quarter + chips.range(0.7, 1.0) * FRAC_PI_2;
            let depth = chips.range(1.2, 2.4) * scale;
            if chipped {
                let middle = (from + to) / 2.0;
                let mut path = vg::Path::new();
                path.arc(x, y, cap_radius, from, to, vg::Solidity::Hole);
                let inner = (cap_radius - depth).max(0.0);
                path.line_to(x + middle.cos() * inner, y + middle.sin() * inner);
                path.close();
                canvas.fill_path(&path, &vg::Paint::color(metal_alpha(0.85)));
            }
        }
        for _ in 0..2 {
            let x = cap_left + chips.range(2.0, CAP_WIDTH - 2.0) * scale;
            let y = cap_top + chips.range(2.0, 8.0) * scale;
            let (dx, dy) = (chips.signed() * 3.0 * scale, chips.range(4.0, 10.0) * scale);
            hairline(canvas, (x, y), (x + dx, y + dy), metal_alpha(0.45), 0.5 * scale);
        }

        // The centre line stays sharp.
        let mut path = vg::Path::new();
        path.move_to(cap_x, bounds.y + 5.0 * scale);
        path.line_to(cap_x, bounds.y + bounds.h - 5.0 * scale);
        let mut paint = vg::Paint::color(accent);
        paint.set_line_width(2.0 * scale);
        canvas.stroke_path(&path, &paint);
    }
}

/// The hand-made 0 dB mark: a band leaning a little off vertical, its two ends cut askew,
/// either chalked on or a strip of tape stuck over the rail. All of it is drawn from the seed.
struct UnityMark {
    seed: u32,
    tape: bool,
    /// Where the band's axis crosses `center_y`.
    x: f32,
    center_y: f32,
    /// Horizontal drift of the axis per pixel up (tan of the lean).
    lean: f32,
    half_height: f32,
    width: f32,
    /// How much lower the right corner of each end sits than the left one.
    top_skew: f32,
    bottom_skew: f32,
}

impl UnityMark {
    /// A chalk stroke 6 times out of 10, otherwise tape (with this salt: tape on Snare, Hi-Hat,
    /// High Tom and Crash). Sizes in logical pixels times `scale`.
    fn new(seed: u32, x: f32, center_y: f32, scale: f32) -> Self {
        let mut wear = Wear::new(seed ^ 0x0DB8);
        let tape = wear.next() < 0.4;
        let lean = wear.signed() * 0.14;
        let center_y = center_y + wear.signed() * 1.5 * scale;
        // Both styles share the size of a light chalk stroke: no mark taller or wider.
        let (half_height, width) = (wear.range(8.0, 8.8), wear.range(3.0, 4.5));
        Self {
            seed,
            tape,
            x,
            center_y,
            lean,
            half_height: half_height * scale,
            width: width * scale,
            top_skew: wear.signed() * 2.0 * scale,
            bottom_skew: wear.signed() * 2.0 * scale,
        }
    }

    /// A point of the band: `across` from -0.5 (left edge) to 0.5 (right edge), `along` from
    /// 0 (top end) to 1 (bottom end). The ends follow their skew, the axis its lean.
    fn point(&self, across: f32, along: f32) -> (f32, f32) {
        let top = self.center_y - self.half_height + across * self.top_skew;
        let bottom = self.center_y + self.half_height + across * self.bottom_skew;
        let y = top + along * (bottom - top);
        (self.x + self.lean * (self.center_y - y) + across * self.width, y)
    }

    fn draw(&self, canvas: &mut Canvas, chalk: vg::Color, tape: vg::Color, scale: f32) {
        let mut wear = Wear::new(self.seed ^ 0xC4A1);
        if self.tape {
            self.draw_tape(canvas, &mut wear, tape, scale);
        } else {
            self.draw_chalk(canvas, &mut wear, chalk, scale);
        }
    }

    /// Dry chalk: a few trembling strands that skip where the metal is rough.
    fn draw_chalk(&self, canvas: &mut Canvas, wear: &mut Wear, color: vg::Color, scale: f32) {
        const STRANDS: usize = 4;
        let length = 2.0 * self.half_height / scale;
        let pieces = (length / 2.0).ceil().max(1.0) as usize;
        for strand in 0..STRANDS {
            let across = (strand as f32 + 0.5) / STRANDS as f32 - 0.5;
            let alpha = wear.range(0.35, 0.7);
            let mut path = vg::Path::new();
            let mut drawing = false;
            for piece in 0..=pieces {
                let (x, y) = self.point(across, piece as f32 / pieces as f32);
                let x = x + wear.signed() * 0.35 * scale;
                let skip = wear.next() < 0.12;
                if drawing && !skip {
                    path.line_to(x, y);
                } else {
                    path.move_to(x, y);
                }
                drawing = !skip;
            }
            let mut paint = vg::Paint::color(vg::Color::rgbaf(color.r, color.g, color.b, alpha));
            paint.set_line_width(self.width / STRANDS as f32 * 1.3);
            canvas.stroke_path(&path, &paint);
        }
    }

    /// Tape: torn zigzag ends, slightly uneven edges, a smear of grime along it.
    fn draw_tape(&self, canvas: &mut Canvas, wear: &mut Wear, color: vg::Color, scale: f32) {
        const TEETH: usize = 4;
        let edge_points = ((2.0 * self.half_height / scale) / 3.0).ceil().max(1.0) as usize;
        let mut path = vg::Path::new();
        let (x, y) = self.point(-0.5, 0.0);
        path.move_to(x, y);
        // Top end, left to right, then the right edge down.
        for tooth in 1..=TEETH {
            let (x, y) = self.point(tooth as f32 / TEETH as f32 - 0.5, 0.0);
            let tear = if tooth < TEETH { wear.signed() * 0.8 * scale } else { 0.0 };
            path.line_to(x, y + tear);
        }
        for i in 1..edge_points {
            let (x, y) = self.point(0.5, i as f32 / edge_points as f32);
            path.line_to(x + wear.signed() * 0.25 * scale, y);
        }
        // Bottom end, right to left, then the left edge up.
        for tooth in 0..=TEETH {
            let (x, y) = self.point(0.5 - tooth as f32 / TEETH as f32, 1.0);
            let tear = if tooth > 0 && tooth < TEETH { wear.signed() * 0.8 * scale } else { 0.0 };
            path.line_to(x, y + tear);
        }
        for i in (1..edge_points).rev() {
            let (x, y) = self.point(-0.5, i as f32 / edge_points as f32);
            path.line_to(x + wear.signed() * 0.25 * scale, y);
        }
        path.close();
        canvas.fill_path(&path, &vg::Paint::color(color));

        let across = wear.range(-0.3, 0.3);
        let (from, to) = (self.point(across, 0.1), self.point(across, wear.range(0.5, 0.9)));
        let mut smear = vg::Path::new();
        smear.move_to(from.0, from.1);
        smear.line_to(to.0, to.1);
        let grime = vg::Color::rgbaf(color.r * 0.6, color.g * 0.6, color.b * 0.5, 0.5);
        let mut paint = vg::Paint::color(grime);
        paint.set_line_width(0.8 * scale);
        canvas.stroke_path(&smear, &paint);
    }
}
