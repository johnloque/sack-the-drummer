//! The panel: dark brushed metal behind the whole window. Computed once on the CPU into an image
//! (fine horizontal streaks, slow mottling, grain), then each frame just lays the image down. It
//! is computed again only when the window's physical size changes (another GUI scale or screen).
//!
//! The image holds one row per physical pixel, so the streaks stay sharp on a HiDPI screen, but
//! only one texel per `TEXEL` logical px across: the streaks are long and the mottling slow, so
//! the GPU's linear filtering stretches it with no visible loss, for a fraction of the work.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use nih_plug_vizia::vizia::vg::imgref::Img;
use nih_plug_vizia::vizia::vg::rgb::RGBA8;
use std::cell::Cell;
use std::f32::consts::PI;

use super::wear::Wear;

/// The panel colour (`#161514`), which every layer brightens or darkens, in 8-bit levels.
const BASE: [f32; 3] = [22.0, 21.0, 20.0];
/// The metal sits this much darker than the panel colour on average: the ink leaves almost no
/// room to lighten it, so the contrast comes from the dark side.
const BIAS: f32 = -4.0;
/// The metal never gets darker or lighter than this, in levels: at its lightest (`#1b1a19`) the
/// dimmest ink (`#8a8176`) still reads at 4.54:1 (one level more would drop it under 4.5:1).
const DARKEST: f32 = -14.0;
const LIGHTEST: f32 = 5.0;
/// Logical px per texel across.
const TEXEL: f32 = 2.0;

/// Mottling: value noise, (cell size in logical px, weight) per octave, then its depth in levels.
const OCTAVES: [(f32, f32); 4] = [(160.0, 1.0), (80.0, 0.5), (40.0, 0.25), (20.0, 0.125)];
const MOTTLE_DEPTH: f32 = 6.0;
/// Streaks: each physical row is offset a little as a whole, then crossed by a few streaks that
/// fade in and out along their length.
const ROW_OFFSET: f32 = 1.5;
const STREAKS_PER_ROW: (f32, f32) = (2.0, 8.0);
const STREAK_LENGTH: (f32, f32) = (30.0, 260.0);
const STREAK_DEPTH: f32 = 5.0;
/// Grain, in levels: triangular noise, which also dithers the few dark levels into one another
/// (no banding).
const GRAIN: f32 = 1.5;

pub struct Panel {
    /// The image and the (width, height) in texels it was computed for.
    image: Cell<Option<(vg::ImageId, usize, usize)>>,
}

impl Panel {
    pub fn new(cx: &mut Context) -> Handle<'_, Self> {
        Self { image: Cell::new(None) }.build(cx, |_| {})
    }
}

impl View for Panel {
    fn element(&self) -> Option<&'static str> {
        Some("panel")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }

        let scale = cx.scale_factor();
        let (logical_width, logical_height) = (bounds.w / scale, bounds.h / scale);
        let (width, height) = texture_size(logical_width, bounds.h);

        let image = match self.image.get() {
            Some((image, w, h)) if (w, h) == (width, height) => image,
            stale => {
                if let Some((image, _, _)) = stale {
                    canvas.delete_image(image);
                }
                let pixels = metal(logical_width, logical_height, width, height);
                let source = Img::new(&pixels[..], width, height);
                match canvas.create_image(source, vg::ImageFlags::empty()) {
                    Ok(image) => {
                        self.image.set(Some((image, width, height)));
                        image
                    }
                    Err(err) => {
                        nih_plug::nih_error!("Failed to create the panel texture: {err:?}");
                        self.image.set(None);
                        return;
                    }
                }
            }
        };

        let mut path = vg::Path::new();
        path.rect(bounds.x, bounds.y, bounds.w, bounds.h);
        let paint = vg::Paint::image(image, bounds.x, bounds.y, bounds.w, bounds.h, 0.0, 1.0);
        canvas.fill_path(&path, &paint);
    }
}

/// Texels across (one per `TEXEL` logical px, plus one so the last texel covers the right edge)
/// and down (one per physical row).
fn texture_size(logical_width: f32, physical_height: f32) -> (usize, usize) {
    ((logical_width / TEXEL).ceil() as usize + 1, physical_height.round().max(1.0) as usize)
}

/// The metal, row by row from the top: `width` x `height` opaque pixels covering a panel of
/// `logical_width` x `logical_height` logical px.
fn metal(logical_width: f32, logical_height: f32, width: usize, height: usize) -> Vec<RGBA8> {
    let mottle = Mottle::new(logical_width, logical_height);
    let rows_per_px = height as f32 / logical_height;
    let mut pixels = Vec::with_capacity(width * height);
    let mut streaks = vec![0.0; width];

    for row in 0..height {
        let y = (row as f32 + 0.5) / rows_per_px;
        let mut wear = Wear::new(0x5EED_0000 ^ row as u32);
        row_streaks(&mut wear, &mut streaks, logical_width);

        for (texel, &streak) in streaks.iter().enumerate() {
            let x = texel as f32 * TEXEL;
            let grain = (wear.next() + wear.next() - 1.0) * GRAIN;
            let level = BIAS + mottle.at(x, y) * MOTTLE_DEPTH + streak + grain;
            let level = level.clamp(DARKEST, LIGHTEST);
            let [r, g, b] = BASE.map(|base| (base + level).round() as u8);
            pixels.push(RGBA8::new(r, g, b, 255));
        }
    }
    pixels
}

