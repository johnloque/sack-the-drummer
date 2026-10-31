use nih_plug::prelude::*;
use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::Arc;

pub mod params;
pub mod sequencer;

use params::SackParams;
use sequencer::{pattern_for_note, pattern_step, StepClock, NUM_STEPS};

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
            playhead: Arc::new(AtomicI8::new(-1)),
        }
    }
}

impl Plugin for SackTheDrummer {
    const NAME: &'static str = "Sack The Drummer";
    const VENDOR: &'static str = "johnloque";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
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

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        // Phase 3: preallocate voice/DSP state here (never in `process()`).
        true
    }

    fn reset(&mut self) {
        self.clock.reset();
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
        let mut next_event = context.next_event();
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
                    self.fire_step(pattern_step(abs_16th), offset);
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

        // Output buffers are not guaranteed to be zeroed by the host.
        for channel in buffer.as_slice() {
            channel.fill(0.0);
        }
        for voice_bus in aux.outputs.iter_mut() {
            for channel in voice_bus.as_slice() {
                channel.fill(0.0);
            }
        }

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

    fn fire_step(&mut self, step: usize, _offset: usize) {
        debug_assert!(step < NUM_STEPS);
        self.playhead.store(step as i8, Ordering::Relaxed);

        let bank = &self.params.patterns;
        let pattern = bank.active_pattern();
        let _accent = bank.is_accent(pattern, step);
        for voice in 0..NUM_VOICES {
            if bank.is_step_on(pattern, voice, step) {
                // Phase 3: trigger `voice` at sample `_offset` with `_accent`.
            }
        }
    }
}

impl Vst3Plugin for SackTheDrummer {
    const VST3_CLASS_ID: [u8; 16] = *b"SackTheDrummer01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}

nih_export_vst3!(SackTheDrummer);
