//! Lock-free pattern memory and the host-synced 16th-note clock.
//!
//! Every track of every pattern is one `AtomicU32` holding 2 bits per step (a `Step`), so the GUI
//! can edit steps and the audio thread can read them without locks or allocations, and a step is
//! never seen half-changed (a hit and a choke at once).

use nih_plug::params::persist::PersistentField;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU16, AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;

use crate::voices::{can_choke, can_roll};
use crate::NUM_VOICES;

pub const NUM_STEPS: usize = 16;
pub const NUM_PATTERNS: usize = 4;
pub const PATTERN_NAMES: [&str; NUM_PATTERNS] = ["A", "B", "C", "D"];

/// MIDI note selecting pattern A. Ableton names note 36 "C1" (middle C = C3 = 60), so
/// C1, C#1, D1, D#1 select patterns A, B, C, D.
pub const PATTERN_SWITCH_BASE_NOTE: u8 = 36;

/// Maps an incoming MIDI note to a pattern index, if it is a pattern-switch note.
pub fn pattern_for_note(note: u8) -> Option<usize> {
    let idx = note.checked_sub(PATTERN_SWITCH_BASE_NOTE)? as usize;
    (idx < NUM_PATTERNS).then_some(idx)
}

/// What a track plays on one step. The hi-hat, crash and ride also have `Choke`: the hand grabs
/// the cymbal (the hat's two cymbals snap shut). The snare also has `Roll`: a double stroke in
/// 32nds, so consecutive roll steps play a "papa-mama" roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Off = 0,
    Hit = 1,
    Choke = 2,
    Roll = 3,
}

impl Step {
    fn from_bits(bits: u32) -> Self {
        match bits {
            1 => Self::Hit,
            2 => Self::Choke,
            3 => Self::Roll,
            _ => Self::Off,
        }
    }

    /// Whether `voice` can play this value.
    fn fits(self, voice: usize) -> bool {
        match self {
            Self::Off | Self::Hit => true,
            Self::Choke => can_choke(voice),
            Self::Roll => can_roll(voice),
        }
    }

    /// The next value when the step is clicked: off, hit, then choke or roll if the voice has
    /// one.
    pub fn cycled(self, voice: usize) -> Self {
        match self {
            Self::Off => Self::Hit,
            Self::Hit if can_choke(voice) => Self::Choke,
            Self::Hit if can_roll(voice) => Self::Roll,
            Self::Hit | Self::Choke | Self::Roll => Self::Off,
        }
    }
}

/// Plain-data snapshot of the bank, used only for (de)serializing the DAW project state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternState {
    pub active: u8,
    /// `tracks[pattern][voice]` hit bitmask.
    pub tracks: [[u16; NUM_VOICES]; NUM_PATTERNS],
    /// `chokes[pattern][voice]` choke bitmask. Missing in projects saved before chokes existed.
    #[serde(default)]
    pub chokes: [[u16; NUM_VOICES]; NUM_PATTERNS],
    /// `rolls[pattern][voice]` roll bitmask. Missing in projects saved before rolls existed.
    #[serde(default)]
    pub rolls: [[u16; NUM_VOICES]; NUM_PATTERNS],
    /// `accents[pattern]` step bitmask (global accent lane, TR-707 style).
    pub accents: [u16; NUM_PATTERNS],
}

/// The 4 patterns, shared between the GUI and the audio thread.
///
/// All accesses use `Relaxed` ordering: each word is independent and nothing else is published
/// through these stores, so only atomicity matters.
pub struct PatternBank {
    active: AtomicU8,
    /// `tracks[pattern][voice]`: 2 bits per step, step `n` at bits `2n..2n + 2`.
    tracks: [[AtomicU32; NUM_VOICES]; NUM_PATTERNS],
    accents: [AtomicU16; NUM_PATTERNS],
}

impl Default for PatternBank {
    fn default() -> Self {
        Self {
            active: AtomicU8::new(0),
            tracks: Default::default(),
            accents: Default::default(),
        }
    }
}

impl PatternBank {
    pub fn active_pattern(&self) -> usize {
        self.active.load(Ordering::Relaxed) as usize
    }

    pub fn set_active_pattern(&self, pattern: usize) {
        debug_assert!(pattern < NUM_PATTERNS);
        self.active.store(pattern as u8, Ordering::Relaxed);
    }

    pub fn step(&self, pattern: usize, voice: usize, step: usize) -> Step {
        let track = self.tracks[pattern][voice].load(Ordering::Relaxed);
        Step::from_bits((track >> step_shift(step)) & STEP_MASK)
    }

