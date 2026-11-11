# GUI Design - Sack The Drummer

The layout, interaction rules and asset choices of the Vizia interface (Phase 4 of
`ROADMAP.md`). The parameters themselves are specified in `PRD.md` and `src/params.rs`;
this document only says how they are shown and played.

## Window

- **Base size:** 1120 x 680 logical pixels.
- **Scaling:** 75 % to 150 % (840 x 510 to 1680 x 1020) through the `nih_plug_vizia`
  scale factor. Fixed aspect ratio, no free resizing: a step grid does not reflow. The
  host cannot resize a nih-plug VST3 from the window edges, and the pinned baseview never
  reports a resize of an open window on macOS (vizia would keep drawing at the old scale), so
  the scale is picked with four keys in the header, between the pattern keys and the transport (75 / 100 / 125 / 150) and
  applies the next time the window opens; REOPEN shows until then. The scale is saved with
  the project.
- **Minimum hit target:** a step cell is at least 30 px at 100 % (~23 px at 75 %).
- **Minimum text size:** 12 px at 100 % (9 px at 75 %), contrast 4.5:1 or more (3:1 for the
  scribbled X / II marks, which are shapes). Checked at 75 % on a Retina screen.

## Layout: one row per voice

Each voice is **one horizontal row**: name and FX toggle, its 16 steps, its knobs,
its Level fader. Programming a pattern and shaping the sound it plays are the same
gesture, so the eye never translates rows (grid) into columns (mixer strips).

```
┌──────────────────────────────────────────────────────────────────────────────────────────┐
│ ░▒ SACK THE DRUMMER ▒░        PATTERN [A][B][C][D]     ● PLAY 07/16          ░░rust░░    │ 56px  HEADER
├──────────┬───────────────────────────────────────────────┬────────────────┬──────────────┤
│          │ 1 . . . 2 . . . 3 . . . 4 . . .               │                │              │ 20px  beat ruler
│ ACCENT   │ ▢ ▢ ▢ ▢ │▢ ▢ ▢ ▢ │▢ ▢ ▢ ▢ │▢ ▢ ▢ ▢            │                │              │ 32px
├──────────┼───────────────────────────────────────────────┼────────────────┼──────────────┤
│ KICK  ◉fx│ ■ ▢ ▢ ▢ │■ ▢ ▢ ▢ │■ ▢ ▢ ▢ │■ ▢ ▢ ▢            │ (◎)(◎)(◎) ·    │ ━━━━╋━━ -6dB │ 52px
│ SNARE ◉fx│ ▢ ▢ ▢ ▢ │■ ▢ ▢ ▢ │▢ ▢ ▢ ▢ │■ ▢ ≋ ≋            │ (◎)(◎)(◎) ·    │ ━━━━╋━━      │       ≋ = roll
│ HIHAT ◉fx│ ■ ▢ ■ ▢ │■ ▢ ■ ✕ │■ ▢ ■ ▢ │■ ▢ ■ ✕            │ (◎)(±)(◎)(◎)   │ ━━━━╋━━      │       ✕ = choke
│ H.TOM ◉fx│ …                                             │ (◎)(◎)(◎) ·    │ ━━━━╋━━      │
│ L.TOM ◉fx│ …                                             │ (◎)(◎)(◎) ·    │ ━━━━╋━━      │
│ CRASH ◉fx│ …                                             │ (◎)(◎)(◎)(◎)   │ ━━━━╋━━      │
│ RIDE  ◉fx│ …                                             │ (◎)(◎)(◎)(◎)   │ ━━━━╋━━      │
│ TAMB  ◉fx│ …                                             │ (◎)(◎)(◎) ·    │ ━━━━╋━━      │
├──────────┴───────────────────────────────────────────────┴────────────────┴──────────────┤
│ FILTER      │ GROOVE          │ DIRT          │ SPACE                               │ OUT │ 150px GLOBAL RACK
│ (HPF)(LPF)  │ (SWG)(RND)(ART) │ (SAT)(CLIP)   │ (ROOM)(SIZE)(OVHD)(BLEED)(BUZZ)     │ (M) │
└──────────────────────────────────────────────────────────────────────────────────────────┘
  110px        16 x 34px ≈ 560px                                         4 x 52px      130px
```

Zoning:

