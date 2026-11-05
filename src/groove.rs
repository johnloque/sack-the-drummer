//! Groove: swing and humanization of the sequencer's hits.
//!
//! Every hit is scheduled `LATENCY_S` late, plus its swing, plus a timing offset
//! within +/- `LATENCY_S`. The plugin reports that latency to the host, which
//! compensates it: at Randomness 0 every hit lands on the grid, and humanized
//! hits can fall ahead of the beat as well as behind it.
//!
//! - Swing delays the odd 16ths by `swing * SWING_MAX * T16`: 50% (straight) to
//!   75% in MPC terms, triplet feel (66.7%) at Swing 0.67.
//! - Timing: a drummer drifts rather than rolling a die on every hit (and
//!   listeners prefer correlated deviations to white ones). The offset mixes a
//!   drift shared by the whole kit, an AR(1) process advanced once per 16th, and
//!   a white part of its own per hit, at unit variance overall, scaled to
//!   `Randomness * TIMING_SD_S`.
//! - Velocity: `v * (1 + Randomness * VELOCITY_SD * n)`. Velocity shapes every
//!   voice's tone, so this also varies the timbre from hit to hit.
//! - Timbre: per-hit pitch, decay and tone deviations at unit variance times
//!   Randomness, which each voice maps to its own depths. Drawn from their own
//!   generator, so they leave the timing and velocity sequences unchanged.
//! - Roll bounce: the second stroke of a double falls halfway through its
//!   (swung) 16th, so the 32nds swing along, at `BOUNCE_VELOCITY` times the main
//!   stroke. It follows its main stroke's timing (same hand); Randomness makes
//!   the doubles uneven: a jittered, slightly rushed gap and a varied velocity.
//! - Roll sticking: the right hand leads and consecutive roll steps alternate
//!   hands (R R L L: "papa-mama"). With Randomness, the weak (left) hand plays
//!   softer, `v * (1 - Randomness * WEAK_HAND_VELOCITY)`, and lands off-centre,
//!   `tone + Randomness * WEAK_HAND_TONE` on both strokes of its double.
//! - Roll dynamics: a roll's velocities vary more than single hits', and even at
//!   Randomness 0 (the one exception to "0 = machine": a perfectly even roll
//!   sounds like a buzzer). Both strokes are humanized as above with
//!   `max(Randomness, ROLL_MIN_RANDOMNESS) * ROLL_VELOCITY_SPREAD` instead of
//!   Randomness; their timing and timbre follow Randomness alone.
//!
//! Deterministic (seeded) and allocation-free.

use crate::voices::{Noise, Variation};

/// Reported to the host: room for the earliest humanized hit.
pub const LATENCY_S: f32 = 0.024;
const SWING_MAX: f32 = 0.5;
/// Timing standard deviation at full Randomness (a good drummer: 5-10 ms).
const TIMING_SD_S: f32 = 0.008;
/// Correlation of the shared drift from one 16th to the next, and its share of
/// the timing variance.
const DRIFT_CORRELATION: f32 = 0.9;
const DRIFT_SHARE: f32 = 0.6;
/// Relative velocity standard deviation at full Randomness.
const VELOCITY_SD: f32 = 0.15;
const MIN_VELOCITY: f32 = 0.05;
/// A roll's bounce at 3/4 of its main stroke's velocity (-2.5 dB): the stick
/// loses energy on the rebound.
const BOUNCE_VELOCITY: f32 = 0.75;
/// At full Randomness, the gap from main stroke to bounce, relative to half a
/// (swung) 16th: rushed by `BOUNCE_RUSH` on average, with a standard deviation
/// of `BOUNCE_TIMING_SD`, within +/- `BOUNCE_TIMING_MAX`.
const BOUNCE_RUSH: f32 = 0.05;
const BOUNCE_TIMING_SD: f32 = 0.08;
const BOUNCE_TIMING_MAX: f32 = 0.25;
/// Relative standard deviation of the bounce velocity at full Randomness, on top
/// of its main stroke's.
const BOUNCE_VELOCITY_SD: f32 = 0.10;
/// Randomness of a roll's velocities: never below `ROLL_MIN_RANDOMNESS` (9% /
/// 6% deviation of the main stroke / bounce at Randomness 0), and
/// `ROLL_VELOCITY_SPREAD` times a hit's above it (30% / 20% at full Randomness).
const ROLL_MIN_RANDOMNESS: f32 = 0.3;
const ROLL_VELOCITY_SPREAD: f32 = 2.0;
/// At full Randomness, the left hand's velocity drop and its `Variation::tone`
/// offset (towards the edge), in units of the per-hit deviation.
const WEAK_HAND_VELOCITY: f32 = 0.08;
const WEAK_HAND_TONE: f32 = 0.8;
/// Uniform noise in [-1, 1) has a variance of 1/3: this brings it to 1.
const UNIT_SD: f32 = 1.732_050_8;

