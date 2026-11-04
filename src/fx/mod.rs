//! Global FX: the chain that colours the Master bus and, one instance per voice,
//! the individual outputs whose "FX on Out" toggle is on.
//!
//! Order: Room -> Saturation -> Clipper -> HPF -> LPF -> Master Gain. The Master
//! chain is fed by the kit as its mics hear it: the close mics with their Bleed,
//! placed in the Overheads' stereo image.

mod bleed;
mod filter;
pub(crate) mod kit;
mod overheads;
mod room;
mod shaper;

use crate::params::SackParams;
use filter::{Butterworth4, FilterMode};
pub use bleed::Bleed;
pub use overheads::Overheads;
use room::Room;
use shaper::Shaper;

/// The global FX parameters for one sample. Read once per sample and shared by
/// the Master chain and every per-voice chain, so each smoother advances once.
#[derive(Clone, Copy, Debug)]
pub struct FxControls {
    pub hpf_hz: f32,
    pub lpf_hz: f32,
    pub saturation: f32,
    pub clipper: f32,
    pub room_amount: f32,
    pub room_size: f32,
    pub gain: f32,
    /// Master only: the per-voice chains take a single voice, dry and centred.
    pub bleed: f32,
    pub overheads: f32,
}

impl FxControls {
    pub fn next(params: &SackParams) -> Self {
        Self {
            hpf_hz: params.hpf_cutoff.smoothed.next(),
            lpf_hz: params.lpf_cutoff.smoothed.next(),
            saturation: params.saturation.smoothed.next(),
            clipper: params.clipper.smoothed.next(),
            room_amount: params.room_amount.smoothed.next(),
            room_size: params.room_size.smoothed.next(),
            gain: params.master_gain.smoothed.next(),
            bleed: params.bleed.smoothed.next(),
            overheads: params.overheads.smoothed.next(),
        }
    }
}

/// One stereo instance of the global FX chain.
pub struct FxChain {
    sample_rate: f32,
    room: Room,
    /// Saturation and clipper, sharing one 4x oversampled domain.
    shaper: Shaper,
    hpf: Butterworth4,
    lpf: Butterworth4,
}

impl FxChain {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            room: Room::new(sample_rate),
            shaper: Shaper::new(sample_rate),
            hpf: Butterworth4::new(FilterMode::HighPass),
            lpf: Butterworth4::new(FilterMode::LowPass),
        }
    }

    /// Sizes the Room's delay lines. Called from `initialize()` only: never on
    /// the audio thread.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.room.set_sample_rate(sample_rate);
        self.shaper.set_sample_rate(sample_rate);
        self.reset();
    }

    /// Clears every tail, without reallocating.
    pub fn reset(&mut self) {
        self.room.reset();
        self.shaper.reset();
        self.hpf.reset();
        self.lpf.reset();
    }

    pub fn process(&mut self, input: [f32; 2], controls: &FxControls) -> [f32; 2] {
        let x = self.room.process(input, controls.room_amount, controls.room_size);
        let x = self.shaper.process(x, controls.saturation, controls.clipper);
        let x = self.hpf.process(x, controls.hpf_hz, self.sample_rate);
        let x = self.lpf.process(x, controls.lpf_hz, self.sample_rate);
        x.map(|x| x * controls.gain)
    }
}
