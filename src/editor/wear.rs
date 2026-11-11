//! Procedural wear: a tiny deterministic random generator, so a widget's scratches and chips
//! are the same on every frame, at every GUI scale, and differ from one widget to the next; and
//! value noise for the cached textures (metal, rust).

/// xorshift32. Seeded once per drawn element, then read in a fixed order.
pub struct Wear(u32);

impl Wear {
    pub fn new(seed: u32) -> Self {
        // Scramble close seeds apart; xorshift must never hold 0.
        let state = (seed ^ 0x85EB_CA6B).wrapping_mul(0x9E37_79B9);
        Self(if state == 0 { 1 } else { state })
    }

    /// Uniform in [0, 1).
    pub fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }

    /// Uniform in [-1, 1).
    pub fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }

    /// Uniform in [min, max).
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + self.next() * (max - min)
    }
}

/// A stable seed from a name (FNV-1a), e.g. the parameter a widget is bound to.
pub fn seed(name: &str) -> u32 {
    name.bytes().fold(0x811C_9DC5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
}

/// Value noise summed over octaves (fBm), in [-1, 1]: random values on a square lattice per
/// octave, blended between the lattice points with a smoothstep so no grid line shows.
pub struct Noise {
    /// (cell size in logical px, weight) per octave.
    octaves: &'static [(f32, f32)],
    /// Per octave: lattice points across, and their values, row by row.
    lattices: Vec<(usize, Vec<f32>)>,
}

impl Noise {
    /// Noise over `logical_width` x `logical_height` logical px. Octave `i` is seeded `seed + i`.
    pub fn new(
        octaves: &'static [(f32, f32)],
        seed: u32,
        logical_width: f32,
        logical_height: f32,
    ) -> Self {
        let lattices = octaves
            .iter()
            .enumerate()
            .map(|(octave, &(cell, _))| {
                let across = (logical_width / cell).ceil() as usize + 2;
                let down = (logical_height / cell).ceil() as usize + 2;
                let mut wear = Wear::new(seed.wrapping_add(octave as u32));
                (across, (0..across * down).map(|_| wear.signed()).collect())
            })
            .collect();
        Self { octaves, lattices }
    }

    pub fn at(&self, x: f32, y: f32) -> f32 {
        let total_weight: f32 = self.octaves.iter().map(|&(_, weight)| weight).sum();
        let sum: f32 = self
            .octaves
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

/// 0 at 0, 1 at 1, with flat ends.
pub fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_stays_in_range() {
        const OCTAVES: [(f32, f32); 3] = [(40.0, 1.0), (10.0, 0.5), (1.5, 0.25)];
        let (w, h) = (1120.0, 680.0);
        let noise = Noise::new(&OCTAVES, 7, w, h);
        for i in 0..2000 {
            let (x, y) = (i as f32 * 0.557 % w, i as f32 * 0.331 % h);
            assert!((-1.0..=1.0).contains(&noise.at(x, y)));
        }
    }

    #[test]
    fn same_seed_same_wear() {
        let (mut a, mut b) = (Wear::new(seed("Kick Level")), Wear::new(seed("Kick Level")));
        for _ in 0..100 {
            assert_eq!(a.next(), b.next());
        }
    }

    #[test]
    fn different_names_different_wear() {
        let mut a = Wear::new(seed("Kick Level"));
        let mut b = Wear::new(seed("Snare Level"));
        assert!((0..8).any(|_| a.next() != b.next()));
    }

    #[test]
    fn values_stay_in_range() {
        let mut wear = Wear::new(0);
        for _ in 0..10_000 {
            let x = wear.next();
            assert!((0.0..1.0).contains(&x));
            let y = wear.range(2.0, 5.0);
            assert!((2.0..5.0).contains(&y));
        }
    }
}
