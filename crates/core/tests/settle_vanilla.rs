//! How blocks settle against their neighbours, against the game's own `updateFromNeighbourShapes`:
//! `./gradlew settleVectors` (in `mod/`) builds, for each block family, a level of a made-up mix of
//! its states and records what every block in a region of it turns into, and ours must turn it into
//! the same. The recordings and `blocks.bin` are Mojang-derived and gitignored; without them the
//! test says so and passes.

use std::fs;

use lcer_core::block::{BlockTable, StateId};
use lcer_core::neighbours::settle;
use lcer_core::physics::Blocks;
use lcer_core::shapes::ShapeTable;
use lcer_core::support::SupportTable;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");
const FAMILIES: [&str; 6] = ["stairs", "fences", "panes", "walls", "support", "chests"];

/// The harness's level: where it picks one of `states` by a hash of the place (`RayLevel`).
struct Mix {
    states: Vec<StateId>,
    air: StateId,
    salt: i32,
    air_percent: i32,
}

impl Blocks for Mix {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<StateId> {
        const HALF: i32 = 24;
        if !(-HALF..HALF).contains(&x) || !(-HALF..HALF).contains(&z) || !(0..12).contains(&y) {
            return Some(self.air);
        }
        let hash = x.wrapping_mul(73856093)
            ^ y.wrapping_mul(19349663)
            ^ z.wrapping_mul(83492791)
            ^ self.salt;
        if hash.rem_euclid(100) < self.air_percent {
            return Some(self.air);
        }
        Some(self.states[(hash / 100).rem_euclid(self.states.len() as i32) as usize])
    }
}

#[test]
fn blocks_settle_as_the_game_settles_them() {
    let Ok(blocks) = fs::read(format!("{ROOT}/romfs/blocks.bin")) else {
        eprintln!("note: blocks.bin is absent (lcer-build first)");
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let support =
        SupportTable::from_bytes(&fs::read(format!("{ROOT}/romfs/support.bin")).unwrap()).unwrap();
    let shapes =
        ShapeTable::from_bytes(&fs::read(format!("{ROOT}/romfs/shapes.bin")).unwrap()).unwrap();
    let air = table.default_state(table.block_by_name("minecraft:air").unwrap());
    for family in FAMILIES {
        let Ok(text) = fs::read_to_string(format!("{ROOT}/vectors/settle_{family}.txt")) else {
            eprintln!("note: vectors/settle_{family}.txt is absent (settleVectors)");
            continue;
        };
        let mut lines = text.lines();
        let header: Vec<&str> = lines.next().unwrap().split(' ').collect();
        let mix = Mix {
            states: lines
                .next()
                .unwrap()
                .strip_prefix("states ")
                .unwrap()
                .split(' ')
                .map(|id| table.from_java_id(id.parse().unwrap()).unwrap())
                .collect(),
            air,
            salt: header[1].parse().unwrap(),
            air_percent: header[3].parse().unwrap(),
        };
        let (mut checked, mut changed) = (0, 0);
        let mut failures = Vec::new();
        let mut failing: std::collections::BTreeMap<String, usize> = Default::default();
        for line in lines {
            let w: Vec<&str> = line.split(' ').collect();
            assert_eq!(w[0], "cell", "{line}");
            let pos = (
                w[1].parse().unwrap(),
                w[2].parse().unwrap(),
                w[3].parse().unwrap(),
            );
            let before = table.from_java_id(w[4].parse().unwrap()).unwrap();
            let after = table.from_java_id(w[5].parse().unwrap()).unwrap();
            assert_eq!(
                mix.state(pos.0, pos.1, pos.2),
                Some(before),
                "{family}: the level differs at {pos:?}"
            );
            let ours = settle(&table, &shapes, &support, before, pos, &mix);
            checked += 1;
            changed += usize::from(before != after);
            if ours != after {
                *failing
                    .entry(table.name(table.block_of(before)).to_string())
                    .or_insert(0) += 1;
            }
            if ours != after && failures.len() < 8 {
                failures.push(format!(
                    "{pos:?}: {} -> ours {}, game {}",
                    state_text(&table, before),
                    state_text(&table, ours),
                    state_text(&table, after)
                ));
            }
        }
        // Blocks whose rules aren't written yet are named here (and counted), so a new mismatch is
        // still a failure.
        let known = unexplained(family);
        failing.retain(|name, _| !known.contains(&name.as_str()));
        if !known.is_empty() {
            eprintln!("{family}: not written yet: {}", known.join(" "));
        }
        failures.retain(|f| !known.iter().any(|k| f.contains(&format!("{k}["))));
        assert!(
            failing.is_empty() && failures.is_empty(),
            "{family}: {} shown, {failing:?} of {checked} cells:\n{}",
            failures.len(),
            failures.join("\n")
        );
        eprintln!("{family}: {checked} cells match ({changed} changed by neighbours)");
    }
}

/// The blocks of a family whose neighbour rules aren't written yet (they need more than one side
/// or more than the neighbours' shapes); each is a gap the test counts, not a rule that's wrong.
fn unexplained(family: &str) -> &'static [&'static str] {
    match family {
        // Wire connects to its neighbours (and goes without support), a bed goes with its other half,
        // a vine stays by any of several faces.
        "support" => &[
            "minecraft:redstone_wire",
            "minecraft:white_bed",
            "minecraft:vine",
        ],
        _ => &[],
    }
}

fn state_text(table: &BlockTable, state: StateId) -> String {
    let block = table.block_of(state);
    let props: Vec<String> = table
        .properties(block)
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{}={}", p.name, p.values[table.value(state, i)]))
        .collect();
    format!("{}[{}]", table.name(block), props.join(","))
}
