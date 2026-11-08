//! Mouse gestures shared by the knobs and the faders.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;

/// Shift makes a drag this much finer.
const FINE_FACTOR: f32 = 10.0;

/// A relative drag in progress, along one axis. The anchor moves when Shift is pressed or
/// released, so switching between coarse and fine never makes the value jump.
pub struct Drag {
    anchor: f32,
    anchor_value: f32,
    fine: bool,
    /// The last value sent: the parameter itself only follows once the host has applied it.
    value: f32,
}

impl Drag {
    /// `position` is the mouse position along the drag axis, in physical pixels, growing in the
    /// direction that raises the value (pass `-y` for a vertical drag).
    pub fn start(position: f32, value: f32, fine: bool) -> Self {
        Self { anchor: position, anchor_value: value, fine, value }
    }

    /// The new normalized value. `range` is the drag distance for the full range, in logical
    /// pixels, so the feel does not change with the GUI scale or a HiDPI screen.
    pub fn update(&mut self, cx: &EventContext, position: f32, fine: bool, range: f32) -> f32 {
        if fine != self.fine {
            self.anchor = position;
            self.anchor_value = self.value;
            self.fine = fine;
        }
        let range = if fine { range * FINE_FACTOR } else { range };
        let dragged = cx.physical_to_logical(position - self.anchor);
        self.value = (self.anchor_value + dragged / range).clamp(0.0, 1.0);
        self.value
    }
}

/// Resets the parameter to its default, as one host gesture.
pub fn reset(param_base: &ParamWidgetBase, cx: &mut EventContext) {
    param_base.begin_set_parameter(cx);
    param_base.set_normalized_value(cx, param_base.default_normalized_value());
    param_base.end_set_parameter(cx);
}
