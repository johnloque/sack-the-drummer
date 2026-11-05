//! Offline listening test for the whole kit: basic rock patterns played through the
//! plugin's own engine (voices and global FX, at their default settings).
//!
//! `cargo run --release --example render_patterns` writes mono 48 kHz 16-bit WAV
//! files of the Master mix (left channel; all voices at their default -6 dB Level,
//! then 6 dB of headroom) to `target/renders/patterns/`, then the rock beat through
//! a few global FX settings and sweeps to `target/renders/fx/`, and a few beats
//! swung and humanized by the plugin's Groove to `target/renders/groove/`, the
//! rock beat across the Artillery macro to `target/renders/artillery/`, and every
//! beat in stereo through the Overheads to `target/renders/overheads/`, then with
//! the close mics' Bleed to `target/renders/bleed/`, and the rock beat with the
//! snare's sympathetic buzz to `target/renders/snare_buzz/`.
//!
//! Each row is one voice over a 16-step bar: `X` an accent (velocity 1.0 at the
//! default Artillery), `x` a normal hit (0.7), `R` / `r` an accented / normal roll
//! step (a double stroke in 32nds, snare only), `.` a rest; spaces only group the
//! beats. A row can also set some of its voice's 3 knobs on each of its hits, so
//! one hi-hat can play closed and open (the next closed hit chokes the open one,
//! as on a real hat).

#[allow(dead_code)] // Only the WAV helpers are used here.
mod common;

use nih_plug::prelude::FloatParam;
use sack_the_drummer::artillery;
use sack_the_drummer::params::SackParams;
use sack_the_drummer::engine::Engine;
use sack_the_drummer::groove::{latency_samples, swung_16th, Groove as Humanizer};
use sack_the_drummer::voices::{
    CRASH, HIGH_TOM, HIHAT, KICK, LOW_TOM, RIDE, SNARE, TAMBOURINE,
};
use sack_the_drummer::NUM_VOICES;

const SR: f32 = common::SAMPLE_RATE as f32;
/// The plugin's default Artillery: accents at 1.0, normal hits at 0.7.
const DEFAULT_ARTILLERY: f32 = 0.5;
const TAIL_S: f32 = 2.0;
/// The Master sum of 8 voices goes past 0 dBFS (the plugin's float output does not
/// care, a 16-bit file does): fixed headroom, so the balance stays the plugin's.
const HEADROOM: f32 = 0.5;

struct Row {
    voice: usize,
    steps: &'static str,
    /// (knob 0..3 in the voice's order, value) set on each hit of the row.
    knobs: &'static [(usize, f32)],
}

const fn row(voice: usize, steps: &'static str) -> Row {
    Row {
        voice,
        steps,
        knobs: &[],
    }
}

const fn row_with(voice: usize, steps: &'static str, knobs: &'static [(usize, f32)]) -> Row {
    Row {
        voice,
        steps,
        knobs,
    }
}

type Bar = &'static [Row];

struct Groove {
    name: &'static str,
    bpm: f32,
    bars: &'static [Bar],
}

// Hi-hat knobs: 0 Opening, 1 Pitch, 2 Scraping.
const CLOSED: &[(usize, f32)] = &[(0, 0.1)];
const OPEN: &[(usize, f32)] = &[(0, 0.75)];

// ---- 01: straight 8th-note rock beat, tom fill into a crash -----------------------

const ROCK_BAR: Bar = &[
    row(HIHAT, "x.x. x.x. x.x. x.x."),
    row(SNARE, ".... X... .... X..."),
    row(KICK, "X... .... X.x. ...."),
];
const ROCK_CRASH_BAR: Bar = &[
    row(CRASH, "X... .... .... ...."),
    row(HIHAT, "..x. x.x. x.x. x.x."),
    row(SNARE, ".... X... .... X..."),
    row(KICK, "X... .... X.x. ...."),
];
const ROCK_FILL_BAR: Bar = &[
    row(HIHAT, "x.x. x.x. .... ...."),
    row(SNARE, ".... X... xxxx ...."),
    row(HIGH_TOM, ".... .... .... xx.."),
    row(LOW_TOM, ".... .... .... ..xx"),
    row(KICK, "X... .... X... ...."),
];
const ROCK_END_BAR: Bar = &[
    row(CRASH, "X... .... .... ...."),
    row(KICK, "X... .... .... ...."),
];