    pub fn accent_mask(&self, pattern: usize) -> u16 {
        self.accents[pattern].load(Ordering::Relaxed)
    }

    pub fn is_accent(&self, pattern: usize, step: usize) -> bool {
        self.accent_mask(pattern) & step_bit(step) != 0
    }

    /// Sets one step (a choke or roll on a voice without one turns it off). A compare-and-swap
    /// loop cannot lose concurrent edits to other steps.
    pub fn set_step(&self, pattern: usize, voice: usize, step: usize, value: Step) {
        let value = if value.fits(voice) { value } else { Step::Off };
        self.update_step(pattern, voice, step, |_| value);
    }

    /// What a click on the step does: see `Step::cycled`.
    pub fn cycle_step(&self, pattern: usize, voice: usize, step: usize) {
        self.update_step(pattern, voice, step, |old| old.cycled(voice));
    }

    fn update_step(&self, pattern: usize, voice: usize, step: usize, f: impl Fn(Step) -> Step) {
        let shift = step_shift(step);
        let _ = self.tracks[pattern][voice].try_update(
            Ordering::Relaxed,
            Ordering::Relaxed,
            |track| {
                let new = f(Step::from_bits((track >> shift) & STEP_MASK)) as u32;
                Some(track & !(STEP_MASK << shift) | new << shift)
            },
        );
    }

    pub fn toggle_accent(&self, pattern: usize, step: usize) {
        self.accents[pattern].fetch_xor(step_bit(step), Ordering::Relaxed);
    }

    /// Steps of one track holding `value`, as a bitmask.
    fn step_mask(&self, pattern: usize, voice: usize, value: Step) -> u16 {
        (0..NUM_STEPS)
            .filter(|&step| self.step(pattern, voice, step) == value)
            .fold(0, |mask, step| mask | step_bit(step))
    }

    pub fn snapshot(&self) -> PatternState {
        let masks =
            |value| std::array::from_fn(|p| std::array::from_fn(|v| self.step_mask(p, v, value)));
        PatternState {
            active: self.active_pattern() as u8,
            tracks: masks(Step::Hit),
            chokes: masks(Step::Choke),
            rolls: masks(Step::Roll),
            accents: std::array::from_fn(|p| self.accent_mask(p)),
        }
    }

    /// A step set in several masks of the state plays the hit, then the choke, then the roll;
    /// chokes and rolls on voices without one are dropped.
    pub fn restore(&self, state: &PatternState) {
        self.set_active_pattern((state.active as usize).min(NUM_PATTERNS - 1));
        for (p, pattern) in self.tracks.iter().enumerate() {
            for (voice, track) in pattern.iter().enumerate() {
                let masks = [
                    (Step::Hit, state.tracks[p][voice]),
                    (Step::Choke, state.chokes[p][voice]),
                    (Step::Roll, state.rolls[p][voice]),
                ];
                let word = (0..NUM_STEPS).fold(0, |word, step| {
                    let value = masks
                        .iter()
                        .find(|&&(value, mask)| mask & step_bit(step) != 0 && value.fits(voice))
                        .map_or(Step::Off, |&(value, _)| value);
                    word | (value as u32) << step_shift(step)
                });
                track.store(word, Ordering::Relaxed);
            }
        }
        for (accent, &mask) in self.accents.iter().zip(&state.accents) {
            accent.store(mask, Ordering::Relaxed);
        }
    }
}

const STEP_MASK: u32 = 0b11;

fn step_shift(step: usize) -> u32 {
    debug_assert!(step < NUM_STEPS);
    2 * step as u32
}

fn step_bit(step: usize) -> u16 {
    debug_assert!(step < NUM_STEPS);
    1 << step
}

// nih-plug calls these from the main thread when the DAW saves or loads a project, never from
// `process()`, so building a snapshot here is fine.
impl PersistentField<'_, PatternState> for PatternBank {
    fn set(&self, new_value: PatternState) {
        self.restore(&new_value);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&PatternState) -> R,
    {
        f(&self.snapshot())
    }
}

impl PersistentField<'_, PatternState> for Arc<PatternBank> {
    fn set(&self, new_value: PatternState) {
        self.as_ref().set(new_value);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&PatternState) -> R,
    {
        self.as_ref().map(f)
    }
}

/// Converts the host's musical position into sample-accurate 16th-note boundaries.
/// Owned by the audio thread only.
#[derive(Debug, Default)]
pub struct StepClock {
    /// Absolute 16th index of the last step fired, guards against host position jitter.
    last_fired: Option<i64>,
    /// Where we expect the next block to start, used to detect loops and relocations.
    expected_pos16: Option<f64>,
}

