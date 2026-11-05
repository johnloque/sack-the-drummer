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
  - [x] Implement Global FX chain (HPF/LPF, Saturation, Clipper, Room ambience, Groove, Artillery).
  - [ ] Realism layer (always optional: every control at 0% keeps the rigid, dry TR-707 machine).
    - [x] Audit velocity -> timbre mapping per voice (Kick, Crash, Ride first): velocity must shape the tone, not only the gain.
    - [x] Groove: Swing + Humanize on 3 axes (micro-timing, velocity, per-hit timbre variation as the synthesis "round robin": seeded jitter on pitch/decay/filter at each trigger).
    - [x] Kit stereo image / Overheads on the Master bus: fixed kit geometry -> per-voice pan + inter-mic delays, one global amount knob. Mic bleed (Master only, individual outs stay clean) may share the same geometric model.
    - [x] Snare sympathetic buzz: snare wires excited by Kick and Toms hits.
    - [x] Choke steps: 3-state steps (off / hit / choke) on the Hi-Hat, Crash and Ride tracks.
      - [x] Lock-free 3-state step storage, saved with the project (older projects still load).
      - [x] Crash hand grab.
      - [x] Ride hand grab.
      - [x] Hi-Hat closing (both cymbals snapping shut, choked into a hiss).
      - [x] `Grab` knob on the 3 voices: speed of the choke (x4 slower to x4 faster).
      - [x] Hi-Hat: schedule a slow pedal close from the previous step (lookahead), so
        the chick stays on the grid when the closing outlasts the 24 ms latency.
    - [x] Snare roll steps: 3-state steps (off / hit / roll) on the Snare track, a double-stroke
      roll ("papa-mama") in 32nd notes.
      - [x] Lock-free roll step storage, saved with the project (older projects still load).
      - [x] Double stroke: the main stroke on the grid, its bounce one swung 32nd later, softer;
        uneven doubles with Randomness.
      - [x] Hand alternation (R R L L) across consecutive roll steps, each stick its own sound.

- [ ] **Phase 4: Vizia Retro Interface**
  - [ ] Design main layout inspired by TR-707 / Sequential Tempest (Dark industrial, orange/red LEDs).
  - [ ] Build custom interactive 16-step grid with subdivision color coding.
  - [ ] Build custom rotary knob widgets for the 3 sculpting parameters of each voice (+ Grab on Hi-Hat, Crash, Ride).
  - [ ] Build custom fader widgets for each voice's Level.
  - [ ] Connect GUI interaction to the lock-free audio thread layer.

- [ ] **Phase 5: Refinement & Learning Consolidation**
  - [ ] Test automation mapping in Ableton Live.
  - [ ] Profile real-time audio thread for performance optimization.
  - [ ] Complete `ABOUT_RUST.md` log detailing architecture lessons learned.