// ---- 02: four on the floor, open hats on the off-beats, tambourine 16ths ----------

const DISCO_BAR: Bar = &[
    row_with(HIHAT, "x... x... x... x...", CLOSED),
    row_with(HIHAT, "..x. ..x. ..x. ..x.", OPEN),
    row(TAMBOURINE, "Xxxx Xxxx Xxxx Xxxx"),
    row(SNARE, ".... X... .... X..."),
    row(KICK, "X... X... X... X..."),
];
const DISCO_CRASH_BAR: Bar = &[
    row(CRASH, "X... .... .... ...."),
    row_with(HIHAT, ".... x... x... x...", CLOSED),
    row_with(HIHAT, "..x. ..x. ..x. ..x.", OPEN),
    row(TAMBOURINE, "Xxxx Xxxx Xxxx Xxxx"),
    row(SNARE, ".... X... .... X..."),
    row(KICK, "X... X... X... X..."),
];

// ---- 03: ride groove with a syncopated kick, tambourine on the backbeat -----------

const RIDE_BAR: Bar = &[
    row(RIDE, "X.x. X.x. X.x. X.x."),
    row_with(TAMBOURINE, ".... X... .... X...", &[(1, 1.0)]),
    row(SNARE, ".... X... .... X..."),
    row(KICK, "X... ..x. X... ...x"),
];

// ---- 04: punk skank beat (kick and snare alternating 8ths), crash on the quarters -

const PUNK_BAR: Bar = &[
    row(CRASH, "X... x... x... x..."),
    row(SNARE, "..X. ..X. ..X. ..X."),
    row(KICK, "X... X... X... X..."),
];
const PUNK_FILL_BAR: Bar = &[
    row(SNARE, "X.X. X.X. XxXx XxXx"),
    row(KICK, "X... X... X... X..."),
];

// ---- 05: industrial half-time, heavy knobs ------------------------------------------

const INDUSTRIAL_BAR: Bar = &[
    row_with(HIHAT, "XxxX xxXx xXxx Xxxx", &[(0, 0.05), (2, 0.6)]),
    row_with(TAMBOURINE, "..x. ..x. ..x. ..x.", &[(1, 0.8), (2, 0.7)]),
    row_with(SNARE, ".... .... X... ....", &[(1, 0.6), (2, 0.5)]),
    row_with(LOW_TOM, ".... .... .... ..X.", &[(2, 0.8)]),
    row_with(KICK, "X..x .... ..X. ....", &[(1, 0.6), (2, 0.5)]),
];
const INDUSTRIAL_CRASH_BAR: Bar = &[
    row_with(CRASH, "X... .... .... ....", &[(1, 0.6), (2, 0.5)]),
    row_with(HIHAT, "..xX xxXx xXxx Xxxx", &[(0, 0.05), (2, 0.6)]),
    row_with(TAMBOURINE, "..x. ..x. ..x. ..x.", &[(1, 0.8), (2, 0.7)]),
    row_with(SNARE, ".... .... X... ....", &[(1, 0.6), (2, 0.5)]),
    row_with(HIGH_TOM, ".... .... .... XX..", &[(2, 0.6)]),
    row_with(LOW_TOM, ".... .... .... ..XX", &[(2, 0.8)]),
    row_with(KICK, "X..x .... ..X. ....", &[(1, 0.6), (2, 0.5)]),
];

// ---- 06: snare rolls, double strokes ("papa-mama") in 32nds -----------------------

