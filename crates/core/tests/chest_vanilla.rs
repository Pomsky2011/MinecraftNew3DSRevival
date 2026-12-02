//! Chests placed beside other chests, against the game's own `getStateForPlacement`:
//! `./gradlew chestVectors` (in `mod/`) builds a level of a made-up mix of chest states and places
//! each chest item in every empty place of a region of it, clicking each face it can, sneaking or
//! not, looking each of 8 ways. Ours (the item's placement rule, then `chest::place`) must give the
//! same state. The recordings and `blocks.bin` are Mojang-derived and gitignored; without them the
//! test says so and passes.

use std::collections::BTreeMap;
use std::fs;

use lcer_core::block::{BlockTable, Face, StateId};
use lcer_core::chest;
use lcer_core::physics::Blocks;
use lcer_core::placement::{Context, Rules, Surroundings, face_named};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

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
fn chests_are_placed_as_the_game_places_them() {
    let (Ok(blocks), Ok(text)) = (
        fs::read(format!("{ROOT}/romfs/blocks.bin")),
        fs::read_to_string(format!("{ROOT}/vectors/chest_placement.txt")),
    ) else {
        eprintln!("note: blocks.bin or vectors/chest_placement.txt is absent (chestVectors)");
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let rules = Rules::builtin();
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
        air: table.default_state(table.block_by_name("minecraft:air").unwrap()),
        salt: header[1].parse().unwrap(),
        air_percent: header[3].parse().unwrap(),
    };
    let (mut checked, mut joined) = (0, 0);
    let mut failing: BTreeMap<String, usize> = BTreeMap::new();
    let mut first = Vec::new();
    for line in lines {
        let w: Vec<&str> = line.split(' ').collect();
        assert_eq!(w[0], "place", "{line}");
        let item = format!("minecraft:{}", w[1]);
        let pos: (i32, i32, i32) = (
            w[2].parse().unwrap(),
            w[3].parse().unwrap(),
            w[4].parse().unwrap(),
        );
        let face: Face = face_named(w[5]).unwrap();
        let (dx, dy, dz) = face.offset();
        let click = [
            0.5 - 0.5 * dx as f32,
            0.5 - 0.5 * dy as f32,
            0.5 - 0.5 * dz as f32,
        ];
        let ctx = Context {
            face,
            click,
            yaw: w[7].parse().unwrap(),
            pitch: 0.0,
            sneaking: w[6] == "1",
        };
        let mut sturdy = [false; 6];
        sturdy[face.opposite() as usize] = true;
        let env = Surroundings {
            water: false,
            sturdy,
        };
        let theirs = table.from_java_id(w[8].parse().unwrap()).unwrap();
        let ours = rules
            .place(&table, &item, &ctx, &env)
            .map(|placed| chest::place(&table, placed, &ctx, pos, &mix));
        checked += 1;
        joined += usize::from(table.property(theirs, "type") != Some("single"));
        if ours != Some(theirs) {
            *failing.entry(w[1].to_string()).or_insert(0) += 1;
            if first.len() < 8 {
                let show = |s: StateId| {
                    format!(
                        "{} {:?}",
                        table.name(table.block_of(s)),
                        (table.property(s, "facing"), table.property(s, "type"))
                    )
                };
                first.push(format!(
                    "{line}: ours {:?}, the game's {}",
                    ours.map(show),
                    show(theirs)
                ));
            }
        }
    }
    eprintln!("{checked} placements ({joined} joined); wrong by item: {failing:?}");
    for f in &first {
        eprintln!("  {f}");
    }
    assert!(failing.is_empty());
}
