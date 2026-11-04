//! Overheads: the kit as a spaced pair of microphones above it hears it, on the
//! Master bus only (the individual outputs stay dry and centred).
//!
//! Each voice is a point source at a fixed place in the kit. From its distances
//! `d_L` and `d_R` to the two mics it gets an inter-mic time difference
//! `ITD = (d_R - d_L) / c` and a level difference `ILD = 20 log10(d_R / d_L)`
//! (1/d spreading). The Overheads amount `a` scales the geometry, not a dry/wet
//! mix (which would comb-filter the dry hit against its delayed copy):
//!
//! - the far mic hears the voice `a * |ITD|` later, the near one without delay, so
//!   no hit moves off the Groove's grid;
//! - the gains follow `r = 10^(a ILD / 20)` at constant power,
//!   `g_L = sqrt(2 r^2 / (1 + r^2))`, `g_R = sqrt(2 / (1 + r^2))`, so
//!   `g_L^2 + g_R^2 = 2` as for the centred `[x, x]`: the kit's balance holds.
//!
//! At 0 the output is exactly the mono sum: the rigid, centred machine.

use crate::NUM_VOICES;

const SPEED_OF_SOUND: f32 = 343.0;
/// Drummer's perspective, in metres: x to the drummer's right, y away from them,
/// z up. A spaced pair 90 cm apart, about 80 cm over the cymbals.
const MICS: [[f32; 3]; 2] = [[-0.45, 0.3, 1.9], [0.45, 0.3, 1.9]];
/// Where each voice is struck, in `VOICE_NAMES` order. The tambourine is not part
/// of the kit: a percussionist on the ride side balances the hi-hat and crash.
const KIT: [[f32; 3]; NUM_VOICES] = [
    [0.0, 0.4, 0.2],    // Kick: the batter head, centred
    [-0.2, 0.0, 0.65],  // Snare, between the knees
    [-0.55, 0.05, 0.9], // Hi-hat, left foot
    [-0.15, 0.35, 0.8], // High tom, on the kick
    [0.45, 0.1, 0.6],   // Low tom, floor tom on the right
    [-0.45, 0.55, 1.2], // Crash, over the hi-hat
    [0.6, 0.45, 1.05],  // Ride, over the floor tom
    [0.75, 0.0, 0.95],  // Tambourine
];

/// The voice's place in the stereo image at full Overheads.
#[derive(Clone, Copy, Debug, Default)]
struct Placement {
    /// Seconds by which the right mic hears the voice after the left one.
    itd_s: f32,
    /// Level of the left mic over the right one, in dB.
    ild_db: f32,
}

impl Placement {
    fn of(source: [f32; 3]) -> Self {
        let distance = |mic: [f32; 3]| {
            let d: f32 = source.iter().zip(mic).map(|(s, m)| (s - m) * (s - m)).sum();
            d.sqrt()
        };
        let (left, right) = (distance(MICS[0]), distance(MICS[1]));
        Self {
            itd_s: (right - left) / SPEED_OF_SOUND,
            ild_db: 20.0 * (right / left).log10(),
        }
    }
}

/// Per voice, at the current amount: gain and delay (samples) of each mic.
#[derive(Clone, Copy, Debug)]
struct Pickup {
    gain: [f32; 2],
    delay: [f32; 2],
}

/// The voice's recent samples, for the far mic's fractional delay.
#[derive(Default)]
struct History {
    buffer: Vec<f32>,
    write: usize,
}

impl History {
    fn push(&mut self, x: f32) {
        self.write = (self.write + 1) % self.buffer.len();
        self.buffer[self.write] = x;
    }