- Root: `VStack` [Header, Accent row, 8 voice rows, Global rack].
- Voice row: `HStack` [Name + FX on Out, Step grid, Knobs, Level fader].
- Global rack: `HStack` of 5 groups, in this order: **FILTER, GROOVE, DIRT, SPACE, OUT**.

### Voice rows

| Voice | Knob 1 | Knob 2 | Knob 3 | Knob 4 | Steps |
|---|---|---|---|---|---|
| Kick | Decay | Drive | Detonate | - | hit |
| Snare | Decay | Garageness | Slag | - | hit / roll |
| Hi-Hat | Opening | Pitch (bipolar, ±12 st) | Scraping | Grab | hit / choke |
| High Tom | Decay | Tension | Dislocate | - | hit |
| Low Tom | Decay | Tension | Sub-Mutate | - | hit |
| Crash | Decay | Abrasiveness | Grit-Buffer | Grab | hit / choke |
| Ride | Decay | Dirt | Chop | Grab | hit / choke |
| Tambourine | Decay | Jangle | Rattle-Rust | - | hit |

- The 4th knob column always exists so the knobs line up from row to row. Voices
  without Grab show a decorative artefact in that slot instead, a different one per
  row: rusted screw, cigarette ash burn, band sticker, ecstasy pill stamp... Pure
  decoration (bitmap, see Assets), never clickable.
- **Grab is a knob, not a mode.** The choke itself is a step state in the grid (where
  it happens); Grab is a continuous, automatable amount (how fast the hand or foot
  closes, x4 slower to x4 faster), set once per voice like its other sculpting controls.
- **Level** is a **horizontal fader** in the row (-32 dB to +6 dB, mark at 0 dB).
- **FX on Out** is a small latching toggle next to the voice name.

### Global rack

| Group | Controls |
|---|---|
| FILTER | HPF, LPF (20 Hz - 20 kHz, bypassed at their end stop) |
| GROOVE | Swing, Randomness, Artillery |
| DIRT | Saturation, Clipper |
| SPACE | Room Amount, Room Size, Overheads, Bleed, Snare Buzz |
| OUT | Master Gain |

Layout: the four effect groups are packed on the left, each laid out as a zigzag (one
column per knob, every other knob lower), so a group reads diagonally:

```
FILTER   GROOVE    DIRT    SPACE
 O .     O . O     O .     O . O . O
 . O     . O .     . O     . O . O .
```

OUT fills the space left on the right, its knob centred and the biggest of the panel
(72 px face, against 48 px for the effects and 32 px for the voices).

## Sequencer interaction

- **Step click** cycles off -> hit -> choke / roll (if the voice has one) -> off.
- **Accent row**: one toggle per step, shared by all voices (TR-707 style).
- **Beat grouping**: 4 groups of 4 steps, a wider gap before each beat and a ruler
  (1 . . . 2 . . .).
- **Subdivision colours**: empty cells (steps and accents) are coloured by their place in
  the beat, drum-machine style, so the eye finds the grid's pulse without counting:

  | Steps | Subdivision | Empty cell |
  |---|---|---|
  | 1, 5, 9, 13 | quarter note (on the beat) | brightest (`#4a3f37`) |
  | 3, 7, 11, 15 | 8th note (the "and") | medium (`#342d28`) |
  | 2, 4, 6, 8, 10, 12, 14, 16 | 16th notes | darkest (`#221f1d`) |

  Programmed steps cover this colour (solid orange hit / roll, red choke frame with a light cross), so the
  three tints stay dark and never compete with them.
- **Playhead**: highlights the current step column, hidden when the transport stops.
- Step states are told apart **by shape, not only colour** (orange and red are close
  for colour-blind users): hit = solid block, choke = cross, roll = double bar, accent =
  LED above the step.

### Displayed pattern = playing pattern

The GUI always shows and edits the **active** pattern: one state, never out of sync
with what is heard.

- Clicking **A-D** in the header makes that pattern active: every pattern can be
  edited from the GUI alone, with no MIDI clip in Ableton.
- MIDI notes C1 - D#1 also switch the active pattern (for arrangement and live
  switching). The GUI follows them: while a clip sends pattern notes, the next note
  overrides a pattern picked by hand, as on the hardware.

## Palette

