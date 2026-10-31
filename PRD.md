# Product Requirements Document (PRD) - Sack The Drummer

## 1. Project Overview
A multi-out VST3 drum machine plugin designed for the "Industrial Rave Rock" genre. It blends the rigid, gritty sequencing of a Roland TR-707, the heavy lo-fi weight of Shlohmo, and the explosive, distorted punk energy of Nine Inch Nails and The Prodigy.

## 2. Core Technical Specifications
- **Language & Framework:** Rust, using `nih-plug` (VST3) and `vizia` (GUI).
- **Audio Architecture:** 100% Pure DSP Synthesis. No audio samples allowed.
- **Threading Model:** Strict separation between UI Thread and Real-Time Audio Thread. Communication must be 100% lock-free (using atomics/ring-buffers). No memory allocation allowed inside the `process()` loop.
- **Routing:** 1 Master Stereo Output + 8 Individual Stereo Outputs (one per drum element) mapped for Ableton Live multi-out routing.

## 3. Drum Elements & Expressive Parameters
The plugin synthesizes 8 distinct elements, each with a primary expressive parameter:
1. **Kick:** Analog transient punch. *Param:* `Drive` (Waveshaping distortion).
2. **Snare:** Noise/Oscillator mix. *Param:* `Garageness` (From tight/dry to metallic, ringing, un-tuned trash can sound ala Metallica St. Anger).
3. **Closed Hat:** Metallic noise + tight bandpass filter. *Param:* `Decay` (Tight tick to short hiss).
4. **Open Hat:** Same source as Closed Hat. *Param:* `Opening` (Smooth decay extension).
5. **High Tom:** Resonant pitch-dropped sine oscillator. *Param:* `Tension` (Pitch ring duration).
6. **Low Tom:** Deep resonant pitch-dropped oscillator. *Param:* `Tension` (Pitch ring duration).
7. **Crash:** Complex FM/Noise cluster. *Param:* `Abrasiveness` (Digital dirt/bitcrush).
8. **Ride:** Metallic FM modulation. *Param:* `Dirt` (Inharmonic modulation depth).

## 4. Global FX & Humanization
- **Master Filters:** High-Pass Filter (HPF) and Low-Pass Filter (LPF).
- **Saturation:** Global wave-shaper/clipper for final rave crunch.
- **Groove:** Swing factor combined with micro-timing randomness.
- **Artillery:** Macro control mapping velocity, accent dynamics, and soft saturation to transition from a muted beat to an aggressive, heavy-hitting live punk drummer.

## 5. Sequencer & Pattern Control
- **Grid:** 16-step sequencer matrix for the 8 tracks.
- **Memory:** 4 distinct patterns (A, B, C, D) stored inside the plugin state.
- **DAW Synchronization:** State must be serialized/saved within the DAW project.
- **Pattern Recall:** Switching patterns (A to D) is triggered via incoming DAW MIDI notes (C1 = Pat A, C#1 = Pat B, D1 = Pat C, D#1 = Pat D).