/// One row's streaks, in levels, per texel.
fn row_streaks(wear: &mut Wear, streaks: &mut [f32], logical_width: f32) {
    streaks.fill(wear.signed() * ROW_OFFSET);
    let count = wear.range(STREAKS_PER_ROW.0, STREAKS_PER_ROW.1) as usize;
    for _ in 0..count {
        let length = wear.range(STREAK_LENGTH.0, STREAK_LENGTH.1);
        // Streaks may start off the left edge, so the edges get as many as the middle.
        let start = wear.range(-length, logical_width);
        let depth = wear.signed() * STREAK_DEPTH;
        let first = (start / TEXEL).ceil().max(0.0) as usize;
        let last = (((start + length) / TEXEL).floor().max(0.0) as usize).min(streaks.len() - 1);
        for (texel, level) in streaks.iter_mut().enumerate().take(last + 1).skip(first) {
            let along = (texel as f32 * TEXEL - start) / length;
            *level += depth * (PI * along).sin();
        }
    }
}

/// Value noise summed over `OCTAVES` (fBm), in [-1, 1]: random values on a square lattice per
/// octave, blended between the lattice points with a smoothstep so no grid line shows.
struct Mottle {
    /// Per octave: lattice points across, and their values, row by row.
    lattices: Vec<(usize, Vec<f32>)>,
}

impl Mottle {
    fn new(logical_width: f32, logical_height: f32) -> Self {
        let lattices = OCTAVES
            .iter()
            .enumerate()
            .map(|(octave, &(cell, _))| {
                let across = (logical_width / cell).ceil() as usize + 2;
                let down = (logical_height / cell).ceil() as usize + 2;
                let mut wear = Wear::new(0x0C7A_0000 + octave as u32);
                (across, (0..across * down).map(|_| wear.signed()).collect())
            })
            .collect();
        Self { lattices }
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        let total_weight: f32 = OCTAVES.iter().map(|&(_, weight)| weight).sum();
        let sum: f32 = OCTAVES
            .iter()
            .zip(&self.lattices)
            .map(|(&(cell, weight), (across, values))| {
                let (fx, fy) = (x / cell, y / cell);
                let (ix, iy) = (fx as usize, fy as usize);
                let (tx, ty) = (smoothstep(fx.fract()), smoothstep(fy.fract()));
                let value = |i: usize, j: usize| values[(iy + j) * across + ix + i];
                let top = value(0, 0) + (value(1, 0) - value(0, 0)) * tx;
                let bottom = value(0, 1) + (value(1, 1) - value(0, 1)) * tx;
                (top + (bottom - top) * ty) * weight
            })
            .sum();
        sum / total_weight
    }
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = crate::editor::WINDOW_WIDTH as f32;
    const H: f32 = crate::editor::WINDOW_HEIGHT as f32;

    #[test]
    fn the_metal_stays_dark_enough_for_the_ink() {
        let (width, height) = texture_size(W, H * 2.0);
        let pixels = metal(W, H, width, height);
        assert_eq!(pixels.len(), width * height);
        let (low, high) = (BASE[0] + DARKEST, BASE[0] + LIGHTEST);
        assert!(pixels.iter().all(|p| (low..=high).contains(&(p.r as f32)) && p.a == 255));
        // Not flat: the layers do show.
        let min = pixels.iter().map(|p| p.r).min().unwrap();
        let max = pixels.iter().map(|p| p.r).max().unwrap();
        assert!(max - min >= 15);
    }

    #[test]
    fn same_size_same_metal() {
        let (width, height) = texture_size(W, H);
        assert_eq!(metal(W, H, width, height), metal(W, H, width, height));
    }

    #[test]
    fn the_texture_covers_the_window_at_every_scale() {
        for scale in [0.75, 1.0, 1.5, 3.0] {
            let (width, height) = texture_size(W, H * scale);
            assert!((width - 1) as f32 * TEXEL >= W);
            assert_eq!(height, (H * scale).round() as usize);
        }
    }

    #[test]
    fn the_mottling_stays_in_range() {
        let mottle = Mottle::new(W, H);
        for i in 0..2000 {
            let (x, y) = (i as f32 * 0.557 % W, i as f32 * 0.331 % H);
            assert!((-1.0..=1.0).contains(&mottle.at(x, y)));
        }
    }
}
