//! Rust and grime over the metal (G7c), only in the zones `GUI_DESIGN.md` allows: heavy on the
//! frame, in the header corners and around the screws: along the window edges only. Never near a
//! step, a glyph or a readout, nor between the global rack's groups.
//!
//! A zone mask says how much rust each point may take (0 to 1, fading in from each zone's edges
//! so the rust never reaches a widget). Rust shows where the mask, broken up by noise, crosses a
//! threshold: irregular patches, denser where the mask is heavy, ringed by a dark grime halo.
//! Like the metal it is computed once into an image (one texel per logical px: rust is soft),
//! and only where the mask is not 0. The screws are vector paths, sharp at every scale.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::vizia::vg::rgb::RGBA8;
use std::f32::consts::PI;

use super::wear::{smoothstep, Noise, Wear};

/// The zones, in logical px of the 1120 x 680 window, mirroring the layout in `theme.css`.
/// The root's 8 px margin is the frame.
const FRAME: f32 = 8.0;
/// A zone: its rectangle (left, top, right, bottom) and weight, and for the corner zones the
/// window corner the rust creeps from (it fades out over `CORNER_REACH`). The rectangles reach
/// out to the window edge, so they merge with the frame.
struct Zone {
    rect: [f32; 4],
    weight: f32,
    corner: Option<(f32, f32)>,
}

const fn zone(rect: [f32; 4], weight: f32, corner: Option<(f32, f32)>) -> Zone {
    Zone { rect, weight, corner }
}

const ZONES: [Zone; 4] = [
    // Header corners: the header's 64 px side margins, around the top screws.
    zone([0.0, 0.0, 72.0, 64.0], HEAVY, Some((0.0, 0.0))),
    zone([1048.0, 0.0, 1120.0, 64.0], HEAVY, Some((1120.0, 0.0))),
    // Rack (y 540 - 672): its side margins (24 px), heavy in the window corners.
    zone([0.0, 540.0, 32.0, 680.0], HEAVY, Some((0.0, 680.0))),
    zone([1088.0, 540.0, 1120.0, 680.0], HEAVY, Some((1120.0, 680.0))),
];
const HEAVY: f32 = 1.0;
/// A zone fades in over this many logical px from its edges.
const FEATHER: f32 = 10.0;
const CORNER_REACH: f32 = 90.0;

/// Screw centres, in logical px: in the header corners and the rack's bottom corners.
pub const SCREWS: [(f32, f32); 4] = [(20.0, 24.0), (1100.0, 24.0), (20.0, 656.0), (1100.0, 656.0)];
const SCREW_RADIUS: f32 = 5.5;
/// Heavy rust reaches this far around a screw head.
const SCREW_HALO: f32 = 10.0;

/// Patches (cell size in logical px, weight), pits (fine grain on their edges), tone (dark to
/// bright rust).
const PATCHES: [(f32, f32); 4] = [(32.0, 1.0), (16.0, 0.6), (8.0, 0.35), (4.0, 0.2)];
const PITS: [(f32, f32); 2] = [(3.0, 1.0), (1.5, 0.5)];
const TONE: [(f32, f32); 2] = [(30.0, 1.0), (15.0, 0.5)];
const PATCHES_DEPTH: f32 = 1.0;
const PITS_DEPTH: f32 = 0.3;
/// Rust where the noise crosses `THRESHOLD - mask * REACH`, over +- `SOFTNESS`; grime from
/// `GRIME_REACH` below. Below a mask of `FADE`, both fade out.
const THRESHOLD: f32 = 0.35;
const REACH: f32 = 0.5;
const SOFTNESS: f32 = 0.04;
const GRIME_REACH: f32 = 0.25;
const FADE: f32 = 0.3;
/// Rust colours (dark, bright) and opacity; grime colour and opacity.
const RUST_DARK: [f32; 3] = [52.0, 25.0, 12.0];
const RUST_BRIGHT: [f32; 3] = [112.0, 52.0, 22.0];
const RUST_OPACITY: f32 = 0.85;
const GRIME: [f32; 3] = [8.0, 6.0, 5.0];
const GRIME_OPACITY: f32 = 0.5;

/// How much rust the point (x, y) may take, in [0, 1].
fn mask(x: f32, y: f32, logical_width: f32, logical_height: f32) -> f32 {
    let edge = x.min(y).min(logical_width - x).min(logical_height - y);
    let frame = HEAVY * (1.0 - smoothstep((edge / FRAME).clamp(0.0, 1.0)));
    let zones = ZONES.iter().map(|zone| {
        let [left, top, right, bottom] = zone.rect;
        let inset = (x - left).min(right - x).min(y - top).min(bottom - y);
        let creep = zone.corner.map_or(1.0, |(cx, cy)| {
            let distance = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            1.0 - smoothstep((distance / CORNER_REACH).min(1.0))
        });
        zone.weight * smoothstep((inset / FEATHER).clamp(0.0, 1.0)) * creep
    });
    let screws = SCREWS.iter().map(|&(sx, sy)| {
        let distance = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() - SCREW_RADIUS;
        HEAVY * (1.0 - smoothstep((distance / SCREW_HALO).clamp(0.0, 1.0)))
    });
    zones.chain(screws).fold(frame, f32::max)
}

