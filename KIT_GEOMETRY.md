# Kit Geometry - Sack The Drummer

The fixed layout of the virtual kit and its microphones, shared by the Master-bus
realism effects (`src/fx/kit.rs`):

- **Overheads**: the stereo image, as a spaced pair of overhead mics hears the kit.
- **Bleed**: what each voice's close mic picks up from the other voices.

The individual outputs are never affected: each stays one dry, mono voice.

## Perspective and axes

**Drummer's perspective**: the image is the kit as seen from the stool, so the
hi-hat and crash are on the **left**, the floor tom and ride on the **right**
(for a right-handed drummer). The audience's perspective would mirror x.

Coordinates in metres, origin on the floor under the snare's front edge:

- **x**: to the drummer's right;
- **y**: away from the drummer, towards the audience;
- **z**: up.

## Top view

```
 y (m)                                   audience
  0.6 |          Crash
  0.5 |          (-0.45, 0.55, 1.2)                     Ride
  0.4 |                        Kick                     (0.60, 0.45, 1.05)
  0.3 |    [OH L]       High Tom (0.00, 0.40, 0.2)          [OH R]
      |    (-0.45, 0.30, 1.9)  (-0.15, 0.35, 0.8)     (0.45, 0.30, 1.9)
  0.1 |                                         Low Tom
  0.0 | Hi-Hat        Snare                     (0.45, 0.10, 0.6)   Tambourine
      | (-0.55, 0.05, 0.9)  (-0.20, 0.00, 0.65)                     (0.75, 0.00, 0.95)
      +----------+---------+---------+---------+---------+---------+---------> x (m)
               -0.5       -0.25      0        0.25      0.5       0.75
                                  [ drummer ]
```

## Sources

Where each voice is struck. The **tambourine** is not part of the kit: a
percussionist standing on the ride side balances the hi-hat and crash.

| Voice      | x     | y    | z    |
|------------|-------|------|------|
| Kick       | 0.00  | 0.40 | 0.20 |
| Snare      | -0.20 | 0.00 | 0.65 |
| Hi-Hat     | -0.55 | 0.05 | 0.90 |
| High Tom   | -0.15 | 0.35 | 0.80 |
| Low Tom    | 0.45  | 0.10 | 0.60 |
| Crash      | -0.45 | 0.55 | 1.20 |
| Ride       | 0.60  | 0.45 | 1.05 |
| Tambourine | 0.75  | 0.00 | 0.95 |

## Overhead pair (Overheads)

A **spaced pair (A-B)** of omnidirectional mics, 90 cm apart, 1.9 m high
(about 80 cm over the cymbals): **L** at (-0.45, 0.30, 1.90), **R** at
(0.45, 0.30, 1.90).

Each voice gets an inter-mic time difference `ITD = (d_R - d_L) / 343 m/s` and a
level difference `ILD = 20 log10(d_R / d_L)` (1/d spreading). Positive values
mean that the voice is on the left. At 100% Overheads:

| Voice      | ITD      | ILD     |
|------------|----------|---------|
| Kick       | 0        | 0       |
| Snare      | +0.38 ms | +0.8 dB |
| Hi-Hat     | +1.17 ms | +2.8 dB |
| High Tom   | +0.33 ms | +0.8 dB |
| Low Tom    | -0.81 ms | -1.7 dB |
| Crash      | +1.24 ms | +3.9 dB |
| Ride       | -1.41 ms | -3.8 dB |
| Tambourine | -1.51 ms | -3.5 dB |

The Overheads amount scales the ITD and the ILD (not a dry/wet mix). The near mic
hears each voice without delay, so no hit moves off the Groove's grid. The gains
keep the power constant, so the kit's balance holds. A spaced pair is not mono
compatible: summing L and R comb-filters the off-centre voices (first notch
around 430 Hz on the hi-hat). At 0% the kit is centred mono.

## Close mics (Bleed)

One **cardioid** close mic per voice, aimed at the point where the voice is struck. Through
the Overheads, each close mic is placed at its own voice's position, as a mixing
engineer pans close mics to match the overheads. A voice's bleed into another
voice's mic is therefore heard at the position of that mic's voice.

| Mic        | x     | y     | z    | Distance | Placement                              |
|------------|-------|-------|------|----------|----------------------------------------|
| Kick       | 0.00  | 0.55  | 0.20 | 15 cm    | inside the shell, facing the beater    |
| Snare      | -0.10 | -0.10 | 0.75 | 17 cm    | over the near rim, away from the hi-hat |
| Hi-Hat     | -0.55 | 0.05  | 1.05 | 15 cm    | over the top cymbal                    |
| High Tom   | -0.15 | 0.25  | 0.92 | 16 cm    | over the near rim                      |
| Low Tom    | 0.45  | 0.00  | 0.72 | 16 cm    | over the near rim                      |
| Crash      | -0.45 | 0.55  | 1.50 | 30 cm    | spot mic over the cymbal               |
| Ride       | 0.60  | 0.45  | 1.35 | 30 cm    | spot mic over the cymbal               |
| Tambourine | 0.75  | 0.00  | 1.25 | 30 cm    | spot mic over the player's hands       |

Close mic `j` picks up source `i` at a gain relative to its own voice and with a delay:

- gain `g_ji = (r_j / d_ji) * (1 + cos θ_ji) / 2 * isolation_j`, with:
  - `r_j` the mic's distance to its own source;
  - `d_ji` its distance to source `i`;
  - `θ_ji` the angle between the mic's axis and the direction of `i`;
- `isolation_j` = -12 dB for the kick mic (the shell) and 1 for the others;
- delay `τ_ji = (d_ji - r_j) / 343 m/s`, i.e. after the mic's own voice;
- proximity effect: a cardioid boosts its close voice by 6 dB/octave below
  `c / (2π r_j)` (~360 Hz at 15 cm, ~180 Hz at 30 cm), but not the far spill.
  The voices stand for the close sound, so each mic's spill goes through a
  first-order high-pass at that frequency. Without it, the spill, nearly in phase at
  low frequencies, would pile up some 7 dB of low end on every voice.

The Bleed amount scales the gains, not the delays (the comb filtering of each
voice against its own spill is the sound of bleed). At 0% the mics are the dry
voices.

At 100% Bleed, the bleed of each source (column) into each mic (row), in dB, above
the proximity high-pass:

| Mic \ Source | Kick  | Snare | Hi-Hat | H.Tom | L.Tom | Crash | Ride  | Tamb  |
|--------------|-------|-------|--------|-------|-------|-------|-------|-------|
| Kick         |       | -27.1 | -31.3  | -28.5 | -28.0 | -35.3 | -34.1 | -32.8 |
| Snare        | -14.0 |       | -11.5  | -10.5 | -18.7 | -17.3 | -23.5 | -28.6 |
| Hi-Hat       | -18.0 | -12.2 |        | -14.2 | -20.3 | -19.9 | -24.2 | -24.2 |
| High Tom     | -14.2 | -12.5 | -17.7  |       | -17.3 | -16.7 | -19.8 | -23.5 |
| Low Tom      | -14.9 | -17.8 | -23.3  | -17.2 |       | -23.6 | -16.9 | -19.2 |
| Crash        | -13.5 | -11.7 | -9.5   | -8.9  | -14.6 |       | -14.8 | -16.8 |
| Ride         | -13.2 | -13.6 | -16.2  | -11.9 | -9.4  | -15.9 |       | -8.0  |
| Tambourine   | -14.1 | -13.8 | -17.1  | -14.0 | -8.1  | -18.6 | -7.9  |       |