/// Step boundaries falling inside one block. Yields `(sample_offset, absolute_16th_index)`.
#[derive(Debug, Clone)]
pub struct StepIter {
    next: i64,
    end: i64,
    pos16: f64,
    samples_per_16th: f64,
    block_len: usize,
}

impl Iterator for StepIter {
    type Item = (usize, i64);

    fn next(&mut self) -> Option<Self::Item> {
        if self.next >= self.end {
            return None;
        }
        let step = self.next;
        self.next += 1;
        let offset = ((step as f64 - self.pos16) * self.samples_per_16th).round().max(0.0) as usize;
        Some((offset.min(self.block_len.saturating_sub(1)), step))
    }
}

/// Deviation from the expected position (in 16ths) treated as a jump rather than jitter.
const RELOCATE_THRESHOLD_16THS: f64 = 0.25;

impl StepClock {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Returns the steps to fire in a block of `block_len` samples starting at `pos16`
    /// (host position in 16th notes), and advances the clock past them.
    pub fn advance(&mut self, pos16: f64, samples_per_16th: f64, block_len: usize) -> StepIter {
        if let Some(expected) = self.expected_pos16 {
            if (pos16 - expected).abs() > RELOCATE_THRESHOLD_16THS {
                self.last_fired = None;
            }
        }

        let end_pos16 = pos16 + block_len as f64 / samples_per_16th;
        let mut next = pos16.ceil() as i64;
        if let Some(last) = self.last_fired {
            next = next.max(last + 1);
        }
        // Boundaries in [pos16, end_pos16): the one at end_pos16 belongs to the next block.
        let end = (end_pos16.ceil() as i64).max(next);

        if end > next {
            self.last_fired = Some(end - 1);
        }
        self.expected_pos16 = Some(end_pos16);

        StepIter {
            next,
            end,
            pos16,
            samples_per_16th,
            block_len,
        }
    }
}

