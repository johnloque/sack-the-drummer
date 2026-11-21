//! The sound engine shared by the plugin and the offline renders: hit scheduling,
//! the 8 voices and the global FX buses.
//!
//! Everything is preallocated: `next_frame()` never allocates nor locks.

use crate::fx::{Bleed, FxChain, FxControls, Overheads};
use crate::params::SackParams;
use crate::voices::{Variation, Voices, GRAB_DEFAULT};
use crate::NUM_VOICES;

/// Hits waiting for their (swing / humanization) delay. Far more than 8 voices
/// can stack within a few milliseconds.
const MAX_PENDING: usize = 64;
/// Fade between the dry and the FX'd individual output when its toggle flips.
const FX_TOGGLE_FADE_S: f32 = 0.01;
/// Fade of a voice's Mute, short enough to feel instant without a click.
const MUTE_FADE_S: f32 = 0.01;

/// One sample of every output bus.
pub struct Frame {
    pub master: [f32; 2],
    pub outs: [[f32; 2]; NUM_VOICES],
}

#[derive(Clone, Copy, Default)]
struct PendingHit {
    voice: usize,
    velocity: f32,
    variation: Variation,
    /// A choke instead of a hit.
    choke: bool,
    /// The choke's Grab knob.
    grab: f32,
    /// Samples left before the hit starts.
    delay: u32,
}

