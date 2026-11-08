# Product Requirements Document (PRD) - Sack The Drummer

## 1. Project Overview
A multi-out VST3 drum machine plugin designed for the "Industrial Rave Rock" genre. It blends the rigid, gritty sequencing of a Roland TR-707, the heavy lo-fi weight of Shlohmo, and the explosive, distorted punk energy of Nine Inch Nails and The Prodigy.

## 2. Core Technical Specifications
- **Language & Framework:** Rust, using `nih-plug` (VST3) and `vizia` (GUI).
- **Audio Architecture:** 100% Pure DSP Synthesis. No audio samples allowed.
- **Threading Model:** Strict separation between UI Thread and Real-Time Audio Thread. Communication must be 100% lock-free (using atomics/ring-buffers). No memory allocation allowed inside the `process()` loop.
- **Routing:** 1 Master Stereo Output + 8 Individual Stereo Outputs (one per drum element) mapped for Ableton Live multi-out routing.

## 3. Drum Elements & Expressive Parameters
The plugin synthesizes 8 distinct physical drum channels. Each channel exposes to the DAW:
- **`Level`** – the channel's mix level (-32 dB to +6 dB), applied to both its individual output and its contribution to the Master bus. In the GUI it is a **fader**.
- **Exactly 3 dedicated sculpting parameters** for automated destruction and sculpting, listed below. In the GUI they are **rotary knobs**.

1. **Kick** (Analog transient core)
   - `Decay`: Controls the length of the sub-bass tail (from a short punk punk-thud to a long rave 808 sub).
   - `Drive`: Asymmetrical waveshaping distortion for mid-range rave grit.
   - `Detonate`: An unstable pitch-modulation circuit that forces the oscillator to distort itself through a chaotic FM feedback loop, creating a broken, blown-out speaker effect.

2. **Snare** (Dual-oscillator + Dense noise burst)
   - `Decay`: Controls the envelope length of both the oscillator snap and the noise tail.
   - `Garageness`: Morphs the body from a tight punk snare to a ringing, metallic, un-tuned long trash can sound (ala Metallica St. Anger).
   - `Slag/Shrapnel`: Introduces a micro-delay feedback line inside the noise generator, simulating a mechanical, shifting plate reverb or a showering of industrial metal debris.

3. **Hi-Hat** (Continuous metallic cluster / Filtered noise)
   - `Opening`: Continuous transition from an ultra-short choked tick to a wide, long, sizzling open hat.
   - `Pitch`: Shunts the internal frequencies of the metallic cluster up or down.
   - `Scraping`: Introduces an internal sample-and-hold downsampler that forces the hat to sound like it is being scraped or bitcrushed in real-time, stripping away the high-end polish for a lo-fi grit.
   - `Grab`: Speed of the foot closing the pedal on a choke step, from a slow, long hiss to a snapped chick.

4. **High Tom** (Resonant pitch-dropped triangle oscillator)
   - `Decay`: Controls the ring time of the resonant low-mid body.
   - `Tension`: Controls the depth and acceleration of the initial pitch-drop envelope.
   - `Dislocate`: A hard-sync modulation parameter that forces the waveform to restart its cycle abruptly based on an internal high-frequency clock, creating screaming, synthesized harmonic overtones.

5. **Low Tom** (Deep floor-shaking resonant oscillator)
   - `Decay`: Controls the sub-frequency decay and room simulation.
   - `Tension`: Controls pitch drop depth and low-end resonance focus.
   - `Sub-Mutate`: Drives an sub-octave square wave square-clipper into the tom’s circuit, creating a choked, blocky, industrial sub-bass roar that threatens to tear through the mix.

6. **Crash** (Chaotic FM modulation cluster + White noise)
   - `Decay`: Controls the long wash and fadeout of the cymbal.
   - `Abrasiveness`: Introduces digital dirt, analog clipping, and aggressive high-frequency bite.
   - `Grit-Buffer`: Simulates a broken vintage sampler read-error, freezing a tiny micro-window of the crash's noise and looping it erratically to create a glitchy, industrial texture.
   - `Grab`: Speed of the hand grabbing the cymbal on a choke step, from a hand barely touching it to a sharp pinch.

