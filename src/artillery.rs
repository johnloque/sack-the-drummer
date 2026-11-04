//! Artillery: one macro from a soft, muted player to a heavy-hitting punk drummer.
//! At 50% (the default) it changes nothing: normal hits at 0.7, accents at 1.0.
//!
//! Loudness and accents are heard as level ratios, and every voice's level goes
//! roughly as a power of the velocity, so both laws are geometric: linear in dB.
//!
//! - Accent dynamics: the accent/normal contrast falls linearly in dB, from
//!   `2 * MACHINE_CONTRAST_DB` (x2.04) at 0% through the machine's 1.0 / 0.7 at 50%
//!   to none at 100%, where every hit is flat out.
//! - Force: the accents rise from `SOFTEST_ACCENT` at 0% to 1.0 at 50%, then stay
//!   there; the normal hits are the accent over the contrast. Velocity shapes every
//!   voice's tone, so a soft player sounds darker and rounder, not only quieter.

/// Accent velocity at 0%.
const SOFTEST_ACCENT: f32 = 0.45;
/// Normal hit velocity of the machine (accents at 1.0), at 50%.
const MACHINE_NORMAL: f32 = 0.7;

/// Velocity of a sequencer hit.
pub fn hit_velocity(accent: bool, artillery: f32) -> f32 {
    let a = artillery.clamp(0.0, 1.0);
    let accent_velocity = SOFTEST_ACCENT.powf(1.0 - (2.0 * a).min(1.0));
    if accent {
        accent_velocity
    } else {
        // Contrast 1 / MACHINE_NORMAL at 50%, its square at 0%, 1 at 100%.
        accent_velocity * MACHINE_NORMAL.powf(2.0 * (1.0 - a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn default_changes_nothing() {
        assert_eq!(hit_velocity(false, 0.5), MACHINE_NORMAL);
        assert_eq!(hit_velocity(true, 0.5), 1.0);
    }

    #[test]
    fn force_rises_and_flattens_out() {
        let mut last = (0.0, 0.0);
        for i in 0..=20 {
            let a = i as f32 / 20.0;
            let (normal, accent) = (hit_velocity(false, a), hit_velocity(true, a));
            assert!(normal > last.0 && accent >= last.1, "falls at {a}");
            assert!(accent >= normal && accent <= 1.0);
            last = (normal, accent);
        }
        assert_eq!(hit_velocity(true, 0.0), SOFTEST_ACCENT);
        assert!((hit_velocity(false, 0.0) - 0.2205).abs() < 1e-4);
        assert_eq!((hit_velocity(false, 1.0), hit_velocity(true, 1.0)), (1.0, 1.0));
    }

    #[test]
    fn contrast_falls_linearly_in_db() {
        let contrast = |a: f32| db(hit_velocity(true, a) / hit_velocity(false, a));
        let full = 2.0 * db(1.0 / MACHINE_NORMAL);
        for i in 0..=20 {
            let a = i as f32 / 20.0;
            assert!((contrast(a) - full * (1.0 - a)).abs() < 1e-3, "{a}: {}", contrast(a));
        }
    }

    #[test]
    fn accents_rise_linearly_in_db() {
        // Equal steps in dB over the lower half, where the accents still rise.
        let step = |a: f32| db(hit_velocity(true, a + 0.1)) - db(hit_velocity(true, a));
        assert!((step(0.0) - step(0.4)).abs() < 1e-3);
    }
}