const ROLL_SOLO_BAR: Bar = &[row(SNARE, "rrrr rrrr rrrr rrrX")];
const ROLL_FILL_BAR: Bar = &[
    row(HIHAT, "x.x. x.x. .... ...."),
    row(SNARE, ".... X... rrrr rrrr"),
    row(KICK, "X... .... X... ...."),
];
const ROLL_ACCENT_BAR: Bar = &[
    row(SNARE, "Rrrr Rrrr Rrrr Rrrr"),
    row(KICK, "X... X... X... X..."),
];
/// Short rolls broken by rests and hits: each one starts on the right hand again.
const ROLL_BROKEN_BAR: Bar = &[
    row(HIHAT, "x.x. x.x. x.x. ...."),
    row(SNARE, "..rr .rrX ..rr rrrr"),
    row(KICK, "X... ..x. X... ...."),
];

const GROOVES: &[Groove] = &[
    Groove {
        name: "01_rock_beat",
        bpm: 120.0,
        bars: &[
            ROCK_CRASH_BAR,
            ROCK_BAR,
            ROCK_BAR,
            ROCK_FILL_BAR,
            ROCK_END_BAR,
        ],
    },
    Groove {
        name: "02_four_on_the_floor",
        bpm: 128.0,
        bars: &[DISCO_CRASH_BAR, DISCO_BAR, DISCO_BAR, DISCO_BAR],
    },
    Groove {
        name: "03_ride_groove",
        bpm: 110.0,
        bars: &[RIDE_BAR, RIDE_BAR, RIDE_BAR, ROCK_FILL_BAR, ROCK_END_BAR],
    },
    Groove {
        name: "04_punk_skank",
        bpm: 180.0,
        bars: &[
            PUNK_BAR,
            PUNK_BAR,
            PUNK_BAR,
            PUNK_FILL_BAR,
            PUNK_BAR,
            PUNK_BAR,
            PUNK_BAR,
            ROCK_END_BAR,
        ],
    },
    Groove {
        name: "05_industrial_half_time",
        bpm: 140.0,
        bars: &[
            INDUSTRIAL_CRASH_BAR,
            INDUSTRIAL_BAR,
            INDUSTRIAL_BAR,
            INDUSTRIAL_CRASH_BAR,
        ],
    },
    Groove {
        name: "06_snare_rolls",
        bpm: 100.0,
        bars: &[
            ROLL_SOLO_BAR,
            ROCK_CRASH_BAR,
            ROLL_FILL_BAR,
            ROLL_ACCENT_BAR,
            ROLL_BROKEN_BAR,
            ROCK_END_BAR,
        ],
    },
];

/// A global FX setting: sets the FX parameters at time `t` (seconds) of the take.
type Automation = fn(&SackParams, f32);

struct FxTake {
    name: &'static str,
    automate: Automation,
}

fn set(param: &FloatParam, value: f32) {
    param.smoothed.reset(value);
}

/// Exponential glide from `from` to `to` over `length_s`, then holds.
fn glide(from: f32, to: f32, length_s: f32, t: f32) -> f32 {
    from * (to / from).powf((t / length_s).min(1.0))
}

