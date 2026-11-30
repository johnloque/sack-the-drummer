# Development Roadmap - Sack The Drummer

- [x] **Phase 1: Foundation & Scaffolding**
  - [x] Initialize Cargo project with `nih-plug` and `vizia` dependencies.
  - [x] Implement `Params` structure with Level + 3 parameters per voice (32 total) and global parameters.
  - [x] Configure Multi-Bus Audio Outputs (1 Master + 8 Individual Mono/Stereo tracks).
  - [x] Compile baseline project and verify multi-out capability in Ableton Live.

- [x] **Phase 2: Lock-Free Sequencer Logic**
  - [x] Create internal 16-step grid structure for 4 patterns (A, B, C, D).
  - [x] Implement DAW MIDI note routing to trigger pattern switching.
  - [x] Build the atomic thread-safe communication layer between GUI state and `process()`.
  - [x] Implement host-synchronized timing (tracking song BPM and current 16th note step).

- [x] **Phase 3: DSP Pure Synthesis Engine**
  - [x] Implement Kick (Decay/Drive/Detonate) & Snare (Decay/Garageness/Slag) DSP models.
  - [x] Implement Hi-Hat (Opening/Pitch/Scraping) & Toms (Decay/Tension/Dislocate, Sub-Mutate) DSP models.
  - [x] Implement Cymbals (Crash: Grit-Buffer, Ride: Chop) & Tambourine/Shaker (Jangle/Rattle-Rust) DSP models.
  - [x] Implement Global FX chain (HPF/LPF, Saturation, Clipper, Room ambience, Groove, Artillery).
  - [x] Realism layer (always optional: every control at 0% keeps the rigid, dry TR-707 machine).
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

- [ ] **Phase 4: Vizia Retro Interface** (layout and design choices in `GUI_DESIGN.md`)
  - [x] Design main layout inspired by TR-707 / Sequential Tempest (Dark industrial, orange/red LEDs):
    one row per voice, global rack FILTER / GROOVE / DIRT / SPACE / OUT.
  - [x] G0 - Editor scaffold: empty 1120x680 window opening in Ableton (also checks the multi-outs).
  - [x] G1 - Raw layout: all 56 parameters bound with nih-plug's stock widgets, in the final zoning.
  - [x] G2 - Custom 16-step grid: 3-state steps (choke / roll), accent row, A-D selector
    (= active pattern), playhead, subdivision color coding.
  - [x] G3 - Custom rotary knob on the Kick row (drag, fine, reset, host gestures), then all
    voices (+ bipolar Pitch, Grab on Hi-Hat, Crash, Ride).
  - [x] G4 - Custom horizontal Level fader (worn rail and cap) and FX on Out toggle, one voice then all.
  - [x] G5 - Global rack knobs.
  - [x] G6 - Theme: palette, fonts, screen-print labels; legibility check at 75 % scale.
  - [ ] G7 - Background and rust textures (procedural, cached offscreen), 75 - 150 % scaling.
    - [x] G7a - Scale keys in the header (75 / 100 / 125 / 150, applied on reopen), saved with the project.
    - [x] G7b - Brushed metal panel, rendered once to an offscreen image.
    - [x] G7c - Rust / grime overlay in the allowed zones, frame screws.
    - [x] G7d - Knobs: more relief, shaded and worn (every knob: voice rows, rack, OUT).
    - [ ] G7e - The 5 decorative artefacts of the 4th knob slot.
  - [x] G8 - Polish: playhead LED afterglow, hover readouts, final checks in Ableton.
    - [x] G8a - Playhead afterglow: the frame lights up at once and cools down as the playhead leaves.
    - [x] G8b - Hover readouts (knobs and faders since G3 / G4): check them everywhere at 75 %.
    - [x] G8c - Final checks in Ableton.
    - [x] G8d - Playhead: no afterglow, the frame goes off as soon as the playhead moves on.
    - [x] G8e - Voice mute: clicking a voice name mutes it (10 ms fade, automatable, saved);
      the name glows like a neon tube while the voice plays.

- [ ] **Phase 5: Refinement & Learning Consolidation**
  - [x] Test automation mapping in Ableton Live.
  - [ ] Profile real-time audio thread for performance optimization.
  - [ ] Complete `ABOUT_RUST.md` log detailing architecture lessons learned.

- [ ] **Phase 6: Release** (making the plugin installable by other people)
  - [x] License: GPL-3.0-or-later (required by nih-plug's VST3 bindings), `LICENSE` file at the root.
  - [x] Freeze what can never change after release: `VST3_CLASS_ID`, `CLAP_ID` and every parameter ID.
  - [x] Plugin metadata: `URL`, `EMAIL`, release version number (0.1.0, private beta).
  - [x] CLAP export next to VST3 (Bitwig, Reaper...; Logic stays out of reach without AU).
    - [ ] clap-validator 0.4.1: 32 passed, 4 failed, all in nih-plug's CLAP wrapper, not in our code:
      `state-invalid-random` (a corrupt state's length prefix is allocated unchecked -> abort) and
      3 x `state-reproducibility-*` (the params rescan after a state load is sent later, from the
      main thread, so the validator misses it). Fix in a nih-plug fork, or wait for upstream.
    - [ ] Check the CLAP in a real host (Reaper or Bitwig).
  - [ ] macOS universal binary (Apple Silicon + Intel) with `bundle-universal`.
  - [ ] Robustness: pluginval, 44.1 / 48 / 96 kHz, small and large buffers, offline render, a second DAW.
  - [ ] MIDI controller mapping in Ableton (MIDI Map mode): a voice knob, a Level fader, a rack knob,
    a bipolar Pitch (full range), a voice mute on a toggle pad; the GUI follows, the mappings survive
    a save / reopen; pads playing the A-D pattern notes switch patterns during playback.
    Steps and accents are not parameters, so they cannot be mapped.
  - [ ] macOS code signing and notarization (Apple Developer ID), or documented quarantine workaround.
    - [x] Quarantine workaround documented in the README (`xattr`), enough for the private beta.
  - [ ] Windows build (GitHub Actions CI building macOS + Windows bundles).
  - [x] User-facing README: install section, controls manual, credits (OFL fonts).
  - [ ] GitHub Release: zipped bundles (or `.pkg` installer) + release notes.
