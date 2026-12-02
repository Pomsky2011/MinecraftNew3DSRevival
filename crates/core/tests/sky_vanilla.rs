//! The sky's timelines against the game's own: `./gradlew skyVectors` (in `mod/`) plays every track
//! of every timeline in the game's data with its samplers, onto a few base values, at the ticks of
//! the keyframes and around them and a spread of others, and `lcer-build` writes the same data as
//! `sky.bin`. Ours must give the same raw bits. Both files are Mojang-derived and gitignored; the
//! test says so and passes without them.

use std::fs;

use lcer_core::sky::{SkyData, Value};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

/// What the harness writes for a value: bits in hex for numbers, the name for the rest.
fn show(v: &Value) -> String {
    match v {
        Value::Float(f) => format!("{:x}", f.to_bits()),
        Value::Colour(c) => format!("{:x}", *c as u32),
        Value::Bool(b) => b.to_string(),
        Value::Name(n) => n.strip_prefix("minecraft:").unwrap_or(n).to_string(),
        // No timeline has music or ambience tracks.
        Value::Music(_) | Value::Ambient(_) => unreachable!("{v:?}"),
    }
}

/// The harness's base value number `index` for a track holding values like `shape`.
fn base(shape: &Value, index: usize) -> Value {
    match shape {
        Value::Float(_) => Value::Float([0.3, 1.0e9, -1.0e9][index]),
        Value::Colour(_) => Value::Colour([0xFF78_A7FFu32, 0xCCFF_FFFF, 0x8033_6699][index] as i32),
        Value::Bool(_) => Value::Bool(index == 1),
        Value::Name(_) => Value::Name(String::new()),
        Value::Music(_) | Value::Ambient(_) => shape.clone(),
    }
}

#[test]
fn timelines_match_the_games_samplers() {
    let (Ok(data), Ok(vectors)) = (
        fs::read(format!("{ROOT}/romfs/sky.bin")),
        fs::read_to_string(format!("{ROOT}/vectors/sky_timeline.txt")),
    ) else {
        eprintln!("note: sky.bin or vectors/sky_timeline.txt is absent (lcer-build, skyVectors)");
        return;
    };
    let sky = SkyData::from_bytes(&data).unwrap();
    let mut checked = 0;
    let mut failures = Vec::new();
    for line in vectors.lines() {
        let [timeline, attribute, time, index, expected] = line.split(' ').collect::<Vec<_>>()[..]
        else {
            panic!("a bad line: {line}");
        };
        let timeline = sky
            .timeline(timeline)
            .unwrap_or_else(|| panic!("{timeline}"));
        let track = timeline
            .track(attribute)
            .unwrap_or_else(|| panic!("{attribute} has no track"));
        let time: i64 = time.parse().unwrap();
        let index: usize = index.parse().unwrap();
        let got = show(&track.apply(timeline.period, time, &base(&track.keyframes[0].1, index)));
        checked += 1;
        if got != expected && failures.len() < 12 {
            failures.push(format!(
                "{} {attribute} at {time} (base {index}): ours {got}, the game's {expected}",
                timeline.name
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {checked}:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("{checked} samples match");
}
