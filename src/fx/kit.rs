//! The virtual kit's fixed geometry and microphones, shared by the Overheads and
//! the Bleed. `KIT_GEOMETRY.md` documents it, with the delays and levels it gives.
//!
//! Drummer's perspective, in metres: x to the drummer's right, y away from them
//! (towards the audience), z up; origin on the floor under the snare's front edge.

use crate::voices::KICK;
use crate::NUM_VOICES;

pub(super) const SPEED_OF_SOUND: f32 = 343.0;

/// Where each voice is struck, in `VOICE_NAMES` order. The tambourine is not part
/// of the kit: a percussionist on the ride side balances the hi-hat and crash.
pub(super) const SOURCES: [[f32; 3]; NUM_VOICES] = [
    [0.0, 0.4, 0.2],    // Kick: the batter head, centred
    [-0.2, 0.0, 0.65],  // Snare, between the knees
    [-0.55, 0.05, 0.9], // Hi-hat, left foot
    [-0.15, 0.35, 0.8], // High tom, on the kick
    [0.45, 0.1, 0.6],   // Low tom, floor tom on the right
    [-0.45, 0.55, 1.2], // Crash, over the hi-hat
    [0.6, 0.45, 1.05],  // Ride, over the floor tom
    [0.75, 0.0, 0.95],  // Tambourine
];

/// Spaced pair (L, R) of omni overheads, 90 cm apart, about 80 cm over the cymbals.
pub(super) const OVERHEADS: [[f32; 3]; 2] = [[-0.45, 0.3, 1.9], [0.45, 0.3, 1.9]];

/// One cardioid close mic per voice, aimed at its source.
pub(super) const CLOSE_MICS: [[f32; 3]; NUM_VOICES] = [
    [0.0, 0.55, 0.2],     // Kick: inside the shell, facing the beater
    [-0.1, -0.1, 0.75],   // Snare: over the near rim, away from the hi-hat
    [-0.55, 0.05, 1.05],  // Hi-hat: over the top cymbal
    [-0.15, 0.25, 0.92],  // High tom: over the near rim
    [0.45, 0.0, 0.72],    // Low tom: over the near rim
    [-0.45, 0.55, 1.5],   // Crash: spot mic over the cymbal
    [0.6, 0.45, 1.35],    // Ride: spot mic over the cymbal
    [0.75, 0.0, 1.25],    // Tambourine: over the player's hands
];

/// What the kick's shell keeps out of its inside mic (-12 dB).
const KICK_ISOLATION: f32 = 0.25;

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()
}

/// Distance of close mic `mic` to its own voice.
pub(super) fn close_mic_distance(mic: usize) -> f32 {
    distance(SOURCES[mic], CLOSE_MICS[mic])
}

/// How close mic `mic` hears voice `source`, against its own voice: gain
/// `(r / d) * (1 + cos θ) / 2` (1/d spreading, cardioid pattern), and delay
/// `(d - r) / c` in seconds, with `r` and `d` the mic's distances to its own
/// voice and to `source`, and `θ` the angle off its axis.
pub(super) fn close_mic_pickup(mic: usize, source: usize) -> (f32, f32) {
    if mic == source {
        return (1.0, 0.0);
    }
    let at = CLOSE_MICS[mic];
    let axis: [f32; 3] = std::array::from_fn(|k| SOURCES[mic][k] - at[k]);
    let toward: [f32; 3] = std::array::from_fn(|k| SOURCES[source][k] - at[k]);
    let (r, d) = (close_mic_distance(mic), distance(SOURCES[source], at));
    let cos = axis.iter().zip(toward).map(|(a, b)| a * b).sum::<f32>() / (r * d);
    let isolation = if mic == KICK { KICK_ISOLATION } else { 1.0 };
    let gain = r / d * (1.0 + cos) / 2.0 * isolation;
    (gain, ((d - r) / SPEED_OF_SOUND).max(0.0))
}

/// A voice's recent samples, read at fractional delays.
#[derive(Default)]
pub(super) struct History {
    buffer: Vec<f32>,
    write: usize,
}

impl History {
    /// Room for delays up to `max_delay` samples. Never on the audio thread.
    pub(super) fn allocate(&mut self, max_delay: f32) {
        // +3: the interpolation reads two samples past the delay.
        self.buffer = vec![0.0; max_delay.ceil() as usize + 3];
        self.write = 0;
    }

    pub(super) fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.write = 0;
    }

    pub(super) fn push(&mut self, x: f32) {
        self.write = (self.write + 1) % self.buffer.len();
        self.buffer[self.write] = x;
    }

    /// The sample pushed `delay` pushes ago (fractional, 0 = the last one), by
    /// 4-point cubic Hermite interpolation: a linear one would cut the highs, by an
    /// amount depending on the fraction (the sample rate).
    pub(super) fn read(&self, delay: f32) -> f32 {
        let len = self.buffer.len();
        let delay = delay.clamp(0.0, (len - 3) as f32);
        let whole = delay as usize;
        let t = delay - whole as f32;
        let at = |back: usize| self.buffer[(self.write + len - back) % len];
        // One sample newer than the read point (none past the last push), then older.
        let newer = at(whole.saturating_sub(1));
        let (y0, y1, y2) = (at(whole), at(whole + 1), at(whole + 2));
        let c1 = 0.5 * (y1 - newer);
        let c2 = newer - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
        let c3 = 0.5 * (y2 - newer) + 1.5 * (y0 - y1);
        ((c3 * t + c2) * t + c1) * t + y0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::{HIHAT, SNARE};

    #[test]
    fn interpolation_keeps_the_highs() {
        // A 6 kHz sine (cymbal range) through every tenth of a sample.
        let sr = 48_000.0;
        let mut history = History::default();
        history.allocate(61.0);
        let w = std::f32::consts::TAU * 6_000.0 / sr;
        let mut worst = 0.0f32;
        for n in 0..4_000 {
            history.push((w * n as f32).sin());
            if n > 64 {
                let delay = 10.0 + (n % 10) as f32 / 10.0;
                let ideal = (w * (n as f32 - delay)).sin();
                worst = worst.max((history.read(delay) - ideal).abs());
            }
        }
        println!("worst error {worst:.4}");
        assert!(worst < 0.03);
    }

    #[test]
    fn pickups_match_the_documented_table() {
        let db = |mic, source| 20.0 * close_mic_pickup(mic, source).0.log10();
        let documented = [(SNARE, HIHAT, -11.5), (HIHAT, SNARE, -12.2), (KICK, SNARE, -27.1)];
        for (mic, source, expected) in documented {
            let level = db(mic, source);
            assert!((level - expected).abs() < 0.1, "{mic} <- {source}: {level}");
        }
        assert_eq!(close_mic_pickup(SNARE, SNARE), (1.0, 0.0));
    }
}