    /// The sample pushed `delay` pushes ago (fractional, 0 = the last one), by
    /// 4-point cubic Hermite interpolation: a linear one would cut the far mic's
    /// highs, by an amount depending on the fraction (the sample rate).
    fn read(&self, delay: f32) -> f32 {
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

pub struct Overheads {
    sample_rate: f32,
    placements: [Placement; NUM_VOICES],
    /// The amount `pickups` was computed for.
    amount: f32,
    pickups: [Pickup; NUM_VOICES],
    histories: [History; NUM_VOICES],
}

impl Overheads {
    pub fn new(sample_rate: f32) -> Self {
        let mut overheads = Self {
            sample_rate,
            placements: KIT.map(Placement::of),
            amount: 0.0,
            pickups: [Pickup {
                gain: [1.0; 2],
                delay: [0.0; 2],
            }; NUM_VOICES],
            histories: Default::default(),
        };
        overheads.set_sample_rate(sample_rate);
        overheads
    }

    /// Sizes the histories. Called from `initialize()` only: never on the audio
    /// thread.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        let widest = self.placements.iter().fold(0.0f32, |m, p| m.max(p.itd_s.abs()));
        // +3: the interpolation reads two samples past the delay.
        let len = (widest * sample_rate).ceil() as usize + 3;
        for history in &mut self.histories {
            history.buffer = vec![0.0; len];
            history.write = 0;
        }
        self.place(self.amount);
    }

    pub fn reset(&mut self) {
        for history in &mut self.histories {
            history.buffer.fill(0.0);
            history.write = 0;
        }
    }

    /// The stereo image of one frame of the voices.
    pub fn process(&mut self, voices: &[f32; NUM_VOICES], amount: f32) -> [f32; 2] {
        for (history, &x) in self.histories.iter_mut().zip(voices) {
            history.push(x);
        }
        if amount <= 0.0 {
            let sum: f32 = voices.iter().sum();
            return [sum; 2];
        }
        if amount != self.amount {
            self.place(amount);
        }
        let mut out = [0.0; 2];
        for (history, pickup) in self.histories.iter().zip(&self.pickups) {
            for (channel, mic) in out.iter_mut().zip(0..2) {
                *channel += pickup.gain[mic] * history.read(pickup.delay[mic]);
            }
        }
        out
    }

    fn place(&mut self, amount: f32) {
        self.amount = amount;
        for (pickup, placement) in self.pickups.iter_mut().zip(&self.placements) {
            let r2 = 10f32.powf(amount * placement.ild_db / 10.0);
            let itd = amount * placement.itd_s * self.sample_rate;
            *pickup = Pickup {
                gain: [(2.0 * r2 / (1.0 + r2)).sqrt(), (2.0 / (1.0 + r2)).sqrt()],
                delay: [(-itd).max(0.0), itd.max(0.0)],
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::{HIHAT, KICK, RIDE};

    const SR: f32 = 48_000.0;

    /// The left and right responses to a unit impulse on `voice`.
    fn impulse(voice: usize, amount: f32) -> Vec<[f32; 2]> {
        let mut overheads = Overheads::new(SR);
        (0..256)
            .map(|n| {
                let mut voices = [0.0; NUM_VOICES];
                voices[voice] = if n == 0 { 1.0 } else { 0.0 };
                overheads.process(&voices, amount)
            })
            .collect()
    }

    /// Energy-weighted arrival time (samples) and energy of one channel.
    fn arrival(response: &[[f32; 2]], channel: usize) -> (f32, f32) {
        let e: f32 = response.iter().map(|f| f[channel] * f[channel]).sum();
        let t = response.iter().enumerate().map(|(n, f)| n as f32 * f[channel] * f[channel]);
        (t.sum::<f32>() / e, e)
    }

    #[test]
    fn zero_is_the_mono_sum() {
        let mut overheads = Overheads::new(SR);
        let voices = [0.1, -0.2, 0.3, 0.05, -0.4, 0.25, 0.15, -0.05];
        let sum: f32 = voices.iter().sum();
        assert_eq!(overheads.process(&voices, 0.0), [sum; 2]);
    }

    #[test]
    fn hihat_left_ride_right_kick_centred() {
        for (voice, side) in [(HIHAT, 1.0), (RIDE, -1.0)] {
            let response = impulse(voice, 1.0);
            let ((t_l, e_l), (t_r, e_r)) = (arrival(&response, 0), arrival(&response, 1));
            let itd_ms = (t_r - t_l) / SR * 1e3;
            let ild_db = 10.0 * (e_l / e_r).log10();
            println!("voice {voice}: ITD {itd_ms:+.2} ms, ILD {ild_db:+.1} dB");
            assert!(side * itd_ms > 1.0 && side * ild_db > 2.0);
            // Near mic on time: the hit stays on the grid.
            assert_eq!(t_l.min(t_r), 0.0);
        }
        let kick = impulse(KICK, 1.0);
        assert!((kick[0][0] - kick[0][1]).abs() < 1e-3);
    }

    #[test]
    fn power_holds_at_any_amount() {
        let mut overheads = Overheads::new(SR);
        for amount in [0.1, 0.5, 1.0] {
            overheads.place(amount);
            for pickup in &overheads.pickups {
                let power = pickup.gain[0].powi(2) + pickup.gain[1].powi(2);
                assert!((power - 2.0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn far_mic_keeps_its_highs() {
        // A 6 kHz sine (cymbal range) through every fraction of a sample.
        let mut history = History { buffer: vec![0.0; 64], write: 0 };
        let w = std::f32::consts::TAU * 6_000.0 / SR;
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
    fn amount_scales_the_delay() {
        let half = arrival(&impulse(HIHAT, 0.5), 1).0;
        let full = arrival(&impulse(HIHAT, 1.0), 1).0;
        assert!((full - 2.0 * half).abs() < 0.5, "{half} {full}");
    }
}