pub fn latency_samples(sample_rate: f32) -> u32 {
    (LATENCY_S * sample_rate).round() as u32
}

/// Length of the 16th `step` (0..16) once swung, in samples: odd 16ths start
/// late and end on time.
pub fn swung_16th(step: usize, swing: f32, samples_per_16th: f32) -> f32 {
    let swing = swing * SWING_MAX;
    (if step % 2 == 1 { 1.0 - swing } else { 1.0 + swing }) * samples_per_16th
}

/// The stick playing a roll stroke (a right-handed drummer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Right,
    Left,
}

/// One stroke to schedule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub velocity: f32,
    pub variation: Variation,
    /// Samples from the step boundary.
    pub delay: u32,
}

#[derive(Debug, Clone)]
pub struct Groove {
    /// Shared drift, unit variance.
    drift: f32,
    /// Hand of the previous 16th's roll, `None` if it did not roll.
    last_hand: Option<Hand>,
    rng: Noise,
    timbre_rng: Noise,
}

impl Default for Groove {
    fn default() -> Self {
        Self {
            drift: 0.0,
            last_hand: None,
            rng: Noise::new(0x6772_6f76),
            timbre_rng: Noise::new(0x7469_6d62),
        }
    }
}

impl Groove {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advances the shared drift by one 16th.
    pub fn next_step(&mut self) {
        let a = DRIFT_CORRELATION;
        self.drift = a * self.drift + (1.0 - a * a).sqrt() * self.unit();
    }

    /// Delay of a hit on `step` (0..16) from the step boundary, in samples,
    /// latency included.
    pub fn delay(
        &mut self,
        step: usize,
        swing: f32,
        randomness: f32,
        samples_per_16th: f32,
        sample_rate: f32,
    ) -> u32 {
        let latency = LATENCY_S * sample_rate;
        let swing = if step % 2 == 1 {
            swing * SWING_MAX * samples_per_16th
        } else {
            0.0
        };
        // Within a quarter of a 16th, so a voice's hits never swap places, even
        // swung at full tempo.
        let bound = latency.min(0.25 * samples_per_16th);
        let n = DRIFT_SHARE.sqrt() * self.drift + (1.0 - DRIFT_SHARE).sqrt() * self.unit();
        let offset = (randomness * TIMING_SD_S * sample_rate * n).clamp(-bound, bound);
        (latency + swing + offset).round().max(0.0) as u32
    }

    /// Hand of this 16th's roll, `None` if it does not roll: the right hand
    /// leads, consecutive roll steps alternate. Call once per 16th (only the
    /// snare rolls).
    pub fn roll_hand(&mut self, rolling: bool) -> Option<Hand> {
        let hand = rolling.then_some(match self.last_hand {
            Some(Hand::Right) => Hand::Left,
            _ => Hand::Right,
        });
        self.last_hand = hand;
        hand
    }

    /// The main stroke and the bounce of a roll step played by `hand`, from the
    /// step's velocity (before humanization), humanized `delay` and its
    /// `swung_16th()` length.
    pub fn double_stroke(
        &mut self,
        hand: Hand,
        velocity: f32,
        delay: u32,
        randomness: f32,
        sixteenth: f32,
    ) -> [Stroke; 2] {
        let (velocity, tone) = match hand {
            Hand::Right => (velocity, 0.0),
            Hand::Left => (
                velocity * (1.0 - randomness * WEAK_HAND_VELOCITY),
                randomness * WEAK_HAND_TONE,
            ),
        };
        let dynamics = randomness.max(ROLL_MIN_RANDOMNESS) * ROLL_VELOCITY_SPREAD;
        let velocity = self.spread(velocity, dynamics * VELOCITY_SD);
        let main = Stroke {
            velocity,
            variation: self.hand_variation(tone, randomness),
            delay,
        };
        let bounce = Stroke {
            delay: delay + self.bounce_delay(randomness, sixteenth),
            velocity: self.bounce_velocity(velocity, dynamics),
            variation: self.hand_variation(tone, randomness),
        };
        [main, bounce]
    }