/// Applied to the rock beat (5 bars at 120 BPM: 10 s, then the tail).
const FX_TAKES: &[FxTake] = &[
    FxTake {
        name: "01_default",
        automate: |_, _| {},
    },
    FxTake {
        name: "02_hpf_400",
        automate: |p, _| set(&p.hpf_cutoff, 400.0),
    },
    FxTake {
        name: "03_lpf_800",
        automate: |p, _| set(&p.lpf_cutoff, 800.0),
    },
    FxTake {
        name: "04_band_300_3k",
        automate: |p, _| {
            set(&p.hpf_cutoff, 300.0);
            set(&p.lpf_cutoff, 3000.0);
        },
    },
    FxTake {
        name: "05_lpf_sweep_down_up",
        automate: |p, t| {
            let hz = if t < 5.0 {
                glide(20_000.0, 150.0, 5.0, t)
            } else {
                glide(150.0, 20_000.0, 5.0, t - 5.0)
            };
            set(&p.lpf_cutoff, hz);
        },
    },
    FxTake {
        name: "06_hpf_riser",
        automate: |p, t| set(&p.hpf_cutoff, glide(20.0, 2000.0, 8.0, t)),
    },
    FxTake {
        name: "07_saturation_25",
        automate: |p, _| set(&p.saturation, 0.25),
    },
    FxTake {
        name: "08_saturation_50",
        automate: |p, _| set(&p.saturation, 0.5),
    },
    FxTake {
        name: "09_saturation_75",
        automate: |p, _| set(&p.saturation, 0.75),
    },
    FxTake {
        name: "10_saturation_100",
        automate: |p, _| set(&p.saturation, 1.0),
    },
    FxTake {
        name: "11_clipper_50",
        automate: |p, _| set(&p.clipper, 0.5),
    },
    FxTake {
        name: "12_clipper_100",
        automate: |p, _| set(&p.clipper, 1.0),
    },
    FxTake {
        name: "13_saturation_50_clipper_75",
        automate: |p, _| {
            set(&p.saturation, 0.5);
            set(&p.clipper, 0.75);
        },
    },
    FxTake {
        name: "14_room_off",
        automate: |p, _| set(&p.room_amount, 0.0),
    },
    FxTake {
        name: "15_room_small_30",
        automate: |p, _| {
            set(&p.room_amount, 0.3);
            set(&p.room_size, 0.0);
        },
    },
    FxTake {
        name: "16_room_large_30",
        automate: |p, _| {
            set(&p.room_amount, 0.3);
            set(&p.room_size, 1.0);
        },
    },
    FxTake {
        name: "17_room_100",
        automate: |p, _| set(&p.room_amount, 1.0),
    },
];

/// Swing and Randomness, as the plugin's Groove plays them.
#[derive(Clone, Copy)]
struct Feel {
    swing: f32,
    randomness: f32,
}

struct GrooveTake {
    name: &'static str,
    /// Index into `GROOVES`.
    groove: usize,
    feel: Feel,
}

const fn take(name: &'static str, groove: usize, swing: f32, randomness: f32) -> GrooveTake {
    GrooveTake {
        name,
        groove,
        feel: Feel { swing, randomness },
    }
}

const GROOVE_TAKES: &[GrooveTake] = &[
    take("01_rock_rigid", 0, 0.0, 0.0),
    take("02_rock_humanized_half", 0, 0.0, 0.5),
    take("03_rock_humanized_full", 0, 0.0, 1.0),
    take("04_disco_light_swing", 1, 0.33, 0.3),
    take("05_ride_shuffle", 2, 0.67, 0.4),
    take("06_punk_sloppy", 3, 0.0, 1.0),
    take("07_rolls_humanized_half", 5, 0.0, 0.5),
    take("08_rolls_humanized_full", 5, 0.0, 1.0),
    take("09_rolls_shuffle", 5, 0.67, 0.4),
];

