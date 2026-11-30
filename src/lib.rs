use nih_plug::prelude::*;
use std::ops::Range;
use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::Arc;

pub mod artillery;
mod editor;
pub mod engine;
pub mod fx;
pub mod groove;
pub mod params;
pub mod sequencer;
pub mod voices;

use params::SackParams;
use sequencer::{pattern_for_note, pattern_step, Step, StepClock, NUM_STEPS};
use engine::Engine;
use groove::Groove;

/// Number of drum voices. Each voice gets its own stereo aux output.
pub const NUM_VOICES: usize = 8;

/// Display names, in output-bus order. Also used for the aux port names.
pub const VOICE_NAMES: [&str; NUM_VOICES] = [
    "Kick",
    "Snare",
    "Hi-Hat",
    "High Tom",
    "Low Tom",
    "Crash",
    "Ride",
    "Tambourine",
];

pub struct SackTheDrummer {
    params: Arc<SackParams>,
    sample_rate: f32,
    clock: StepClock,
    groove: Groove,
    engine: Engine,
    /// Pattern step currently playing (0..16), or -1 when the transport is stopped.
    /// Written by the audio thread, read by the GUI playhead in Phase 4.
    playhead: Arc<AtomicI8>,
}

impl Default for SackTheDrummer {
    fn default() -> Self {
        Self {
            params: Arc::new(SackParams::default()),
            sample_rate: 44_100.0,
            clock: StepClock::default(),
            groove: Groove::default(),
            engine: Engine::new(44_100.0),
            playhead: Arc::new(AtomicI8::new(-1)),
        }
    }
}

impl Plugin for SackTheDrummer {
    const NAME: &'static str = "Sack The Drummer";
    const VENDOR: &'static str = "johnloque";
    const URL: &'static str = "https://github.com/johnloque/sack-the-drummer";
    const EMAIL: &'static str = "michel-capot@live.fr";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Instrument: no audio input, stereo Master + 8 stereo per-voice outputs.
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[],
        aux_output_ports: &[new_nonzero_u32(2); NUM_VOICES],
        names: PortNames {
            layout: Some("Master + 8 Stereo Outs"),
            // nih-plug currently derives the main *output* name from `main_input`,
            // so set both to get "Master" in Ableton's routing menu.
            main_input: Some("Master"),
            main_output: Some("Master"),
            aux_inputs: &[],
            aux_outputs: &VOICE_NAMES,
        },
    }];

    // Notes are used for pattern switching (C1..D#1 -> A..D) in Phase 2.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.playhead.clone(),
            self.params.editor_state.clone(),
        )
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        self.engine.set_sample_rate(self.sample_rate);
        // Every hit is scheduled this late, so humanized ones can also be early.
        context.set_latency_samples(groove::latency_samples(self.sample_rate));
        true
    }

    fn reset(&mut self) {
        self.clock.reset();
        self.groove.reset();
        self.engine.reset();
        self.playhead.store(-1, Ordering::Relaxed);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let block_len = buffer.samples();
        let transport = context.transport();
        let timing = match (transport.playing, transport.pos_beats(), transport.tempo) {
            (true, Some(pos_beats), Some(bpm)) if bpm > 0.0 => {
                let samples_per_16th = self.sample_rate as f64 * 60.0 / (bpm * 4.0);
                Some((pos_beats * 4.0, samples_per_16th))
            }
            _ => None,
        };

        // MIDI events are interleaved with step boundaries by sample offset, so a
        // pattern-switch note placed on a step applies before that step plays.
        // Audio is rendered in segments between steps so each hit starts on its
        // exact sample.
        let mut next_event = context.next_event();
        let mut rendered = 0;
        match timing {
            Some((pos16, samples_per_16th)) => {
                for (offset, abs_16th) in self.clock.advance(pos16, samples_per_16th, block_len) {
                    while let Some(event) = next_event {
                        if event.timing() as usize > offset {
                            break;
                        }
                        self.handle_event(event);
                        next_event = context.next_event();
                    }
                    self.render(buffer, aux, rendered..offset);
                    rendered = offset;
                    self.fire_step(pattern_step(abs_16th), samples_per_16th as f32);
                }
            }
            None => {
                self.clock.reset();
                self.playhead.store(-1, Ordering::Relaxed);
            }
        }
        while let Some(event) = next_event {
            self.handle_event(event);
            next_event = context.next_event();
        }

        // Tails keep ringing after the transport stops.
        self.render(buffer, aux, rendered..block_len);

        ProcessStatus::Normal
    }
}

