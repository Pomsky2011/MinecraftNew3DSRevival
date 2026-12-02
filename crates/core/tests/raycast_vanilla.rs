//! The ray cast against the game's own `Level.clip`: `./gradlew rayVectors` (in `mod/`) fires 6000
//! rays through a made-up mix of block states of varied shapes (stairs, fences, flowers, bamboo,
//! cauldrons...) with the outline shapes and no fluids, and writes what each hit. Ours must hit the
//! same block, face and place (as raw bits) and say the same about starting inside a shape. The
//! vectors, `shapes.bin` and `blocks.bin` are Mojang-derived and gitignored; without them the test
//! says so and passes.

use std::fs;

use lcer_core::block::{BlockTable, Face, StateId};
use lcer_core::raycast::clip;
use lcer_core::shapes::ShapeTable;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

const HALF: i32 = 24;
const LOW: i32 = 0;
const HIGH: i32 = 12;

fn face_name(face: Face) -> &'static str {
    match face {
        Face::Down => "down",
        Face::Up => "up",
        Face::North => "north",
        Face::South => "south",
        Face::West => "west",
        Face::East => "east",
    }
}

fn bits(word: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(word, 16).unwrap())
}

#[test]
fn rays_hit_what_the_games_do() {
    let (Ok(blocks), Ok(shapes), Ok(text)) = (
        fs::read(format!("{ROOT}/romfs/blocks.bin")),
        fs::read(format!("{ROOT}/romfs/shapes.bin")),
        fs::read_to_string(format!("{ROOT}/vectors/rays.txt")),
    ) else {
        eprintln!(
            "note: blocks.bin, shapes.bin or vectors/rays.txt is absent (lcer-build, rayVectors)"
        );
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let shapes = ShapeTable::from_bytes(&shapes).unwrap();
    let mut lines = text.lines();
    let ids: Vec<StateId> = lines
        .next()
        .unwrap()
        .strip_prefix("states ")
        .unwrap()
        .split(' ')
        .map(|id| table.from_java_id(id.parse().unwrap()).unwrap())
        .collect();
    let air = table.default_state(table.block_by_name("minecraft:air").unwrap());
    // The harness's world: a hash of the place picks air (55 in 100) or one of the states.
    let state_at = |x: i32, y: i32, z: i32| {
        if !(-HALF..HALF).contains(&x) || !(-HALF..HALF).contains(&z) || !(LOW..HIGH).contains(&y) {
            return Some(air);
        }
        let hash = x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791);
        if hash.rem_euclid(100) < 55 {
            return Some(air);
        }
        Some(ids[(hash / 100).rem_euclid(ids.len() as i32) as usize])
    };

    let (mut checked, mut hits) = (0, 0);
    let mut failures = Vec::new();
    while let Some(ray) = lines.next() {
        let words: Vec<&str> = ray.split(' ').collect();
        assert_eq!(words[0], "ray", "{ray}");
        let from = [bits(words[1]), bits(words[2]), bits(words[3])];
        let to = [bits(words[4]), bits(words[5]), bits(words[6])];
        let expected = lines.next().unwrap();
        let got = match clip(from, to, state_at, &shapes) {
            None => "miss".to_string(),
            Some(h) => {
                hits += 1;
                format!(
                    "hit {} {} {} {} {:x} {:x} {:x} {}",
                    h.block.0,
                    h.block.1,
                    h.block.2,
                    face_name(h.face),
                    h.location[0].to_bits(),
                    h.location[1].to_bits(),
                    h.location[2].to_bits(),
                    u8::from(h.inside)
                )
            }
        };
        checked += 1;
        if got != expected && failures.len() < 10 {
            failures.push(format!(
                "ray {from:?} -> {to:?}\n   ours: {got}\n   game: {expected}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} shown of {checked} rays:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("{checked} rays match ({hits} hits)");
}
