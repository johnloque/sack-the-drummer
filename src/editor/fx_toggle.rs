//! The FX on Out toggle, drawn like the blinking "● REC" burnt into old camcorder footage: a
//! filled disc in a ring, then the caption. Lit, all of it glows orange; off, only a dull ring
//! is left. The print is worn: the ring has small breaks and the disc sits slightly off centre.
//! Lit, it behaves like a tired bulb: now and then it dips for a split second, sometimes
//! stuttering, at irregular moments that differ from one voice to the next.
//!
//! A click flips the parameter as one host gesture, so it can be automated.

use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::widgets::param_base::ParamWidgetBase;
use std::f32::consts::TAU;
use std::sync::OnceLock;
use std::time::Instant;

use super::wear::{self, Wear};

/// The bulb's dips. Time is cut into slots; each slot of each voice may hold one dip (or a
/// stutter of two), drawn from the voice's seed and the slot number, so the flicker is
/// irregular, never in sync between voices, and needs no state.
const SLOT_S: f64 = 0.5;
/// About one dip every 6 s per lit voice.
const DIP_CHANCE: f32 = 0.08;
const STUTTER_CHANCE: f32 = 0.3;
const STUTTER_GAP_S: f64 = 0.05;
/// Opacity of the symbol and caption during a dip.
const DIM_ALPHA: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
enum Light {
    Off,
    Lit,
    /// Lit, but the bulb is dipping.
    Dim,
}

/// Seconds since the editor first asked. Only the GUI reads it.
fn now_s() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Whether a lit bulb with this seed is dipping at time `t` (seconds).
fn dipping(seed: u32, t: f64) -> bool {
    let slot = (t / SLOT_S).floor();
    let mut wear = Wear::new(seed ^ (slot as u32).wrapping_mul(0x9E37_79B9));
    if wear.next() >= DIP_CHANCE {
        return false;
    }
    // Room for a full stutter (2 x 120 ms + the gap) inside the slot.
    let start = wear.range(0.0, 0.2) as f64;
    let first = wear.range(0.04, 0.12) as f64;
    let stutter = wear.next() < STUTTER_CHANCE;
    let second = wear.range(0.04, 0.12) as f64;

    let x = t - slot * SLOT_S - start;
    let second_start = first + STUTTER_GAP_S;
    (0.0..first).contains(&x) || (stutter && (second_start..second_start + second).contains(&x))
}

pub struct FxToggle {
    param_base: ParamWidgetBase,
}

impl FxToggle {
    pub fn new<'a, L, Params, P, FMap>(
        cx: &'a mut Context,
        params: L,
        params_to_param: FMap,
    ) -> Handle<'a, Self>
    where
        L: Lens<Target = Params> + Copy,
        Params: 'static,
        P: Param + 'static,
        FMap: Fn(&Params) -> &P + Copy + 'static,
    {
        let param_base = ParamWidgetBase::new(cx, params, params_to_param);
        let seed = wear::seed(param_base.name());
        let on = ParamWidgetBase::make_lens(params, params_to_param, |param| {
            param.unmodulated_normalized_value() >= 0.5
        });
        // Re-evaluated on every frame by the binding system (timers never fire in this
        // backend); the symbol is only rebuilt, and redrawn, when the light changes.
        let light = ParamWidgetBase::make_lens(params, params_to_param, move |param| {
            match param.unmodulated_normalized_value() >= 0.5 {
                false => Light::Off,
                true if dipping(seed, now_s()) => Light::Dim,
                true => Light::Lit,
            }
        });

        Self { param_base }
            .build(cx, |cx| {
                HStack::new(cx, |cx| {
                    Binding::new(cx, light, move |cx, light| {
                        FxSymbol { light: light.get(cx), seed }.build(cx, |_| {}).hoverable(false);
                    });
                    Label::new(cx, "FX").hoverable(false);
                })
                .hoverable(false);
            })
            .toggle_class("on", on)
            .toggle_class("dim", light.map(|&light| light == Light::Dim))
    }
}

