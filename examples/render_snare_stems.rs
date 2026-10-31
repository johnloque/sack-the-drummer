//! Renders each Snare layer on its own, to judge which one sounds wrong.
//!
//! `cargo run --release --example render_snare_stems` writes mono 48 kHz 16-bit WAV
//! files to `target/renders/snare_stems/<preset>/`: same hits as `render_snare`,
//! one file per layer taken before the mix (no saturation, Slag or DC blocker),
//! at the level it enters the mix, plus `00_mix` (the voice as heard).

mod common;

use sack_the_drummer::voices::snare::{Layers, Snare, OUTPUT_GAIN};

/// (folder name, decay, garageness)
const PRESETS: &[(&str, f32, f32)] = &[("02_tight_punk", 0.35, 0.0), ("05_st_anger", 0.35, 1.0)];

type Pick = fn(&Layers) -> f32;

/// (file name, layer picker)
const STEMS: &[(&str, Pick)] = &[
    ("01_stick", |l| l.stick),
    ("02_snap", |l| l.snap),
    ("03_head", |l| l.head),
    ("04_body", |l| l.body),
    ("05_wires", |l| l.wires),
    ("06_rattle", |l| l.rattle),
];

fn main() -> std::io::Result<()> {
    for &(preset, decay, garage) in PRESETS {
        let out_dir = common::out_dir(&format!("snare_stems/{preset}"))?;
        let render = |next: &dyn Fn(&mut Snare) -> f32| {
            let snare = std::cell::RefCell::new(Snare::new(common::SAMPLE_RATE as f32));
            common::render_hits(
                0.5,
                |velocity| snare.borrow_mut().trigger(velocity),
                || next(&mut snare.borrow_mut()),
            )
        };

        let mix = render(&|s| s.next_sample(decay, garage, 0.0));
        let peak = common::write_wav(&out_dir.join("00_mix.wav"), &mix)?;
        println!("{preset}/{:<10} peak {peak:+.1} dBFS", "00_mix");
        for &(name, pick) in STEMS {
            let samples = render(&|s| pick(&s.next_layers(decay, garage)) * OUTPUT_GAIN);
            if samples.iter().all(|&x| x == 0.0) {
                continue;
            }
            let peak = common::write_wav(&out_dir.join(format!("{name}.wav")), &samples)?;
            println!("{preset}/{name:<10} peak {peak:+.1} dBFS");
        }
    }
    Ok(())
}
