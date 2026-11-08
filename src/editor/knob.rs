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

/// The knob sweeps 270°, from 7:30 to 4:30. femtovg angles start at 3 o'clock and grow
/// clockwise (the y axis points down).
const START_ANGLE: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

/// Vertical drag distance for the full range, in logical pixels (so the feel does not change
/// with the GUI scale or a HiDPI screen).
const DRAG_RANGE: f32 = 200.0;
/// Shift makes the drag this much finer.
const FINE_FACTOR: f32 = 10.0;

#[derive(Lens)]
pub struct Knob {
    param_base: ParamWidgetBase,
    drag: Option<Drag>,
    hovered: bool,
    /// Whether the caption shows the value instead of the knob's name.
    show_value: bool,
}

/// A drag in progress. The anchor moves when Shift is pressed or released, so switching between
/// coarse and fine never makes the value jump.
pub struct Drag {
    anchor_y: f32,
    anchor_value: f32,
    fine: bool,
    /// The last value sent: the parameter itself only follows once the host has applied it.
    value: f32,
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
                    Label::new(cx, caption).display(Knob::show_value.map(|shown| !shown));
                    Label::new(cx, value_text).display(Knob::show_value);
                })
                .class("knob-caption")
                .hoverable(false);

                // Rebuilt only when the value changes, which redraws it.
                Binding::new(cx, value, move |cx, value| {
                    KnobFace {
                        value: value.get(cx),
                        bipolar,
                    }
                    .build(cx, |_| {})
                    .hoverable(false);
                });
            }),
        )
    }

    fn reset(&self, cx: &mut EventContext) {
        self.param_base.begin_set_parameter(cx);
        self.param_base
            .set_normalized_value(cx, self.param_base.default_normalized_value());
        self.param_base.end_set_parameter(cx);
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
                let value = self.param_base.unmodulated_normalized_value();
                self.drag = Some(Drag {
                    anchor_y: cx.mouse().cursory,
                    anchor_value: value,
                    fine: cx.modifiers().shift(),
                    value,
                });
                cx.capture();
                cx.set_active(true);
                self.param_base.begin_set_parameter(cx);
                meta.consume();
            }
            WindowEvent::MouseDown(MouseButton::Left)
            | WindowEvent::MouseDoubleClick(MouseButton::Left)
            | WindowEvent::MouseDown(MouseButton::Right) => {
                self.reset(cx);
                meta.consume();
            }
            WindowEvent::MouseMove(_, y) => {
                if let Some(drag) = &mut self.drag {
                    let fine = cx.modifiers().shift();
                    if fine != drag.fine {
                        drag.anchor_y = *y;
                        drag.anchor_value = drag.value;
                        drag.fine = fine;
                    }
                    let range = if fine { DRAG_RANGE * FINE_FACTOR } else { DRAG_RANGE };
                    // Up is positive; mouse coordinates are physical pixels.
                    let dragged = cx.physical_to_logical(drag.anchor_y - *y);
                    drag.value = (drag.anchor_value + dragged / range).clamp(0.0, 1.0);
                    self.param_base.set_normalized_value(cx, drag.value);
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

        let stroke_arc = |canvas: &mut Canvas, from: f32, to: f32, color: vg::Color| {
            let mut path = vg::Path::new();
            path.arc(center_x, center_y, radius, from, to, vg::Solidity::Hole);
            let mut paint = vg::Paint::color(color);
            paint.set_line_width(arc_width);
            canvas.stroke_path(&path, &paint);
        };

        stroke_arc(canvas, START_ANGLE, START_ANGLE + SWEEP, track);

        let angle = START_ANGLE + self.value * SWEEP;
        let origin = if self.bipolar { START_ANGLE + SWEEP / 2.0 } else { START_ANGLE };
        if (angle - origin).abs() > 0.01 {
            stroke_arc(canvas, origin.min(angle), origin.max(angle), accent);
        }

        let mut path = vg::Path::new();
        path.circle(center_x, center_y, cap_radius);
        canvas.fill_path(&path, &vg::Paint::color(cap));

        let (sin, cos) = angle.sin_cos();
        let mut path = vg::Path::new();
        path.move_to(center_x + cos * cap_radius * 0.3, center_y + sin * cap_radius * 0.3);
        path.line_to(center_x + cos * cap_radius, center_y + sin * cap_radius);
        let mut paint = vg::Paint::color(accent);
        paint.set_line_width(diameter * 2.0 / 32.0);
        paint.set_line_cap(vg::LineCap::Round);
        canvas.stroke_path(&path, &paint);
    }
}