impl SackTheDrummer {
    fn handle_event(&mut self, event: NoteEvent<()>) {
        if let NoteEvent::NoteOn { note, .. } = event {
            if let Some(pattern) = pattern_for_note(note) {
                self.params.patterns.set_active_pattern(pattern);
            }
        }
    }

    fn fire_step(&mut self, step: usize, samples_per_16th: f32) {
        debug_assert!(step < NUM_STEPS);
        self.playhead.store(step as i8, Ordering::Relaxed);

        let bank = &self.params.patterns;
        let pattern = bank.active_pattern();
        let velocity =
            artillery::hit_velocity(bank.is_accent(pattern, step), self.params.artillery.value());
        let swing = self.params.swing.value();
        let randomness = self.params.randomness.value();
        self.groove.next_step();
        // Only the snare rolls: one pair of hands is enough.
        let rolling = (0..NUM_VOICES).any(|voice| bank.step(pattern, voice, step) == Step::Roll);
        let hand = self.groove.roll_hand(rolling);
        for voice in 0..NUM_VOICES {
            let kind = bank.step(pattern, voice, step);
            if kind == Step::Off {
                continue;
            }
            // A choke is humanized like a hit: the hand lands late or early too.
            let delay =
                self.groove.delay(step, swing, randomness, samples_per_16th, self.sample_rate);
            match (kind, hand) {
                // A roll humanizes its own velocities.
                (Step::Roll, Some(hand)) => {
                    let sixteenth = groove::swung_16th(step, swing, samples_per_16th);
                    let strokes =
                        self.groove.double_stroke(hand, velocity, delay, randomness, sixteenth);
                    for stroke in strokes {
                        self.engine.schedule(voice, stroke.velocity, stroke.variation, stroke.delay);
                    }
                }
                (Step::Choke, _) => {
                    let velocity = self.groove.velocity(velocity, randomness);
                    let grab = self.params.grab(voice);
                    self.engine.schedule_choke(voice, velocity, grab, delay);
                }
                _ => {
                    let velocity = self.groove.velocity(velocity, randomness);
                    let variation = self.groove.variation(randomness);
                    self.engine.schedule(voice, velocity, variation, delay);
                }
            }
        }
    }

    /// Writes every output bus over the range: host buffers are not guaranteed to
    /// be zeroed.
    fn render(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, range: Range<usize>) {
        let master = buffer.as_slice();
        for i in range {
            let frame = self.engine.next_frame(&self.params);
            for (voice_bus, out) in aux.outputs.iter_mut().zip(&frame.outs) {
                for (channel, &sample) in voice_bus.as_slice().iter_mut().zip(out) {
                    channel[i] = sample;
                }
            }
            for (channel, &sample) in master.iter_mut().zip(&frame.master) {
                channel[i] = sample;
            }
        }
    }
}

// Like the VST3 class ID, the CLAP ID is saved in projects: never change it after a release.
impl ClapPlugin for SackTheDrummer {
    const CLAP_ID: &'static str = "com.johnloque.sack-the-drummer";
    const CLAP_DESCRIPTION: Option<&'static str> = Some(env!("CARGO_PKG_DESCRIPTION"));
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> =
        Some("https://github.com/johnloque/sack-the-drummer/issues");
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::DrumMachine,
        ClapFeature::Drum,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for SackTheDrummer {
    const VST3_CLASS_ID: [u8; 16] = *b"SackTheDrummer01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}

nih_export_clap!(SackTheDrummer);
nih_export_vst3!(SackTheDrummer);
