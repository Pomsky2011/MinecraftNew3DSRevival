//! The placement rules against the game's own: `./gradlew placementVectors` (in `mod/`) records what
//! `BlockItem.getPlacementState` gave for every block item over 5760 contexts (6 faces, 3 places on
//! them, 16 yaws, 5 pitches, sneaking, water), and `placement_rules.txt` (found from them by `cargo
//! run --release -p lcer-core --example infer_placement -- --write`) says how each places. Every
//! item with a rule, and every item without one that places its block's default state, must give the
//! game's answer in every context; the items the rules don't explain yet are counted, and the count
//! mustn't grow. The recordings and `blocks.bin` are Mojang-derived and gitignored; without them the
//! test says so and passes.

use std::fs;

use lcer_core::block::BlockTable;
use lcer_core::placement::{Rules, read_recordings};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

/// How many of the 1025 block items the rules reproduce, as of the last time they were extended; it
/// only goes up.
const EXPLAINED: usize = 843;

#[test]
fn the_rules_place_what_the_game_places() {
    let (Ok(blocks), Ok(text)) = (
        fs::read(format!("{ROOT}/romfs/blocks.bin")),
        fs::read_to_string(format!("{ROOT}/vectors/placement.txt")),
    ) else {
        eprintln!(
            "note: blocks.bin or vectors/placement.txt is absent (lcer-build, placementVectors)"
        );
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let rules = Rules::builtin();
    let recordings = read_recordings(&table, &text);
    let (mut explained, mut wrong) = (0, Vec::new());
    for (item, rows) in &recordings {
        let right = rows
            .iter()
            .all(|r| rules.place(&table, item, &r.ctx, &r.env) == r.result);
        if right {
            explained += 1;
        } else if rules.get(item).is_some() {
            // A rule the game contradicts is a bug in the rule, not a gap.
            wrong.push(item.clone());
        } else if std::env::var("LCER_PLACEMENT_DEBUG").is_ok() {
            eprintln!("not explained: {item}");
        }
    }
    assert!(wrong.is_empty(), "rules the game contradicts: {wrong:?}");
    eprintln!(
        "{explained} of {} items match in all contexts",
        recordings.len()
    );
    assert!(
        explained >= EXPLAINED,
        "{explained} items explained, was {EXPLAINED}"
    );
}