/// The rock beat from a soft, muted player to a heavy-hitting one.
const ARTILLERY_TAKES: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// The voice's Level and its 3 knobs, in the parameter order.
fn controls(p: &SackParams, voice: usize) -> [&FloatParam; 4] {
    match voice {
        KICK => [
            &p.kick.level,
            &p.kick.decay,
            &p.kick.drive,
            &p.kick.detonate,
        ],
        SNARE => [
            &p.snare.level,
            &p.snare.decay,
            &p.snare.garageness,
            &p.snare.slag,
        ],
        HIHAT => [
            &p.hihat.level,
            &p.hihat.opening,
            &p.hihat.pitch,
            &p.hihat.scraping,
        ],
        HIGH_TOM => [
            &p.high_tom.level,
            &p.high_tom.decay,
            &p.high_tom.tension,
            &p.high_tom.dislocate,
        ],
        LOW_TOM => [
            &p.low_tom.level,
            &p.low_tom.decay,
            &p.low_tom.tension,
            &p.low_tom.sub_mutate,
        ],
        CRASH => [
            &p.crash.level,
            &p.crash.decay,
            &p.crash.abrasiveness,
            &p.crash.grit_buffer,
        ],
        RIDE => [&p.ride.level, &p.ride.decay, &p.ride.dirt, &p.ride.chop],
        TAMBOURINE => [
            &p.tambourine.level,
            &p.tambourine.decay,
            &p.tambourine.jangle,
            &p.tambourine.rattle_rust,
        ],
        _ => unreachable!("no voice {voice}"),
    }
}

/// One step of a row.
#[derive(Clone, Copy)]
struct Hit {
    accent: bool,
    /// A double stroke instead of a single hit.
    roll: bool,
}

/// Each step's hit: `None` for a rest.
fn parse(steps: &str) -> [Option<Hit>; 16] {
    let mut out = [None; 16];
    let mut chars = steps.chars().filter(|c| !c.is_whitespace());
    let hit = |accent, roll| Some(Hit { accent, roll });
    for slot in out.iter_mut() {
        *slot = match chars.next() {
            Some('X') => hit(true, false),
            Some('x') => hit(false, false),
            Some('R') => hit(true, true),
            Some('r') => hit(false, true),
            Some('.') => None,
            other => panic!("bad step {other:?} in {steps:?}"),
        };
    }
    assert!(chars.next().is_none(), "more than 16 steps in {steps:?}");
    out
}

/// Plays the groove straight on the grid, or through the plugin's Groove with `feel`,
/// at the given Artillery: the stereo Master.
fn render(
    groove: &Groove,
    automate: Automation,
    feel: Option<Feel>,
    artillery: f32,
) -> Vec<[f32; 2]> {
    let params = SackParams::default();
    params.artillery.smoothed.reset(artillery);
    // Outside a host nothing initializes the smoothers: start them on the defaults.
    for voice in 0..NUM_VOICES {
        for param in controls(&params, voice) {
            param.smoothed.reset(param.value());
        }
    }
    for param in [
        &params.hpf_cutoff,
        &params.lpf_cutoff,
        &params.saturation,
        &params.clipper,
        &params.room_amount,
        &params.room_size,
        &params.overheads,
        &params.bleed,
        &params.snare_buzz,
        &params.master_gain,
    ] {
        param.smoothed.reset(param.value());
    }
    let mut engine = Engine::new(SR);
    let mut humanizer = Humanizer::default();
    let step_s = 60.0 / groove.bpm as f64 / 4.0;
    let mut samples = Vec::new();
    let next_frame = |engine: &mut Engine, samples: &mut Vec<[f32; 2]>| {
        automate(&params, samples.len() as f32 / SR);
        samples.push(engine.next_frame(&params).master.map(|s| s * HEADROOM));
    };

    for (b, bar) in groove.bars.iter().enumerate() {
        let rows: Vec<_> = bar.iter().map(|r| (r, parse(r.steps))).collect();
        for step in 0..16 {
            humanizer.next_step();
            let rolling = rows.iter().any(|(_, hits)| hits[step].is_some_and(|hit| hit.roll));
            let hand = humanizer.roll_hand(rolling);
            for (row, hits) in &rows {
                if let Some(hit) = hits[step] {
                    let velocity = artillery::hit_velocity(hit.accent, artillery);
                    let knobs = controls(&params, row.voice);
                    for &(knob, value) in row.knobs {
                        knobs[knob + 1].smoothed.reset(value);
                    }
                    let Feel { swing, randomness } = feel.unwrap_or(Feel {
                        swing: 0.0,
                        randomness: 0.0,
                    });
                    let samples_per_16th = (step_s * SR as f64) as f32;
                    // Straight takes play on the grid: no latency to take back.
                    let delay = match feel {
                        Some(_) => humanizer.delay(step, swing, randomness, samples_per_16th, SR),
                        None => 0,
                    };
                    match hand.filter(|_| hit.roll) {
                        // A roll humanizes its own velocities, even straight.
                        Some(hand) => {
                            let sixteenth = swung_16th(step, swing, samples_per_16th);
                            let strokes =
                                humanizer.double_stroke(hand, velocity, delay, randomness, sixteenth);
                            for stroke in strokes {
                                engine.schedule(
                                    row.voice,
                                    stroke.velocity,
                                    stroke.variation,
                                    stroke.delay,
                                );
                            }
                        }
                        None => {
                            let velocity = humanizer.velocity(velocity, randomness);
                            let variation = humanizer.variation(randomness);
                            engine.schedule(row.voice, velocity, variation, delay);
                        }
                    }
                }
            }
            // Step boundaries from the start, so the tempo never drifts.
            let end = ((b * 16 + step + 1) as f64 * step_s * SR as f64).round() as usize;
            while samples.len() < end {
                next_frame(&mut engine, &mut samples);
            }
        }
    }
    for _ in 0..(TAIL_S * SR) as usize {
        next_frame(&mut engine, &mut samples);
    }
    if feel.is_some() {
        // What the host's latency compensation does: back on the grid.
        samples.drain(..latency_samples(SR) as usize);
    }
    samples
}