7. **Ride** (Inharmonic metallic FM bell simulation)
   - `Decay`: Controls the ring and decay of the metal cymbal body.
   - `Dirt`: Controls modulation depth to inject industrial, unstable harmonic overtones.
   - `Chop/Gating`: Applies an internal high-speed square-wave tremolo (audio-rate gating) to chop the tail of the ride into rhythmic, mechanical slivers.
   - `Grab`: Speed of the hand grabbing the cymbal on a choke step, from a hand barely touching it to a sharp pinch.

8. **Tambourine / Shaker Hybride** (Granular noise model)
   - `Decay`: Controls the overall decay of the shaker roll or tambourine hit.
   - `Jangle/Density`: Morphs from a loose, organic hand-shaker roll to a harsh, high-density industrial tambourine ring.
   - `Rattle-Rust`: Adds a ring-modulation circuit tuned to unstable frequencies, making the tambourine sound like it's made of rusted metal bottle caps vibrating against concrete.


## 4. Global FX & Humanization
- **Master Filters:** High-Pass Filter (HPF) and Low-Pass Filter (LPF).
- **Saturation:** Global wave-shaper/clipper for final rave crunch.
- **Overheads:** stereo image of the kit on the Master bus, as a spaced pair of overhead mics hears a fixed kit layout (drummer's perspective, see `KIT_GEOMETRY.md`): per-voice inter-mic delay and level difference. 0% = centred mono kit; individual outputs stay mono.
- **Bleed:** spill of the whole kit into each voice's close mic on the Master bus (distance, cardioid pattern, delay), heard where each close mic is placed in the image. 0% = dry; individual outputs stay dry. The kit and mic layout is documented in `KIT_GEOMETRY.md`.
- **Snare Buzz:** sympathetic buzz of the snare wires when the kick and toms are hit (the snare is not struck): coupling by distance, strongest for drums tuned near the snare's head. Heard on the snare's own output, as its mic would hear it. 0% = no buzz.
- **Groove:** two independent controls.
  - `Swing`: fixed delay of the off 16ths (straight at 0%, triplet feel at ~67%).
  - `Randomness`: humanization of timing (ahead of and behind the beat), velocity and per-hit timbre.
- **Artillery:** Macro control mapping velocity & accent dynamics to transition from a muted beat to an aggressive, heavy-hitting live punk drummer.

## 5. Sequencer & Pattern Control
- **Grid:** 16-step sequencer matrix for the 8 tracks.
- **Choke steps:** on the Hi-Hat, Crash and Ride tracks a step has 3 values, off / hit / choke (clicking cycles through them). A choke is the hand grabbing the crash or ride, or the hi-hat's two cymbals snapping shut and choking the sound into a hiss. It follows the Groove and the accents like a hit. Each of the 3 voices has a `Grab` knob for the speed of its chokes, from a hand barely touching the cymbal (or a slow foot) to a sharp pinch.
- **Roll steps:** on the Snare track a step has 3 values, off / hit / roll (clicking cycles through them). A roll step is a double stroke in 32nd notes: the main stroke on the step, then the stick's bounce halfway through the (swung) 16th, softer and so darker. Consecutive roll steps play a double-stroke ("papa-mama") roll, alternating hands (R R L L, the right hand leading each new roll). The main stroke follows the Groove and the accents like a hit; Randomness also makes the doubles uneven (slightly rushed, varied bounce gap and velocity) and gives each stick its own sound (the left hand softer, landing off-centre). A roll's dynamics are always a little uneven, even at Randomness 0 (the one exception to "0% = rigid machine"), and vary twice as much as single hits above it; a bounce is never louder than its main stroke.
- **Memory:** 4 distinct patterns (A, B, C, D) stored inside the plugin state.
- **DAW Synchronization:** State must be serialized/saved within the DAW project.
- **Pattern Recall:** Switching patterns (A to D) is triggered via incoming DAW MIDI notes (C1 = Pat A, C#1 = Pat B, D1 = Pat C, D#1 = Pat D).