Warm dark metal, one orange, one red. Every colour has a role; the stylesheet
(`src/editor/theme.css`) lists them at the top. Text stays at 4.5:1 or more against the
panel, since the worn print eats a little contrast.

| Role | Colour | Used for |
|---|---|---|
| Panel | `#161514` | background metal, worn-print specks, text on orange |
| Recess | `#221f1d` | 16th cells, knob caps, fader body |
| 8th / beat cell | `#342d28` / `#4a3f37` | step grid tints |
| Line | `#3a3633` | cell frames, knob tracks, rack frame |
| Edge | `#5a534c` | FX ring when off |
| Ink | `#d8d0c4` | main text, choke glyph (11.9:1) |
| Ink dim | `#a39a8e` | captions, readouts, fader metal (6.6:1) |
| Ink off | `#8a8176` | switched-off states, beat ruler (4.8:1) |
| Playhead | `#cfc5b5` | frame around the playing column (halo `#8a8176`) |
| Chalk / tape | `#e2dccf` / `#b9a47e` | 0 dB marks on the faders |
| Orange | `#ff6a1a` | title, sections, values, hits (6.4:1) |
| Red | `#e8321e` | accent and choke LEDs |
| Pattern LEDs | `#ff6a1a` / `#f2b72c` / `#6fcf3f` / `#38b4d8` | keys A / B / C / D: dimmed (30 %) when idle, full with a halo when active |

## Wear and rust zones

| Zone | Wear | Reason |
|---|---|---|
| Frame, header corners, screws, logo | heavy | pure decoration |
| Global rack background, between groups | none | the rust stays on the window edges |
| Knob caps | medium (raised cap with a cast shadow, knurled skirt, domed top; grime at the top's edge, scratches, chipped skirt rim, dust) | the pointer and the value arc stay sharp |
| Level faders: rail and cap | medium (scratched rail, worn cap edges) | they are touched constantly; the cap's centre line stays sharp; the 0 dB mark is hand-made (chalk stroke or tape strip, leaning, ends cut askew), unique to each voice |
| Step pads | light (dust, scratches, finger grease, fingerprints; uneven cut, slight twist), the beat pads most polished, the 16ths dustiest | rubber keys in wells, seen from above; the LED glows through the rubber, muted |
| **Step glyphs, LED state, playhead frame** | **never** | critical while playing |
| **Value readouts (dB, %, st, Hz)** | **never** | must read at 75 % scale |
| Voice labels | chipped screen-print, contrast >= 4.5:1 | legibility |

## Assets

Everything is drawn procedurally (femtovg canvas), so it stays sharp from 75 % to 150 % on
any screen with no filmstrips and no image files. The static textures (metal, rust) are
costly to draw, so they are rendered once into an offscreen image at the window's physical
size, redrawn only when that size changes; each frame just lays the image down.

| Element | Source |
|---|---|
| Knobs (unipolar, bipolar for Pitch) | procedural: value arc, pointer |
| Level faders | procedural, plus the wear overlay on rail and cap |
| Step cells (4 states + accent), playhead | procedural LEDs with glow |
| A-D buttons, FX on Out toggles | procedural, TR-707 style |
| Dirty metal background panel | procedural, cached: brushed lines + value-noise mottling |
| Rust / grime overlay | procedural, cached: noise thresholded by a zone mask, only in the zones allowed above |
| 4th-slot artefacts (Kick, Snare, High Tom, Low Tom, Tambourine) | procedural |
| GUI scale keys | procedural, in the header before the transport |
| Font | embedded TTF, industrial stencil / DIN style (check the licence) |

## Control behaviour

All knobs and faders share the same gestures:

- Vertical drag (knobs) / horizontal drag (faders), Shift for fine adjustment.
- Double-click resets to the default value.
- Value readout while hovering or dragging.
- Begin / end gesture sent to the host around every drag, so automation recording in
  Ableton works.

## Known risks

- `nih_plug_vizia` embeds an older vizia fork: use the pinned revision's code as the
  reference, not the current vizia docs.
- Step edits are not parameters: the DAW may not mark the project as modified, and they
  are not undoable from the DAW. To check in Ableton as soon as the grid exists.
- The playhead is polled at 30 - 60 Hz: redraw only the grid, never the whole window.
