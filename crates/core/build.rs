//! Fails the build unless exactly one release feature (`mc1_*`) is on (DESIGN.md §5.6), and
//! writes `Mth`'s sine table (`src/mth.rs`), computed here on the PC so the 3DS's own `sin` never
//! has a say in it.

use std::fmt::Write;
use std::{env, fs, path::Path};

fn main() {
    sine_table();

    let releases: Vec<String> = env::vars()
        .filter_map(|(key, _)| {
            key.strip_prefix("CARGO_FEATURE_MC")
                .map(|rest| format!("mc{}", rest.to_lowercase()))
        })
        .collect();
    match releases.as_slice() {
        [_] => {}
        [] => panic!("no release feature on: build with exactly one, e.g. `--features mc1_21_11`"),
        many => panic!(
            "more than one release feature on ({}): build with exactly one",
            many.join(", ")
        ),
    }
}

/// `(float) Math.sin(i / 10430.378350470453)` for every `i` in 0..65536, as `Mth` fills its table;
/// `tests/mth_sin.rs` checks it against the JDK's.
fn sine_table() {
    let mut out = String::from("[");
    for i in 0..65536 {
        let entry = (i as f64 / 10430.378350470453).sin() as f32;
        write!(out, "f32::from_bits({:#010x}),", entry.to_bits()).unwrap();
    }
    out.push(']');
    let path = Path::new(&env::var("OUT_DIR").unwrap()).join("sin_table.rs");
    fs::write(path, out).unwrap();
    println!("cargo::rerun-if-changed=build.rs");
}
