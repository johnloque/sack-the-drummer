# Development Roadmap - Sack The Drummer

- [ ] **Phase 1: Foundation & Scaffolding**
  - [ ] Initialize Cargo project with `nih-plug` and `vizia` dependencies.
  - [ ] Implement `Params` structure with all 8 voice parameters and global parameters.
  - [ ] Configure Multi-Bus Audio Outputs (1 Master + 8 Individual Mono/Stereo tracks).
  - [ ] Compile baseline project and verify multi-out capability in Ableton Live.

- [ ] **Phase 2: Lock-Free Sequencer Logic**
  - [ ] Create internal 16-step grid structure for 4 patterns (A, B, C, D).
  - [ ] Implement DAW MIDI note routing to trigger pattern switching.
  - [ ] Build the atomic thread-safe communication layer between GUI state and `process()`.
  - [ ] Implement host-synchronized timing (tracking song BPM and current 16th note step).

- [ ] **Phase 3: DSP Pure Synthesis Engine**
  - [ ] Implement Kick (Drive) & Snare (Garageness) DSP models.
  - [ ] Implement Hi-Hats (Closed/Open) & Toms (High/Low) DSP models.
  - [ ] Implement Cymbals (Crash/Ride) & Tambourine DSP models.
  - [ ] Implement Global FX chain (HPF/LPF, Saturation, Groove, Artillery).

- [ ] **Phase 4: Vizia Retro Interface**
  - [ ] Design main layout inspired by TR-707 / Sequential Tempest (Dark industrial, orange/red LEDs).
  - [ ] Build custom interactive 16-step grid with subdivision color coding.
  - [ ] Build custom rotary knob widgets for voice parameters.
  - [ ] Connect GUI interaction to the lock-free audio thread layer.

- [ ] **Phase 5: Refinement & Learning Consolidation**
  - [ ] Test automation mapping in Ableton Live.
  - [ ] Profile real-time audio thread for performance optimization.
  - [ ] Complete `ABOUT_RUST.md` log detailing architecture lessons learned.