impl View for FxToggle {
    fn element(&self) -> Option<&'static str> {
        Some("fx-toggle")
    }

    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| {
            if let WindowEvent::MouseDown(MouseButton::Left) = window_event {
                let on = self.param_base.unmodulated_normalized_value() >= 0.5;
                self.param_base.begin_set_parameter(cx);
                self.param_base.set_normalized_value(cx, if on { 0.0 } else { 1.0 });
                self.param_base.end_set_parameter(cx);
                meta.consume();
            }
        });
    }
}

/// The drawn disc and ring. Colours come from the stylesheet (`fx-symbol`): `color` when lit,
/// `border-color` for the dull ring when off.
struct FxSymbol {
    light: Light,
    seed: u32,
}

impl View for FxSymbol {
    fn element(&self) -> Option<&'static str> {
        Some("fx-symbol")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }

        // Physical pixels; the sizes are fractions of the symbol, so it scales with the GUI.
        let size = bounds.w.min(bounds.h);
        let (center_x, center_y) = (bounds.x + bounds.w / 2.0, bounds.y + bounds.h / 2.0);
        let ring_radius = size * 0.33;
        let ring_width = size * 0.08;
        let disc_radius = size * 0.19;

        let lit: vg::Color = cx.font_color().into();
        let dull: vg::Color = cx.border_color().into();
        let ink = match self.light {
            Light::Off => dull,
            Light::Lit => lit,
            Light::Dim => vg::Color::rgbaf(lit.r, lit.g, lit.b, DIM_ALPHA),
        };
        let mut wear = Wear::new(self.seed);

        // Glow: the lit symbol bleeds into the picture, like a burnt-in CRT overlay.
        if self.light == Light::Lit {
            let mut path = vg::Path::new();
            path.circle(center_x, center_y, size / 2.0);
            let halo = vg::Color::rgbaf(lit.r, lit.g, lit.b, 0.35);
            let clear = vg::Color::rgbaf(lit.r, lit.g, lit.b, 0.0);
            canvas.fill_path(
                &path,
                &vg::Paint::radial_gradient(
                    center_x,
                    center_y,
                    ring_radius,
                    size / 2.0,
                    halo,
                    clear,
                ),
            );
        }

        // Ring, with 2 or 3 small breaks where the paint has gone.
        let breaks = if wear.next() < 0.5 { 2 } else { 3 };
        let start = wear.next() * TAU;
        for i in 0..breaks {
            let from = start + TAU * i as f32 / breaks as f32;
            let gap = wear.range(0.08, 0.2);
            let to = from + TAU / breaks as f32 - gap;
            let mut path = vg::Path::new();
            path.arc(center_x, center_y, ring_radius, from, to, vg::Solidity::Hole);
            let mut paint = vg::Paint::color(ink);
            paint.set_line_width(ring_width);
            canvas.stroke_path(&path, &paint);
        }

        // Disc, printed slightly off centre.
        let offset = 0.4 * cx.scale_factor();
        let (dx, dy) = (wear.signed() * offset, wear.signed() * offset);
        if self.light != Light::Off {
            let mut path = vg::Path::new();
            path.circle(center_x + dx, center_y + dy, disc_radius);
            canvas.fill_path(&path, &vg::Paint::color(ink));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fraction of a long stretch of time a bulb spends dipping, sampled every millisecond.
    fn dim_fraction(seed: u32) -> f64 {
        let samples = 1_000_000;
        let dim = (0..samples).filter(|&i| dipping(seed, i as f64 * 0.001)).count();
        dim as f64 / samples as f64
    }

    #[test]
    fn the_bulb_dips_rarely_but_does_dip() {
        for name in ["Kick FX on Out", "Snare FX on Out", "Ride FX on Out"] {
            let fraction = dim_fraction(wear::seed(name));
            assert!((0.002..0.03).contains(&fraction), "{name}: {fraction}");
        }
    }

    #[test]
    fn voices_do_not_dip_in_sync() {
        let (kick, snare) = (wear::seed("Kick FX on Out"), wear::seed("Snare FX on Out"));
        let differ =
            (0..100_000).map(|i| i as f64 * 0.01).any(|t| dipping(kick, t) != dipping(snare, t));
        assert!(differ);
    }

    #[test]
    fn same_time_same_light() {
        let seed = wear::seed("Kick FX on Out");
        for i in 0..10_000 {
            let t = i as f64 * 0.0137;
            assert_eq!(dipping(seed, t), dipping(seed, t));
        }
    }
}
