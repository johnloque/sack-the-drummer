//! The panel: dark brushed metal behind the whole window. Computed once on the CPU into an image
//! (fine horizontal streaks, slow mottling, grain), then each frame just lays the image down. It
//! is computed again only when the window's physical size changes (another GUI scale or screen).
//! The rust overlay and the frame screws (grime.rs) go over it.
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

use super::grime;
use super::wear::{Noise, Wear};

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
    /// The metal and the rust overlay (grime.rs), each with the (width, height) in texels it was
    /// computed for.
    metal: Cell<Option<(vg::ImageId, usize, usize)>>,
    rust: Cell<Option<(vg::ImageId, usize, usize)>>,
}

impl Panel {
    pub fn new(cx: &mut Context) -> Handle<'_, Self> {
        Self { metal: Cell::new(None), rust: Cell::new(None) }.build(cx, |_| {})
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
        let metal = cached(canvas, &self.metal, width, height, || {
            metal(logical_width, logical_height, width, height)
        });
        // One texel per logical px.
        let (width, height) = (logical_width.round() as usize, logical_height.round() as usize);
        let rust = cached(canvas, &self.rust, width, height, || {
            grime::rust(logical_width, logical_height, width, height)
        });

        for image in [metal, rust].into_iter().flatten() {
            let mut path = vg::Path::new();
            path.rect(bounds.x, bounds.y, bounds.w, bounds.h);
            let paint = vg::Paint::image(image, bounds.x, bounds.y, bounds.w, bounds.h, 0.0, 1.0);
            canvas.fill_path(&path, &paint);
        }
        grime::draw_screws(canvas, bounds, scale);
    }
}

/// The image in `cache` if it is `width` x `height` texels, else a new one from `pixels`.
fn cached(
    canvas: &mut Canvas,
    cache: &Cell<Option<(vg::ImageId, usize, usize)>>,
    width: usize,
    height: usize,
    pixels: impl FnOnce() -> Vec<RGBA8>,
) -> Option<vg::ImageId> {
    match cache.get() {
        Some((image, w, h)) if (w, h) == (width, height) => Some(image),
        stale => {
            if let Some((image, _, _)) = stale {
                canvas.delete_image(image);
            }
            let pixels = pixels();
            let source = Img::new(&pixels[..], width, height);
            match canvas.create_image(source, vg::ImageFlags::empty()) {
                Ok(image) => {
                    cache.set(Some((image, width, height)));
                    Some(image)
                }
                Err(err) => {
                    nih_plug::nih_error!("Failed to create a panel texture: {err:?}");
                    cache.set(None);
                    None
                }
            }
        }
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
    let mottle = Noise::new(&OCTAVES, 0x0C7A_0000, logical_width, logical_height);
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

}