    /// Timbre deviations of a stroke whose stick lands `tone` off its usual spot.
    fn hand_variation(&mut self, tone: f32, randomness: f32) -> Variation {
        let variation = self.variation(randomness);
        Variation {
            tone: variation.tone + tone,
            ..variation
        }
    }

    /// Samples from a roll step's main stroke to its bounce, halfway through
    /// its `sixteenth` (swung).
    fn bounce_delay(&mut self, randomness: f32, sixteenth: f32) -> u32 {
        let jitter = if randomness > 0.0 {
            let n = self.unit();
            (randomness * (BOUNCE_TIMING_SD * n - BOUNCE_RUSH))
                .clamp(-BOUNCE_TIMING_MAX, BOUNCE_TIMING_MAX)
        } else {
            0.0
        };
        (0.5 * sixteenth * (1.0 + jitter)).round().max(1.0) as u32
    }

    /// Humanized velocity of a roll's bounce, from its main stroke's, at the
    /// roll's `dynamics` randomness: never louder than its main stroke.
    fn bounce_velocity(&mut self, velocity: f32, dynamics: f32) -> f32 {
        self.spread(velocity * BOUNCE_VELOCITY, dynamics * BOUNCE_VELOCITY_SD).min(velocity)
    }

    /// Humanized velocity of a hit.
    pub fn velocity(&mut self, velocity: f32, randomness: f32) -> f32 {
        self.spread(velocity, randomness * VELOCITY_SD)
    }

    /// `velocity` with a relative standard deviation `sd`.
    fn spread(&mut self, velocity: f32, sd: f32) -> f32 {
        if sd <= 0.0 {
            return velocity;
        }
        let n = self.unit();
        (velocity * (1.0 + sd * n)).clamp(MIN_VELOCITY, 1.0)
    }

    /// Timbre deviations of a hit.
    pub fn variation(&mut self, randomness: f32) -> Variation {
        if randomness <= 0.0 {
            return Variation::NONE;
        }
        let mut draw = || self.timbre_rng.next_sample() * UNIT_SD * randomness;
        Variation {
            pitch: draw(),
            decay: draw(),
            tone: draw(),
        }
    }

