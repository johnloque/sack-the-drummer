//! Procedural wear: a tiny deterministic random generator, so a widget's scratches and chips
//! are the same on every frame, at every GUI scale, and differ from one widget to the next.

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

#[cfg(test)]
mod tests {
    use super::*;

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