/// Pattern step (0..16) for an absolute 16th index; also handles negative pre-roll positions.
pub fn pattern_step(abs_16th: i64) -> usize {
    abs_16th.rem_euclid(NUM_STEPS as i64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::{CRASH, HIHAT, KICK, RIDE, SNARE};
    use nih_plug::params::persist::{deserialize_field, serialize_field};

    #[test]
    fn pattern_switch_notes() {
        assert_eq!(pattern_for_note(35), None);
        assert_eq!(pattern_for_note(36), Some(0));
        assert_eq!(pattern_for_note(39), Some(3));
        assert_eq!(pattern_for_note(40), None);
    }

    #[test]
    fn set_and_read_steps() {
        let bank = PatternBank::default();
        bank.set_step(2, 5, 15, Step::Hit);
        bank.toggle_accent(2, 0);
        assert_eq!(bank.step(2, 5, 15), Step::Hit);
        assert_eq!(bank.step(2, 5, 14), Step::Off);
        assert_eq!(bank.step(1, 5, 15), Step::Off);
        assert!(bank.is_accent(2, 0));
        bank.set_step(2, 5, 14, Step::Choke);
        assert_eq!(bank.step(2, 5, 15), Step::Hit, "neighbour step changed");
        bank.set_step(2, 5, 15, Step::Off);
        assert_eq!(bank.step(2, 5, 15), Step::Off);
        assert_eq!(bank.step(2, 5, 14), Step::Choke);
    }

    #[test]
    fn clicks_cycle_through_the_voice_steps() {
        let bank = PatternBank::default();
        let clicks = |voice| {
            (0..4)
                .map(|_| {
                    bank.cycle_step(0, voice, 7);
                    bank.step(0, voice, 7)
                })
                .collect::<Vec<_>>()
        };
        for voice in [HIHAT, CRASH, RIDE] {
            assert_eq!(
                clicks(voice),
                [Step::Hit, Step::Choke, Step::Off, Step::Hit]
            );
        }
        assert_eq!(clicks(SNARE), [Step::Hit, Step::Roll, Step::Off, Step::Hit]);
        assert_eq!(clicks(KICK), [Step::Hit, Step::Off, Step::Hit, Step::Off]);
    }

    #[test]
    fn only_the_snare_rolls() {
        let bank = PatternBank::default();
        bank.set_step(0, KICK, 3, Step::Roll);
        assert_eq!(bank.step(0, KICK, 3), Step::Off);
        bank.set_step(0, SNARE, 3, Step::Roll);
        assert_eq!(bank.step(0, SNARE, 3), Step::Roll);
        let mut state = bank.snapshot();
        assert_eq!(state.rolls[0][SNARE], 1 << 3);
        state.rolls[0][CRASH] = 1 << 5;
        state.chokes[0][CRASH] = 1 << 5;
        state.rolls[0][KICK] = 1 << 5;
        bank.restore(&state);
        assert_eq!(bank.step(0, SNARE, 3), Step::Roll);
        assert_eq!(bank.step(0, CRASH, 5), Step::Choke);
        assert_eq!(bank.step(0, KICK, 5), Step::Off);
    }

    #[test]
    fn only_cymbals_choke() {
        let bank = PatternBank::default();
        bank.set_step(0, SNARE, 3, Step::Choke);
        assert_eq!(bank.step(0, SNARE, 3), Step::Off);
        let mut state = bank.snapshot();
        state.chokes[0][SNARE] = 1 << 3;
        state.chokes[0][CRASH] = 1 << 3;
        bank.restore(&state);
        assert_eq!(bank.step(0, SNARE, 3), Step::Off);
        assert_eq!(bank.step(0, CRASH, 3), Step::Choke);
    }

    #[test]
    fn state_roundtrip() {
        let bank = Arc::new(PatternBank::default());
        bank.set_step(0, 0, 0, Step::Hit);
        bank.set_step(3, 7, 12, Step::Hit);
        bank.set_step(3, CRASH, 15, Step::Choke);
        bank.set_step(1, SNARE, 2, Step::Roll);
        bank.toggle_accent(1, 4);
        bank.set_active_pattern(2);

        let json = bank.map(serialize_field).unwrap();
        let restored = Arc::new(PatternBank::default());
        restored.set(deserialize_field::<PatternState>(&json).unwrap());

        assert_eq!(restored.snapshot(), bank.snapshot());
        assert_eq!(restored.step(3, CRASH, 15), Step::Choke);
        assert_eq!(restored.step(1, SNARE, 2), Step::Roll);
    }

    #[test]
    fn projects_saved_before_chokes_still_load() {
        // A state as saved before the `chokes` field existed.
        let json = r#"{"active":1,"tracks":[[5,0,0,0,0,0,0,0],[0,0,0,0,0,0,0,0],
            [0,0,0,0,0,0,0,0],[0,0,0,0,0,0,0,0]],"accents":[0,0,0,0]}"#;
        let state = deserialize_field::<PatternState>(json).unwrap();
        assert_eq!(state.tracks[0][0], 0b101);
        assert_eq!(state.chokes, [[0; NUM_VOICES]; NUM_PATTERNS]);
        assert_eq!(state.rolls, [[0; NUM_VOICES]; NUM_PATTERNS]);
    }

    #[test]
    fn restore_clamps_active_pattern() {
        let bank = PatternBank::default();
        let mut state = bank.snapshot();
        state.active = 200;
        bank.restore(&state);
        assert_eq!(bank.active_pattern(), NUM_PATTERNS - 1);
    }

    fn collect(it: StepIter) -> Vec<(usize, i64)> {
        it.collect()
    }

    #[test]
    fn steps_on_boundaries_fire_once() {
        let mut clock = StepClock::default();
        // 100 samples per 16th, 256-sample blocks starting at 0.
        assert_eq!(collect(clock.advance(0.0, 100.0, 256)), [(0, 0), (100, 1), (200, 2)]);
        assert_eq!(collect(clock.advance(2.56, 100.0, 256)), [(44, 3), (144, 4), (244, 5)]);
    }

    #[test]
    fn jitter_does_not_retrigger() {
        let mut clock = StepClock::default();
        assert_eq!(collect(clock.advance(0.0, 100.0, 100)), [(0, 0)]);
        // Host reports a slightly early position: step 1 at 1.0 is still in this block.
        assert_eq!(collect(clock.advance(0.999, 100.0, 100)), [(0, 1)]);
        // ...and the next block starts slightly before 2.0 again, step 1 must not repeat.
        assert_eq!(collect(clock.advance(1.999, 100.0, 100)), [(0, 2)]);
    }

    #[test]
    fn loop_back_relocates() {
        let mut clock = StepClock::default();
        collect(clock.advance(60.0, 100.0, 400));
        // Ableton loop brace jumps back to bar start.
        assert_eq!(collect(clock.advance(0.0, 100.0, 100)), [(0, 0)]);
    }

    #[test]
    fn pattern_step_wraps() {
        assert_eq!(pattern_step(0), 0);
        assert_eq!(pattern_step(17), 1);
        assert_eq!(pattern_step(-1), 15);
    }
}
