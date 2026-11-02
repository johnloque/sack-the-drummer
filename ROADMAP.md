# Development Roadmap - Sack The Drummer

- [ ] **Phase 1: Foundation & Scaffolding**
  - [x] Initialize Cargo project with `nih-plug` and `vizia` dependencies.
  - [x] Implement `Params` structure with Level + 3 parameters per voice (32 total) and global parameters.
  - [x] Configure Multi-Bus Audio Outputs (1 Master + 8 Individual Mono/Stereo tracks).
  - [ ] Compile baseline project and verify multi-out capability in Ableton Live.

- [ ] **Phase 2: Lock-Free Sequencer Logic**
  - [x] Create internal 16-step grid structure for 4 patterns (A, B, C, D).
  - [x] Implement DAW MIDI note routing to trigger pattern switching.
  - [x] Build the atomic thread-safe communication layer between GUI state and `process()`.
  - [x] Implement host-synchronized timing (tracking song BPM and current 16th note step).

- [ ] **Phase 3: DSP Pure Synthesis Engine**
  - [x] Implement Kick (Decay/Drive/Detonate) & Snare (Decay/Garageness/Slag) DSP models.
  - [x] Implement Hi-Hat (Opening/Pitch/Scraping) & Toms (Decay/Tension/Dislocate, Sub-Mutate) DSP models.
  - [x] Implement Cymbals (Crash: Grit-Buffer, Ride: Chop) & Tambourine/Shaker (Jangle/Rattle-Rust) DSP models.
  - [ ] Implement Global FX chain (HPF/LPF, Saturation, Clipper, Room ambience, Groove, Artillery).

- [ ] **Phase 4: Vizia Retro Interface**
  - [ ] Design main layout inspired by TR-707 / Sequential Tempest (Dark industrial, orange/red LEDs).
  - [ ] Build custom interactive 16-step grid with subdivision color coding.
  - [ ] Build custom rotary knob widgets for the 3 sculpting parameters of each voice.
  - [ ] Build custom fader widgets for each voice's Level.
  - [ ] Connect GUI interaction to the lock-free audio thread layer.

- [ ] **Phase 5: Refinement & Learning Consolidation**
  - [ ] Test automation mapping in Ableton Live.
  - [ ] Profile real-time audio thread for performance optimization.
  - [ ] Complete `ABOUT_RUST.md` log detailing architecture lessons learned.