pub struct Engine {
    voices: Voices,
    bleed: Bleed,
    overheads: Overheads,
    master_fx: FxChain,
    /// Run only while the voice's "FX on Out" toggle is on (or fading out).
    voice_fx: [FxChain; NUM_VOICES],
    /// 0 = dry individual output, 1 = through its FX chain.
    fx_mix: [f32; NUM_VOICES],
    fx_mix_step: f32,
    /// 1 = playing, 0 = muted.
    mute_gain: [f32; NUM_VOICES],
    mute_step: f32,
    pending: [PendingHit; MAX_PENDING],
    pending_len: usize,
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            voices: Voices::new(sample_rate),
            bleed: Bleed::new(sample_rate),
            overheads: Overheads::new(sample_rate),
            master_fx: FxChain::new(sample_rate),
            voice_fx: std::array::from_fn(|_| FxChain::new(sample_rate)),
            fx_mix: [0.0; NUM_VOICES],
            fx_mix_step: 1.0 / (FX_TOGGLE_FADE_S * sample_rate),
            mute_gain: [1.0; NUM_VOICES],
            mute_step: 1.0 / (MUTE_FADE_S * sample_rate),
            pending: [PendingHit::default(); MAX_PENDING],
            pending_len: 0,
        }
    }

    /// Called from `initialize()` only: may (re)allocate the FX delay lines.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.voices.set_sample_rate(sample_rate);
        self.bleed.set_sample_rate(sample_rate);
        self.overheads.set_sample_rate(sample_rate);
        self.master_fx.set_sample_rate(sample_rate);
        for chain in &mut self.voice_fx {
            chain.set_sample_rate(sample_rate);
        }
        self.fx_mix_step = 1.0 / (FX_TOGGLE_FADE_S * sample_rate);
        self.mute_step = 1.0 / (MUTE_FADE_S * sample_rate);
    }

    pub fn reset(&mut self) {
        self.voices.reset();
        self.bleed.reset();
        self.overheads.reset();
        self.master_fx.reset();
        for chain in &mut self.voice_fx {
            chain.reset();
        }
        self.fx_mix = [0.0; NUM_VOICES];
        self.mute_gain = [1.0; NUM_VOICES];
        self.pending_len = 0;
    }

    /// Starts a machine hit now.
    pub fn trigger(&mut self, voice: usize, velocity: f32) {
        self.schedule(voice, velocity, Variation::NONE, 0);
    }

    /// Starts a hit `delay` samples from now (0 = before the next frame).
    pub fn schedule(&mut self, voice: usize, velocity: f32, variation: Variation, delay: u32) {
        self.push(PendingHit {
            voice,
            velocity,
            variation,
            choke: false,
            grab: GRAB_DEFAULT,
            delay,
        });
    }

    /// Chokes a cymbal at Grab `grab`, `delay` samples from now (0 = before the
    /// next frame). The hi-hat's pedal starts closing early so the plates meet
    /// then (the latency reported for the Groove leaves room for it, unless a slow
    /// Grab closes for longer).
    pub fn schedule_choke(&mut self, voice: usize, velocity: f32, grab: f32, delay: u32) {
        let delay = delay.saturating_sub(self.voices.choke_lead(voice, velocity, grab));
        self.push(PendingHit {
            voice,
            velocity,
            variation: Variation::NONE,
            choke: true,
            grab,
            delay,
        });
    }

    fn push(&mut self, hit: PendingHit) {
        if hit.delay > 0 && self.pending_len < MAX_PENDING {
            self.pending[self.pending_len] = hit;
            self.pending_len += 1;
        } else {
            // Due now, or the queue is full: play it early rather than lose it.
            self.fire(hit);
        }
    }

    fn fire(&mut self, hit: PendingHit) {
        if hit.choke {
            self.voices.choke(hit.voice, hit.velocity, hit.grab);
        } else {
            self.voices.trigger(hit.voice, hit.velocity, hit.variation);
        }
    }

    pub fn next_frame(&mut self, params: &SackParams) -> Frame {
        self.fire_due_hits();
        let mut dry = self.voices.next_frame(params);
        // Muted before everything else, so it leaves the Master and the bleed too.
        for (voice, sample) in dry.iter_mut().enumerate() {
            let target = if params.muted(voice) { 0.0 } else { 1.0 };
            let gain = &mut self.mute_gain[voice];
            *gain = if target > *gain {
                (*gain + self.mute_step).min(1.0)
            } else {
                (*gain - self.mute_step).max(0.0)
            };
            *sample *= *gain;
        }
        let controls = FxControls::next(params);

        let mut outs = [[0.0; 2]; NUM_VOICES];
        for (voice, (out, &sample)) in outs.iter_mut().zip(&dry).enumerate() {
            let target = if params.fx_on_out(voice) { 1.0 } else { 0.0 };
            let mix = &mut self.fx_mix[voice];
            if *mix == 0.0 {
                if target == 0.0 {
                    *out = [sample; 2];
                    continue;
                }
                // Waking up: no stale tail from the last time it was on.
                self.voice_fx[voice].reset();
            }
            *mix = if target > *mix {
                (*mix + self.fx_mix_step).min(1.0)
            } else {
                (*mix - self.fx_mix_step).max(0.0)
            };
            let wet = self.voice_fx[voice].process([sample; 2], &controls);
            *out = wet.map(|w| sample + (w - sample) * *mix);
        }

        let mics = self.bleed.process(&dry, controls.bleed);
        let image = self.overheads.process(&mics, controls.overheads);
        Frame {
            master: self.master_fx.process(image, &controls),
            outs,
        }
    }

    fn fire_due_hits(&mut self) {
        let mut i = 0;
        while i < self.pending_len {
            let hit = &mut self.pending[i];
            if hit.delay == 0 {
                let hit = *hit;
                self.fire(hit);
                self.pending_len -= 1;
                self.pending[i] = self.pending[self.pending_len];
            } else {
                hit.delay -= 1;
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::{CRASH, HIHAT, KICK};

    fn engine_and_params() -> (Engine, SackParams) {
        let params = SackParams::default();
        // Outside a host nothing initializes the smoothers (the LPF would sit at 0 Hz).
        for param in [&params.hpf_cutoff, &params.lpf_cutoff, &params.master_gain] {
            param.smoothed.reset(param.value());
        }
        params.kick.level.smoothed.reset(params.kick.level.value());
        params.kick.decay.smoothed.reset(params.kick.decay.value());
        (Engine::new(48_000.0), params)
    }

    fn first_sound(engine: &mut Engine, params: &SackParams) -> usize {
        (0..10_000)
            .position(|_| engine.next_frame(params).master[0] != 0.0)
            .expect("the kick never sounded")
    }

    #[test]
    fn scheduled_hit_starts_exactly_delay_samples_later() {
        let (mut engine, params) = engine_and_params();
        engine.trigger(KICK, 1.0);
        let now = first_sound(&mut engine, &params);

        let (mut engine, params) = engine_and_params();
        engine.schedule(KICK, 1.0, Variation::NONE, 100);
        assert_eq!(first_sound(&mut engine, &params), now + 100);
    }

    #[test]
    fn scheduled_choke_waits_for_its_delay() {
        let (mut engine, params) = engine_and_params();
        engine.trigger(CRASH, 1.0);
        engine.schedule_choke(CRASH, 1.0, GRAB_DEFAULT, 100);
        for _ in 0..100 {
            engine.next_frame(&params);
        }
        assert!(!engine.voices.crash.is_grabbed(), "choked before its delay");
        engine.next_frame(&params);
        assert!(engine.voices.crash.is_grabbed());
        assert_eq!(engine.pending_len, 0);
    }

    #[test]
    fn hat_pedal_closes_ahead_of_its_step() {
        let (mut engine, _) = engine_and_params();
        let lead = engine.voices.choke_lead(HIHAT, 0.7, 0.3);
        assert!(lead > engine.voices.choke_lead(HIHAT, 0.7, GRAB_DEFAULT));
        engine.schedule_choke(HIHAT, 0.7, 0.3, 2_000);
        assert_eq!(engine.pending[0].delay, 2_000 - lead);
    }

    #[test]
    fn mute_silences_every_bus_within_its_fade() {
        let (mut engine, mut params) = engine_and_params();
        params.kick.mute = nih_plug::prelude::BoolParam::new("Kick Mute", true);
        engine.trigger(KICK, 1.0);
        let fade = (MUTE_FADE_S * 48_000.0) as usize;
        for _ in 0..fade {
            engine.next_frame(&params);
        }
        for _ in 0..4_800 {
            let frame = engine.next_frame(&params);
            assert_eq!(frame.outs[KICK], [0.0; 2]);
            assert!(frame.master[0].abs() < 1e-6, "the kick leaks into the Master");
        }
    }

    #[test]
    fn queue_never_overflows() {
        let (mut engine, _) = engine_and_params();
        for _ in 0..MAX_PENDING + 5 {
            engine.schedule(KICK, 1.0, Variation::NONE, 10);
        }
        assert_eq!(engine.pending_len, MAX_PENDING);
    }
}