/// The overlay, row by row from the top: `width` x `height` pixels (straight alpha) covering a
/// window of `logical_width` x `logical_height` logical px. Transparent outside the zones.
pub fn rust(logical_width: f32, logical_height: f32, width: usize, height: usize) -> Vec<RGBA8> {
    let patches = Noise::new(&PATCHES, 0x2057_0000, logical_width, logical_height);
    let pits = Noise::new(&PITS, 0x2057_1000, logical_width, logical_height);
    let tone = Noise::new(&TONE, 0x2057_2000, logical_width, logical_height);
    let (texel_width, texel_height) = (logical_width / width as f32, logical_height / height as f32);
    let mut pixels = vec![RGBA8::new(0, 0, 0, 0); width * height];

    for (index, pixel) in pixels.iter_mut().enumerate() {
        let x = (index % width) as f32 * texel_width + texel_width * 0.5;
        let y = (index / width) as f32 * texel_height + texel_height * 0.5;
        let weight = mask(x, y, logical_width, logical_height);
        if weight <= 0.0 {
            continue;
        }

        // A heavier mask lowers the threshold the noise must cross: patches with holes where it
        // is heavy, scattered ones where it is lighter. Faded out where the mask nears 0, so the
        // rust never reaches past its zone.
        let score = patches.at(x, y) * PATCHES_DEPTH + pits.at(x, y) * PITS_DEPTH;
        let threshold = THRESHOLD - weight * REACH;
        let ramp = |from: f32, to: f32| smoothstep(((score - from) / (to - from)).clamp(0.0, 1.0));
        let fade = smoothstep((weight / FADE).min(1.0));
        let rust = ramp(threshold - SOFTNESS, threshold + SOFTNESS) * RUST_OPACITY * fade;
        let grime = ramp(threshold - GRIME_REACH, threshold) * GRIME_OPACITY * fade * (1.0 - rust);
        let alpha = rust + grime;
        if alpha <= 0.0 {
            continue;
        }

        let t = tone.at(x, y) * 0.5 + 0.5;
        let channel = |i: usize| {
            let rust_colour = RUST_DARK[i] + (RUST_BRIGHT[i] - RUST_DARK[i]) * t;
            ((rust_colour * rust + GRIME[i] * grime) / alpha).round() as u8
        };
        *pixel = RGBA8::new(channel(0), channel(1), channel(2), (alpha * 255.0).round() as u8);
    }
    pixels
}

/// The frame screws: a dark recess, a domed steel head stained with rust, a slot at a random
/// (but fixed) angle. `bounds` is the window, `scale` its physical px per logical px.
pub fn draw_screws(canvas: &mut Canvas, bounds: BoundingBox, scale: f32) {
    for (i, &(x, y)) in SCREWS.iter().enumerate() {
        let mut wear = Wear::new(0x5C2E_0000 + i as u32);
        let (cx, cy, r) = (bounds.x + x * scale, bounds.y + y * scale, SCREW_RADIUS * scale);

        let mut recess = vg::Path::new();
        recess.circle(cx, cy, r + 1.5 * scale);
        canvas.fill_path(&recess, &vg::Paint::color(vg::Color::rgb(10, 9, 8)));

        // Lit from the top left, like the pads.
        let mut head = vg::Path::new();
        head.circle(cx, cy, r);
        let light = vg::Paint::radial_gradient(
            cx - r * 0.35,
            cy - r * 0.35,
            0.0,
            r * 1.3,
            vg::Color::rgb(110, 102, 92),
            vg::Color::rgb(34, 31, 29),
        );
        canvas.fill_path(&head, &light);
        let stain = vg::Paint::radial_gradient(
            cx + wear.signed() * r * 0.4,
            cy + wear.signed() * r * 0.4,
            0.0,
            r,
            vg::Color::rgba(112, 52, 22, wear.range(110.0, 190.0) as u8),
            vg::Color::rgba(52, 25, 12, 0),
        );
        canvas.fill_path(&head, &stain);

        let angle = wear.range(0.0, PI);
        let (dx, dy) = (angle.cos() * r * 0.8, angle.sin() * r * 0.8);
        let mut slot = vg::Path::new();
        slot.move_to(cx - dx, cy - dy);
        slot.line_to(cx + dx, cy + dy);
        let mut paint = vg::Paint::color(vg::Color::rgb(12, 10, 9));
        paint.set_line_width(1.6 * scale);
        canvas.stroke_path(&slot, &paint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = crate::editor::WINDOW_WIDTH as f32;
    const H: f32 = crate::editor::WINDOW_HEIGHT as f32;

    /// Places that must stay clean: a step pad, a voice name, a rack knob, the OUT knob, the
    /// title, the transport.
    #[test]
    fn no_rust_on_the_controls() {
        for (x, y) in [(300.0, 200.0), (40.0, 140.0), (96.0, 600.0), (1008.0, 606.0), (120.0, 36.0), (1000.0, 36.0)] {
            assert_eq!(mask(x, y, W, H), 0.0, "rust at ({x}, {y})");
        }
    }

    #[test]
    fn heavy_rust_on_the_frame_and_screws() {
        assert_eq!(mask(0.0, 300.0, W, H), HEAVY);
        for (x, y) in SCREWS {
            assert_eq!(mask(x, y, W, H), HEAVY);
        }
        // Not between the rack's groups.
        assert_eq!(mask(176.0, 606.0, W, H), 0.0);
    }

    #[test]
    fn the_overlay_is_transparent_outside_the_zones() {
        let (width, height) = (W as usize, H as usize);
        let pixels = rust(W, H, width, height);
        assert_eq!(pixels.len(), width * height);
        assert!(pixels.iter().any(|p| p.a > 0));
        for (index, p) in pixels.iter().enumerate() {
            let (x, y) = ((index % width) as f32 + 0.5, (index / width) as f32 + 0.5);
            if mask(x, y, W, H) == 0.0 {
                assert_eq!(p.a, 0);
            }
        }
    }

    #[test]
    fn same_size_same_rust() {
        assert_eq!(rust(W, H, 560, 340), rust(W, H, 560, 340));
    }
}
