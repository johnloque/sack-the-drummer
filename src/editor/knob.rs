//! Rotary knob bound to a parameter, drawn procedurally (sharp at every GUI scale).
//!
//! Gestures: vertical drag (Shift for fine adjustment), double-click, right-click or Cmd+click to
//! reset to the default. The caption shows the value while the knob is hovered or dragged. Every
//! change goes through `ParamWidgetBase`, so the host sees begin / set / end gestures and records
//! automation; nothing here touches the audio thread.

use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;
use nih_plug_vizia::widgets::util::ModifiersExt;
use std::f32::consts::PI;

use super::gesture::{self, Drag};
use super::glow;
use super::wear::{self, Wear};
use super::worn::WornLabel;

/// The knob sweeps 270°, from 7:30 to 4:30. femtovg angles start at 3 o'clock and grow
/// clockwise (the y axis points down).
const START_ANGLE: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

/// Vertical drag distance for the full range, in logical pixels.
const DRAG_RANGE: f32 = 200.0;

/// The light comes from the top left, like on the pads and screws: its direction, as an angle.
const LIGHT: f32 = -0.75 * PI;
/// The cap's flat top, as a fraction of its radius; the rest is the knurled skirt.
const TOP: f32 = 0.74;
/// Knurling: one ridge per this many logical px around the skirt.
const RIDGE_PITCH: f32 = 3.0;

#[derive(Lens)]
pub struct Knob {
    param_base: ParamWidgetBase,
    drag: Option<Drag>,
    hovered: bool,
    /// Whether the caption shows the value instead of the knob's name.
    show_value: bool,
}

impl Knob {
    /// A parameter whose range is centred on 0 (plain 0 at the middle of the travel, like
    /// Hi-Hat Pitch) gets a bipolar knob: its value arc starts at 12 o'clock.
    pub fn new<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
        caption: &'static str,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Copy,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        let param_base = ParamWidgetBase::new(cx, params, params_to_param);
        let seed = wear::seed(param_base.name());
        let bipolar = (param_base.preview_normalized(0.0) - 0.5).abs() < 1e-4;

        Self {
            param_base,
            drag: None,
            hovered: false,
            show_value: false,
        }
        .build(
            cx,
            ParamWidgetBase::build_view(params, params_to_param, move |cx, param_data| {
                let value = param_data.make_lens(|param| param.unmodulated_normalized_value());
                let value_text = param_data.make_lens(|param| {
                    param.normalized_value_to_string(param.unmodulated_normalized_value(), true)
                });

                // The children never take the mouse: hovering them would steal the knob's
                // enter / leave events.
                ZStack::new(cx, |cx| {
                    WornLabel::new(cx, &caption.to_lowercase())
                        .display(Knob::show_value.map(|shown| !shown));
                    Label::new(cx, value_text).class("knob-value").display(Knob::show_value);
                })
                .class("knob-caption")
                .hoverable(false);

                // Rebuilt only when the value changes, which redraws it.
                Binding::new(cx, value, move |cx, value| {
                    KnobFace {
                        value: value.get(cx),
                        bipolar,
                        seed,
                    }
                    .build(cx, |_| {})
                    .hoverable(false);
                });
            }),
        )
    }
}