/// The left channel: L = R until the Overheads open the image.
fn left(frames: &[[f32; 2]]) -> Vec<f32> {
    frames.iter().map(|f| f[0]).collect()
}

fn main() -> std::io::Result<()> {
    let dir = common::out_dir("patterns")?;
    for groove in GROOVES {
        let samples = left(&render(groove, |_, _| {}, None, DEFAULT_ARTILLERY));
        let peak = common::write_wav(&dir.join(format!("{}.wav", groove.name)), &samples)?;
        println!(
            "{:<26} {:>3} BPM  {} bars  peak {peak:+.1} dBFS",
            groove.name,
            groove.bpm,
            groove.bars.len()
        );
    }
    println!("\nWrote {} files to {}\n", GROOVES.len(), dir.display());

    let dir = common::out_dir("fx")?;
    for take in FX_TAKES {
        let samples = left(&render(&GROOVES[0], take.automate, None, DEFAULT_ARTILLERY));
        let peak = common::write_wav(&dir.join(format!("{}.wav", take.name)), &samples)?;
        println!("{:<26} peak {peak:+.1} dBFS", take.name);
    }
    println!("\nWrote {} files to {}\n", FX_TAKES.len(), dir.display());

    let dir = common::out_dir("groove")?;
    for take in GROOVE_TAKES {
        let groove = &GROOVES[take.groove];
        let samples = left(&render(groove, |_, _| {}, Some(take.feel), DEFAULT_ARTILLERY));
        let peak = common::write_wav(&dir.join(format!("{}.wav", take.name)), &samples)?;
        println!(
            "{:<26} swing {:.2} randomness {:.2}  peak {peak:+.1} dBFS",
            take.name, take.feel.swing, take.feel.randomness
        );
    }
    println!("\nWrote {} files to {}\n", GROOVE_TAKES.len(), dir.display());

    let dir = common::out_dir("artillery")?;
    for artillery in ARTILLERY_TAKES {
        let samples = left(&render(&GROOVES[0], |_, _| {}, None, artillery));
        let name = format!("rock_artillery_{:03}", (artillery * 100.0).round() as u32);
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        println!("{name:<26} peak {peak:+.1} dBFS  rms {:+.1} dBFS", 20.0 * rms.log10());
    }
    println!("\nWrote {} files to {}\n", ARTILLERY_TAKES.len(), dir.display());

    // Stereo: every groove through the full overhead image, the rock beat at 50% too.
    let dir = common::out_dir("overheads")?;
    let full: Automation = |p, _| set(&p.overheads, 1.0);
    let half: Automation = |p, _| set(&p.overheads, 0.5);
    let takes = GROOVES
        .iter()
        .map(|g| (g, full, format!("{}_100", g.name)))
        .chain([(&GROOVES[0], half, format!("{}_050", GROOVES[0].name))]);
    let mut count = 0;
    for (groove, automate, name) in takes {
        let frames = render(groove, automate, None, DEFAULT_ARTILLERY);
        write_stereo(&dir, &name, &frames)?;
        count += 1;
    }
    println!("\nWrote {count} files to {}\n", dir.display());

    // The close mics' spill: every groove at full Overheads and Bleed, the rock beat
    // at half Bleed and through the centred mono kit.
    let dir = common::out_dir("bleed")?;
    let full: Automation = |p, _| {
        set(&p.overheads, 1.0);
        set(&p.bleed, 1.0);
    };
    let half: Automation = |p, _| {
        set(&p.overheads, 1.0);
        set(&p.bleed, 0.5);
    };
    let mono: Automation = |p, _| set(&p.bleed, 1.0);
    let takes = GROOVES.iter().map(|g| (g, full, format!("{}_100", g.name))).chain([
        (&GROOVES[0], half, format!("{}_050", GROOVES[0].name)),
        (&GROOVES[0], mono, format!("{}_100_mono", GROOVES[0].name)),
    ]);
    let mut count = 0;
    for (groove, automate, name) in takes {
        let frames = render(groove, automate, None, DEFAULT_ARTILLERY);
        write_stereo(&dir, &name, &frames)?;
        count += 1;
    }
    println!("\nWrote {count} files to {}\n", dir.display());

    // The rock beat (its fill has both toms) with full Snare Buzz, and the snare
    // alone: the other voices' faders down, which the buzz does not hear.
    let dir = common::out_dir("snare_buzz")?;
    fn solo(p: &SackParams) {
        for voice in (0..NUM_VOICES).filter(|&v| v != SNARE) {
            set(controls(p, voice)[0], 0.0);
        }
    }
    let takes: [(&str, Automation); 3] = [
        ("01_rock_beat_100", |p, _| set(&p.snare_buzz, 1.0)),
        ("02_snare_solo_000", |p, _| solo(p)),
        ("03_snare_solo_100", |p, _| {
            solo(p);
            set(&p.snare_buzz, 1.0);
        }),
    ];
    for (name, automate) in takes {
        let samples = left(&render(&GROOVES[0], automate, None, DEFAULT_ARTILLERY));
        let peak = common::write_wav(&dir.join(format!("{name}.wav")), &samples)?;
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        println!("{name:<26} peak {peak:+.1} dBFS  rms {:+.1} dBFS", 20.0 * rms.log10());
    }
    println!("\nWrote {} files to {}", takes.len(), dir.display());
    Ok(())
}

/// Writes the stereo take and prints its peak, RMS and width.
fn write_stereo(dir: &std::path::Path, name: &str, frames: &[[f32; 2]]) -> std::io::Result<()> {
    let peak = common::write_wav_stereo(&dir.join(format!("{name}.wav")), frames)?;
    // Side over mid energy: -inf for a mono kit.
    let (mid, side) = frames.iter().fold((0.0, 0.0), |(m, s), [l, r]| {
        (m + (l + r) * (l + r), s + (l - r) * (l - r))
    });
    let rms = 10.0 * (mid / (4.0 * frames.len() as f32)).log10();
    let width = 10.0 * (side / mid).log10();
    println!("{name:<30} peak {peak:+.1} dBFS  rms {rms:+.1} dBFS  side/mid {width:+.1} dB");
    Ok(())
}
