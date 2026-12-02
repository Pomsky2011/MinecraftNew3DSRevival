//! The sky's attribute environment against the game's own `EnvironmentAttributeSystem`:
//! `./gradlew skyEnvironmentVectors` (in `mod/`) builds the game's system as a level does, over a
//! made-up fixed biome field, and reads each visual attribute at times of day and positions through
//! the game's Gaussian sampler and spatial interpolator, plus the attributes' defaults and clamps.
//! Ours must give the same raw bits. Both files are Mojang-derived and gitignored; the test says so
//! and passes without them.

use std::fs;

use lcer_core::sky::{Blend, Environment, SkyData, Value, attribute_default};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

fn show(v: &Value) -> String {
    match v {
        Value::Float(f) => format!("{:x}", f.to_bits()),
        Value::Colour(c) => format!("{:x}", *c as u32),
        Value::Bool(b) => b.to_string(),
        Value::Name(n) => n.clone(),
        Value::Music(m) => {
            let one = |m: &Option<lcer_core::sky::Music>| {
                m.as_ref().map_or("-".to_string(), |m| {
                    format!(
                        "{}:{}:{}:{}",
                        m.sound, m.min_delay, m.max_delay, m.replace_current_music
                    )
                })
            };
            format!(
                "music={},{},{}",
                one(&m.default),
                one(&m.creative),
                one(&m.underwater)
            )
        }
        Value::Ambient(a) => {
            let mut s = format!(
                "ambient={},{}",
                a.looped.as_deref().unwrap_or("-"),
                a.mood.as_ref().map_or("-".to_string(), |m| format!(
                    "{}:{}:{}:{:x}",
                    m.sound,
                    m.tick_delay,
                    m.block_search_extent,
                    m.offset.to_bits()
                ))
            );
            for add in &a.additions {
                s += &format!(",{}:{:x}", add.sound, add.tick_chance.to_bits());
            }
            s
        }
    }
}

fn load() -> Option<(SkyData, String)> {
    let (Ok(data), Ok(vectors)) = (
        fs::read(format!("{ROOT}/romfs/sky.bin")),
        fs::read_to_string(format!("{ROOT}/vectors/sky_environment.txt")),
    ) else {
        eprintln!(
            "note: sky.bin or vectors/sky_environment.txt is absent (lcer-build, skyEnvironmentVectors)"
        );
        return None;
    };
    Some((SkyData::from_bytes(&data).unwrap(), vectors))
}

#[test]
fn defaults_match_the_games() {
    let Some((_, vectors)) = load() else { return };
    let mut checked = 0;
    for line in vectors.lines().filter(|l| l.starts_with("default ")) {
        let [_, attribute, expected] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("a bad line: {line}");
        };
        let ours = attribute_default(attribute).unwrap_or_else(|| panic!("{attribute}"));
        assert_eq!(show(&ours), expected, "{attribute}");
        checked += 1;
    }
    assert!(checked >= 19, "{checked}");
}

#[test]
fn the_environment_matches_the_games_attribute_system() {
    let Some((data, vectors)) = load() else {
        return;
    };
    // The harness's made-up biome field: a hash of the four-block cell picks a biome (in name order).
    let field = |x: i32, y: i32, z: i32| {
        let hash = x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791);
        let index = hash.rem_euclid(data.biomes.len() as i32) as usize;
        data.biomes[index].has_attributes.then_some(index)
    };
    let mut checked = 0;
    let mut failures = Vec::new();
    // Positions repeat across attributes, so the blend is made once per time and position.
    let mut blend: Option<([f64; 3], Blend)> = None;
    for line in vectors.lines().filter(|l| l.starts_with("value ")) {
        let [_, dimension, attribute, time, x, y, z, expected] =
            line.split(' ').collect::<Vec<_>>()[..]
        else {
            panic!("a bad line: {line}");
        };
        let at = [x, y, z].map(|c| c.parse::<f64>().unwrap());
        if blend.as_ref().is_none_or(|(p, _)| *p != at) {
            blend = Some((at, Blend::around(at, field)));
        }
        let dimension = data
            .dimension(&format!("minecraft:{dimension}"))
            .unwrap_or_else(|| panic!("{dimension}"));
        let environment = Environment {
            data: &data,
            dimension,
        };
        let value = if attribute.starts_with("minecraft:audio/") {
            let cell = at.map(|c| (c.floor() as i32) >> 2);
            environment.value_in(
                attribute,
                time.parse().unwrap(),
                field(cell[0], cell[1], cell[2]),
            )
        } else {
            environment.value(
                attribute,
                time.parse().unwrap(),
                Some(&blend.as_ref().unwrap().1),
            )
        };
        let got = show(&value.unwrap());
        checked += 1;
        if got != expected && failures.len() < 12 {
            failures.push(format!(
                "{} {attribute} at {time} ({x} {y} {z}): ours {got}, the game's {expected}",
                dimension.name
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {checked}:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("{checked} values match");
}