    /// Unit-variance noise.
    fn unit(&mut self) -> f32 {
        self.rng.next_sample() * UNIT_SD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    /// 16th at 120 BPM.
    const T16: f32 = SR * 60.0 / 120.0 / 4.0;

    fn mean_sd(x: &[f32]) -> (f32, f32) {
        let mean = x.iter().sum::<f32>() / x.len() as f32;
        let var = x.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / x.len() as f32;
        (mean, var.sqrt())
    }

    /// Timing offsets (s) of one hit per step over `n` steps.
    fn offsets(n: usize, swing: f32, randomness: f32) -> Vec<f32> {
        let mut groove = Groove::default();
        let latency = latency_samples(SR) as f32;
        (0..n)
            .map(|i| {
                groove.next_step();
                let d = groove.delay(i % 16, swing, randomness, T16, SR) as f32;
                (d - latency) / SR
            })
            .collect()
    }

    #[test]
    fn straight_feel_only_adds_the_latency() {
        let mut groove = Groove::default();
        for step in 0..16 {
            groove.next_step();
            assert_eq!(groove.delay(step, 0.0, 0.0, T16, SR), latency_samples(SR));
            assert_eq!(groove.velocity(0.7, 0.0), 0.7);
        }
    }

    #[test]
    fn swing_delays_the_odd_sixteenths() {
        let mut groove = Groove::default();
        let latency = latency_samples(SR);
        assert_eq!(groove.delay(0, 1.0, 0.0, T16, SR), latency);
        assert_eq!(groove.delay(1, 1.0, 0.0, T16, SR), latency + (T16 / 2.0) as u32);
        // Triplet feel: the off 16th at 2/3 of the 8th.
        let triplet = groove.delay(3, 2.0 / 3.0, 0.0, T16, SR) - latency;
        assert!((triplet as f32 - T16 / 3.0).abs() <= 1.0);
    }

    #[test]
    fn machine_bounce_lands_on_the_32nd() {
        let mut groove = Groove::default();
        assert_eq!(groove.bounce_delay(0.0, swung_16th(0, 0.0, T16)), (T16 / 2.0) as u32);
        assert_eq!(groove.bounce_velocity(0.8, 0.0), 0.8 * BOUNCE_VELOCITY);
        // Full swing: the even 16th lasts 1.5 T16, the odd one 0.5 T16.
        assert_eq!(groove.bounce_delay(0.0, swung_16th(4, 1.0, T16)), (0.75 * T16) as u32);
        assert_eq!(groove.bounce_delay(0.0, swung_16th(5, 1.0, T16)), (0.25 * T16) as u32);
    }

    #[test]
    fn humanized_doubles_are_uneven_and_rushed() {
        let mut groove = Groove::default();
        let gaps: Vec<f32> = (0..20_000)
            .map(|_| groove.bounce_delay(1.0, T16) as f32 / (0.5 * T16) - 1.0)
            .collect();
        let (mean, sd) = mean_sd(&gaps);
        println!("gap {:+.3}, sd {:.3}", mean, sd);
        assert!((mean + BOUNCE_RUSH).abs() < 0.005);
        assert!((sd - BOUNCE_TIMING_SD).abs() < 0.1 * BOUNCE_TIMING_SD);
        let v: Vec<f32> = (0..20_000).map(|_| groove.bounce_velocity(0.8, 1.0)).collect();
        let (mean, _) = mean_sd(&v);
        assert!((mean - 0.8 * BOUNCE_VELOCITY).abs() < 0.01);
    }

    #[test]
    fn rolls_alternate_hands_in_doubles() {
        let mut groove = Groove::default();
        let rolling = [true, true, true, false, true, true];
        let hands: Vec<_> = rolling.iter().map(|&r| groove.roll_hand(r)).collect();
        let (r, l) = (Some(Hand::Right), Some(Hand::Left));
        assert_eq!(hands, [r, l, r, None, r, l]);
    }

    #[test]
    fn machine_hands_sound_the_same() {
        let mut groove = Groove::default();
        for hand in [Hand::Right, Hand::Left] {
            let [main, bounce] = groove.double_stroke(hand, 0.5, 100, 0.0, T16);
            assert_eq!((main.delay, main.variation), (100, Variation::NONE));
            let bounce_delay = 100 + (T16 / 2.0) as u32;
            assert_eq!((bounce.delay, bounce.variation), (bounce_delay, Variation::NONE));
        }
    }

    #[test]
    fn rolls_vary_their_velocity_even_at_randomness_0() {
        let relative = |randomness| {
            let mut groove = Groove::default();
            let v: Vec<f32> = (0..20_000)
                .map(|_| groove.double_stroke(Hand::Right, 0.5, 0, randomness, T16)[0].velocity / 0.5)
                .collect();
            mean_sd(&v)
        };
        let (mean, sd) = relative(0.0);
        println!("Randomness 0: mean {mean:.3}, sd {sd:.3}");
        assert!((mean - 1.0).abs() < 0.01);
        assert!((sd - ROLL_MIN_RANDOMNESS * ROLL_VELOCITY_SPREAD * VELOCITY_SD).abs() < 0.01);
        let (_, sd) = relative(1.0);
        assert!((sd - ROLL_VELOCITY_SPREAD * VELOCITY_SD).abs() < 0.02, "sd {sd}");
    }

    #[test]
    fn a_bounce_is_never_louder_than_its_main_stroke() {
        let mut groove = Groove::default();
        for _ in 0..20_000 {
            let [main, bounce] = groove.double_stroke(Hand::Right, 0.5, 0, 1.0, T16);
            assert!(bounce.velocity <= main.velocity);
        }
    }

    #[test]
    fn the_weak_hand_is_softer_and_off_centre() {
        let mut groove = Groove::default();
        let mut mean = |hand| {
            let strokes: Vec<_> =
                (0..10_000).map(|_| groove.double_stroke(hand, 0.5, 0, 1.0, T16)).collect();
            let velocity = mean_sd(&strokes.iter().map(|s| s[0].velocity).collect::<Vec<_>>()).0;
            let tone = mean_sd(&strokes.iter().map(|s| s[1].variation.tone).collect::<Vec<_>>()).0;
            (velocity, tone)
        };
        let (right_velocity, right_tone) = mean(Hand::Right);
        let (left_velocity, left_tone) = mean(Hand::Left);
        assert!((right_velocity - 0.5).abs() < 0.005 && right_tone.abs() < 0.05);
        assert!((left_velocity - 0.5 * (1.0 - WEAK_HAND_VELOCITY)).abs() < 0.005);
        assert!((left_tone - WEAK_HAND_TONE).abs() < 0.05);
    }

    #[test]
    fn timing_is_centred_on_the_grid() {
        let (mean, sd) = mean_sd(&offsets(20_000, 0.0, 1.0));
        println!("mean {:.2} ms, sd {:.2} ms", mean * 1e3, sd * 1e3);
        assert!(mean.abs() < 0.001);
        assert!((sd - TIMING_SD_S).abs() < 0.2 * TIMING_SD_S);
    }

    #[test]
    fn timing_drifts_rather_than_jumps() {
        // Lag-1 correlation of successive offsets: DRIFT_SHARE * DRIFT_CORRELATION.
        let x = offsets(20_000, 0.0, 1.0);
        let (mean, sd) = mean_sd(&x);
        let lag1 = x.windows(2).map(|w| (w[0] - mean) * (w[1] - mean)).sum::<f32>()
            / ((x.len() - 1) as f32 * sd * sd);
        println!("lag-1 correlation {lag1:.2}");
        assert!((lag1 - DRIFT_SHARE * DRIFT_CORRELATION).abs() < 0.1);
    }

    #[test]
    fn hits_never_swap_places() {
        // Full swing and randomness at 200 BPM: each hit still fires after the
        // previous step's.
        let t16 = SR * 60.0 / 200.0 / 4.0;
        let mut groove = Groove::default();
        let mut last = f32::MIN;
        for i in 0..10_000 {
            groove.next_step();
            let at = i as f32 * t16 + groove.delay(i % 16, 1.0, 1.0, t16, SR) as f32;
            assert!(at > last, "step {i} at {at} before {last}");
            last = at;
        }
    }

    #[test]
    fn velocity_varies_within_range() {
        let mut groove = Groove::default();
        let v: Vec<f32> = (0..20_000).map(|_| groove.velocity(0.7, 1.0)).collect();
        let (mean, sd) = mean_sd(&v);
        assert!((mean - 0.7).abs() < 0.01);
        assert!((sd - 0.7 * VELOCITY_SD).abs() < 0.1 * 0.7 * VELOCITY_SD);
        assert!(v.iter().all(|&x| (MIN_VELOCITY..=1.0).contains(&x)));
    }

    #[test]
    fn timbre_varies_at_unit_variance_times_randomness() {
        let mut groove = Groove::default();
        assert_eq!(groove.variation(0.0), Variation::NONE);
        let draws: Vec<Variation> = (0..20_000).map(|_| groove.variation(0.5)).collect();
        for field in [|v: &Variation| v.pitch, |v: &Variation| v.decay, |v: &Variation| v.tone] {
            let (mean, sd) = mean_sd(&draws.iter().map(field).collect::<Vec<_>>());
            assert!(mean.abs() < 0.02 && (sd - 0.5).abs() < 0.02, "mean {mean} sd {sd}");
        }
    }

    #[test]
    fn timbre_leaves_timing_unchanged() {
        let mut plain = Groove::default();
        let mut varied = Groove::default();
        for step in 0..64 {
            plain.next_step();
            varied.next_step();
            varied.variation(1.0);
            let step = step % 16;
            assert_eq!(plain.delay(step, 0.5, 1.0, T16, SR), varied.delay(step, 0.5, 1.0, T16, SR));
        }
    }

    #[test]
    fn same_seed_same_feel() {
        assert_eq!(offsets(64, 0.5, 1.0), offsets(64, 0.5, 1.0));
    }
}
