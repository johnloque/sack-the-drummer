//! Bleed: what each voice's close mic picks up from the rest of the kit, on the
//! Master bus only (the individual outputs stay the dry voices).
//!
//! Mic `j` hears `m_j(t) = x_j(t) + b * sum over i != j of g_ji * x_i(t - τ_ji)`,
//! with `g_ji` and `τ_ji` from the kit's geometry (`kit.rs`, `KIT_GEOMETRY.md`):
//! 1/d spreading, cardioid pattern, the kick's shell, and the extra path length
//! against the mic's own voice, so the direct hits stay on the grid. The Bleed
//! amount `b` scales the gains only: the delays, and the comb filtering of each
//! voice against its own spill, are the sound of bleed.
//!
//! Proximity effect: a cardioid at `r` from its voice boosts it by 6 dB/octave
//! below `c / (2π r)` (~360 Hz at 15 cm), and not the far spill. The voices stand
//! for the close sound, so the spill gets the opposite: a first-order high-pass at
//! that frequency. Without it the spill, nearly in phase at low frequencies, would
//! pile up some 7 dB of low end on every voice.
//!
//! At 0 the mics are exactly the voices: the dry machine.

use std::f32::consts::TAU;

use super::kit::{close_mic_distance, close_mic_pickup, History, SPEED_OF_SOUND};
use crate::voices::HighPass;
use crate::NUM_VOICES;

pub struct Bleed {
    /// `[mic][source]`: gain at full Bleed (0 on its own voice) and delay (s).
    gains: [[f32; NUM_VOICES]; NUM_VOICES],
    delays_s: [[f32; NUM_VOICES]; NUM_VOICES],
    /// The same delays, in samples.
    delays: [[f32; NUM_VOICES]; NUM_VOICES],
    histories: [History; NUM_VOICES],
    /// Per mic: the spill's proximity-effect high-pass.
    proximity: [HighPass; NUM_VOICES],
}

impl Bleed {
    pub fn new(sample_rate: f32) -> Self {
        let pickups: [[(f32, f32); NUM_VOICES]; NUM_VOICES] = std::array::from_fn(|mic| {
            std::array::from_fn(|source| {
                if mic == source {
                    (0.0, 0.0)
                } else {
                    close_mic_pickup(mic, source)
                }
            })
        });
        let mut bleed = Self {
            gains: pickups.map(|row| row.map(|p| p.0)),
            delays_s: pickups.map(|row| row.map(|p| p.1)),
            delays: [[0.0; NUM_VOICES]; NUM_VOICES],
            histories: Default::default(),
            proximity: Default::default(),
        };
        bleed.set_sample_rate(sample_rate);
        bleed
    }

    /// Sizes the histories. Called from `initialize()` only: never on the audio
    /// thread.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.delays = self.delays_s.map(|row| row.map(|s| s * sample_rate));
        let longest = self.delays.iter().flatten().fold(0.0f32, |m, &d| m.max(d));
        for history in &mut self.histories {
            history.allocate(longest);
        }
        for (mic, hp) in self.proximity.iter_mut().enumerate() {
            hp.set(SPEED_OF_SOUND / (TAU * close_mic_distance(mic)), sample_rate);
        }
    }

    pub fn reset(&mut self) {
        self.histories.iter_mut().for_each(History::clear);
        self.proximity.iter_mut().for_each(HighPass::reset);
    }

    /// The close mics' signals for one frame of the voices.
    pub fn process(&mut self, voices: &[f32; NUM_VOICES], amount: f32) -> [f32; NUM_VOICES] {
        for (history, &x) in self.histories.iter_mut().zip(voices) {
            history.push(x);
        }
        if amount <= 0.0 {
            return *voices;
        }
        let mut mics = *voices;
        let paths = self.gains.iter().zip(&self.delays).zip(&mut self.proximity);
        for (mic, ((gains, delays), proximity)) in mics.iter_mut().zip(paths) {
            let mut spill = 0.0;
            for ((history, &gain), &delay) in self.histories.iter().zip(gains).zip(delays) {
                if gain > 0.0 {
                    spill += gain * history.read(delay);
                }
            }
            *mic += amount * proximity.process(spill);
        }
        mics
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::{HIHAT, KICK, SNARE};

    const SR: f32 = 48_000.0;

    /// Every mic's response to a unit impulse on `voice`.
    fn impulse(voice: usize, amount: f32) -> Vec<[f32; NUM_VOICES]> {
        let mut bleed = Bleed::new(SR);
        (0..512)
            .map(|n| {
                let mut voices = [0.0; NUM_VOICES];
                voices[voice] = if n == 0 { 1.0 } else { 0.0 };
                bleed.process(&voices, amount)
            })
            .collect()
    }

    #[test]
    fn zero_is_the_dry_kit() {
        let mut bleed = Bleed::new(SR);
        let voices = [0.1, -0.2, 0.3, 0.05, -0.4, 0.25, 0.15, -0.05];
        for _ in 0..300 {
            assert_eq!(bleed.process(&voices, 0.0), voices);
        }
    }

    #[test]
    fn own_voice_is_untouched() {
        let response = impulse(SNARE, 1.0);
        assert_eq!(response[0][SNARE], 1.0);
        assert!(response[1..].iter().all(|m| m[SNARE] == 0.0));
    }

    /// Level (dB) of a sine on `source` in the `mic` signal, against the sine.
    fn spill_db(mic: usize, source: usize, hz: f32) -> f32 {
        let mut bleed = Bleed::new(SR);
        let w = TAU * hz / SR;
        let (mut power, n) = (0.0, SR as usize);
        for i in 0..2 * n {
            let mut voices = [0.0; NUM_VOICES];
            voices[source] = (w * i as f32).sin();
            let out = bleed.process(&voices, 1.0)[mic];
            if i >= n {
                power += out * out;
            }
        }
        10.0 * (2.0 * power / n as f32).log10()
    }

    #[test]
    fn hihat_spills_into_the_snare_mic_late_and_low() {
        let response = impulse(HIHAT, 1.0);
        let (gain, delay_s) = close_mic_pickup(SNARE, HIHAT);
        let loudest = (0..response.len())
            .max_by(|&a, &b| response[a][SNARE].abs().total_cmp(&response[b][SNARE].abs()))
            .unwrap();
        let level = spill_db(SNARE, HIHAT, 4_000.0);
        println!("hi-hat in the snare mic: {level:.1} dB at {:.2} ms", loudest as f32 / SR * 1e3);
        assert!((loudest as f32 - delay_s * SR).abs() <= 1.0);
        assert!((level - 20.0 * gain.log10()).abs() < 0.5);
        // The kick's shell keeps the hi-hat out far better.
        assert!(spill_db(KICK, HIHAT, 4_000.0) < level - 15.0);
    }

    #[test]
    fn spill_lacks_the_proximity_bass() {
        // First-order high-pass at ~340 Hz for the snare mic (17 cm): -17 dB at 50 Hz.
        let (low, high) = (spill_db(SNARE, KICK, 50.0), spill_db(SNARE, KICK, 4_000.0));
        println!("kick in the snare mic: {low:.1} dB at 50 Hz, {high:.1} dB at 4 kHz");
        assert!(high - low > 15.0);
    }

    #[test]
    fn amount_scales_the_spill() {
        let peak =
            |amount| impulse(HIHAT, amount).iter().fold(0.0f32, |m, f| m.max(f[SNARE].abs()));
        assert!((peak(0.5) / peak(1.0) - 0.5).abs() < 1e-5);
    }
}