impl View for Knob {
    fn element(&self) -> Option<&'static str> {
        Some("knob")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseEnter => self.hovered = true,
            WindowEvent::MouseLeave => self.hovered = false,
            WindowEvent::MouseDown(MouseButton::Left) if !cx.modifiers().command() => {
                // Up raises the value.
                self.drag = Some(Drag::start(
                    -cx.mouse().cursory,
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
            WindowEvent::MouseMove(_, y) => {
                if let Some(drag) = &mut self.drag {
                    let value = drag.update(cx, -*y, cx.modifiers().shift(), DRAG_RANGE);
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

/// The drawn part of a knob. Its colours come from the stylesheet (`knob-face`): `border-color`
/// for the track, `color` for the value arc and the pointer, `background-color` for the cap.
struct KnobFace {
    value: f32,
    bipolar: bool,
    /// Its wear, from the parameter's name.
    seed: u32,
}

/// `color` lightened towards white (`amount` > 0) or darkened towards black (`amount` < 0).
fn shade(color: vg::Color, amount: f32) -> vg::Color {
    let channel = |c: f32| if amount >= 0.0 { c + (1.0 - c) * amount } else { c * (1.0 + amount) };
    vg::Color::rgbaf(channel(color.r), channel(color.g), channel(color.b), color.a)
}

fn with_alpha(color: vg::Color, alpha: f32) -> vg::Color {
    vg::Color::rgbaf(color.r, color.g, color.b, alpha)
}

impl View for KnobFace {
    fn element(&self) -> Option<&'static str> {
        Some("knob-face")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }

        // Strokes scale with the face (bounds are in physical pixels), so a large knob keeps the
        // proportions of the 32 px one: 3 px arc, 2 px pointer.
        let diameter = bounds.w.min(bounds.h);
        let arc_width = diameter * 3.0 / 32.0;
        let (center_x, center_y) = (bounds.x + bounds.w / 2.0, bounds.y + bounds.h / 2.0);
        let radius = diameter / 2.0 - arc_width / 2.0;
        let cap_radius = radius - 2.0 * arc_width;

        let track: vg::Color = cx.border_color().into();
        let accent: vg::Color = cx.font_color().into();
        let cap: vg::Color = cx.background_color().into();

        let arc = |from: f32, to: f32| {
            let mut path = vg::Path::new();
            path.arc(center_x, center_y, radius, from, to, vg::Solidity::Hole);
            path
        };
        let stroke_arc = |canvas: &mut Canvas, from: f32, to: f32, color: vg::Color| {
            let path = arc(from, to);
            let mut paint = vg::Paint::color(color);
            paint.set_line_width(arc_width);
            canvas.stroke_path(&path, &paint);
        };

        stroke_arc(canvas, START_ANGLE, START_ANGLE + SWEEP, track);

        let angle = START_ANGLE + self.value * SWEEP;
        let origin = if self.bipolar { START_ANGLE + SWEEP / 2.0 } else { START_ANGLE };
        if (angle - origin).abs() > 0.01 {
            // Lit like an LED: its halo first, then the crisp arc.
            glow::stroke(canvas, &arc(origin.min(angle), origin.max(angle)), accent, arc_width);
            stroke_arc(canvas, origin.min(angle), origin.max(angle), accent);
        }

        self.draw_cap(canvas, (center_x, center_y), cap_radius, angle, cap, cx.scale_factor());

        // The pointer stays sharp, over a dark groove, as if engraved.
        let (sin, cos) = angle.sin_cos();
        let mut path = vg::Path::new();
        path.move_to(center_x + cos * cap_radius * 0.3, center_y + sin * cap_radius * 0.3);
        path.line_to(center_x + cos * cap_radius, center_y + sin * cap_radius);
        let pointer_width = diameter * 2.0 / 32.0;
        let mut groove = vg::Paint::color(vg::Color::rgbaf(0.0, 0.0, 0.0, 0.6));
        groove.set_line_width(pointer_width + 1.5 * cx.scale_factor());
        groove.set_line_cap(vg::LineCap::Round);
        canvas.stroke_path(&path, &groove);
        let mut paint = vg::Paint::color(accent);
        paint.set_line_width(pointer_width);
        paint.set_line_cap(vg::LineCap::Round);
        canvas.stroke_path(&path, &paint);
    }
}

impl KnobFace {
    /// The cap in relief, lit from the top left: its shadow on the panel, a knurled skirt, a
    /// domed top, then the wear. The knurling and the wear turn with the knob (`angle`), the
    /// light does not. `scale` is the physical px per logical px.
    fn draw_cap(
        &self,
        canvas: &mut Canvas,
        (x, y): (f32, f32),
        r: f32,
        angle: f32,
        cap: vg::Color,
        scale: f32,
    ) {
        let (light_x, light_y) = (LIGHT.cos(), LIGHT.sin());
        let circle = |radius: f32| {
            let mut path = vg::Path::new();
            path.circle(x, y, radius);
            path
        };
        let line = |canvas: &mut Canvas, from: (f32, f32), to: (f32, f32), color, width: f32| {
            let mut path = vg::Path::new();
            path.move_to(from.0, from.1);
            path.line_to(to.0, to.1);
            let mut paint = vg::Paint::color(color);
            paint.set_line_width(width);
            canvas.stroke_path(&path, &paint);
        };
        // A point at `radius` from the centre, `turn` radians from the knob's pointer.
        let at = |turn: f32, radius: f32| {
            let (sin, cos) = (angle + turn).sin_cos();
            (x + cos * radius, y + sin * radius)
        };

        // Shadow, cast away from the light. It stays inside the gap before the track.
        let (shadow_x, shadow_y) = (x - light_x * r * 0.15, y - light_y * r * 0.15);
        let shadow = vg::Paint::radial_gradient(
            shadow_x,
            shadow_y,
            r * 0.85,
            r * 1.3,
            vg::Color::rgbaf(0.0, 0.0, 0.0, 0.7),
            vg::Color::rgbaf(0.0, 0.0, 0.0, 0.0),
        );
        canvas.fill_path(&circle(r * 1.3), &shadow);

        // Skirt: lit side to shadow side.
        let skirt = vg::Paint::linear_gradient(
            x + light_x * r,
            y + light_y * r,
            x - light_x * r,
            y - light_y * r,
            shade(cap, 0.14),
            shade(cap, -0.5),
        );
        canvas.fill_path(&circle(r), &skirt);

        // Knurling: a ridge catches the light on the lit side, falls dark on the other.
        let ridges = ((2.0 * PI * r / scale) / RIDGE_PITCH).round().max(8.0) as usize;
        for i in 0..ridges {
            let turn = i as f32 * 2.0 * PI / ridges as f32;
            let facing = (angle + turn - LIGHT).cos();
            let color = if facing > 0.0 {
                with_alpha(shade(cap, 0.35), 0.45 * facing)
            } else {
                vg::Color::rgbaf(0.0, 0.0, 0.0, -0.55 * facing)
            };
            line(canvas, at(turn, r * (TOP + 0.04)), at(turn, r * 0.97), color, 0.6 * scale);
        }

        // Top: domed, brightest towards the light, with a bevel (lit above, dark below).
        let top = r * TOP;
        let dome = vg::Paint::radial_gradient(
            x + light_x * top * 0.35,
            y + light_y * top * 0.35,
            0.0,
            top * 1.25,
            shade(cap, 0.2),
            shade(cap, -0.2),
        );
        canvas.fill_path(&circle(top), &dome);
        let mut bevel = vg::Paint::linear_gradient(
            x + light_x * top,
            y + light_y * top,
            x - light_x * top,
            y - light_y * top,
            with_alpha(shade(cap, 0.45), 0.8),
            vg::Color::rgbaf(0.0, 0.0, 0.0, 0.6),
        );
        bevel.set_line_width(0.8 * scale);
        canvas.stroke_path(&circle(top), &bevel);

        // Wear. Grime packed against the top's edge, where no finger reaches.
        let grime = vg::Paint::radial_gradient(
            x,
            y,
            top * 0.55,
            top,
            vg::Color::rgbaf(0.0, 0.0, 0.0, 0.0),
            vg::Color::rgbaf(0.05, 0.03, 0.02, 0.45),
        );
        canvas.fill_path(&circle(top), &grime);

        let mut wear = Wear::new(self.seed);
        let bare = shade(cap, 0.5);
        // Scratches across the top.
        for _ in 0..wear.range(2.0, 5.0) as usize {
            let from = at(wear.range(0.0, 2.0 * PI), top * wear.range(0.1, 0.8));
            let length = top * wear.range(0.3, 0.8);
            let direction = wear.range(0.0, 2.0 * PI) + angle;
            let to = (from.0 + direction.cos() * length, from.1 + direction.sin() * length);
            line(canvas, from, to, with_alpha(bare, wear.range(0.15, 0.4)), 0.5 * scale);
        }
        // Chips off the skirt's edge: a sliver of bare plastic, on its outer rim.
        for _ in 0..wear.range(1.0, 4.0) as usize {
            let (from, width) = (wear.range(0.0, 2.0 * PI), wear.range(0.15, 0.45));
            let depth = wear.range(0.8, 1.8) * scale;
            let mut path = vg::Path::new();
            path.arc(x, y, r, angle + from, angle + from + width, vg::Solidity::Hole);
            let (inner_x, inner_y) = at(from + width / 2.0, (r - depth).max(0.0));
            path.line_to(inner_x, inner_y);
            path.close();
            canvas.fill_path(&path, &vg::Paint::color(with_alpha(bare, 0.6)));
        }
        // Dust specks.
        for _ in 0..wear.range(3.0, 8.0) as usize {
            let (speck_x, speck_y) = at(wear.range(0.0, 2.0 * PI), top * wear.next().sqrt());
            let mut path = vg::Path::new();
            path.circle(speck_x, speck_y, wear.range(0.3, 0.7) * scale);
            canvas.fill_path(&path, &vg::Paint::color(with_alpha(bare, wear.range(0.15, 0.35))));
        }
    }
}
