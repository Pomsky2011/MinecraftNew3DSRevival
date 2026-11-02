//! The pre-matched state models (DESIGN.md §3.7) against the selection they replace, which
//! `select_vanilla.rs` checks against the game's own: for every state of every block, the same
//! baked models at several positions. Reads what `n3dsr-build` wrote into the gitignored
//! `assets/`; without it there's nothing to compare, and the test says so.

use n3dsr_assets::modeldata::ModelData;
use n3dsr_assets::statemodels::StateModels;
use n3dsr_core::block::{BlockId, BlockTable, StateId};
use n3dsr_core::random::{JavaRandom, position_seed};

const ROMFS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");

const POSITIONS: [[i32; 3]; 4] = [
    [0, 0, 0],
    [1, 64, -3],
    [123456, -60, -987654],
    [-30000000, 320, 29999999],
];

#[test]
fn matches_the_runtime_selection_for_every_state() {
    let (Ok(models), Ok(blocks)) = (
        std::fs::read(format!("{ROMFS}/models.bin")),
        std::fs::read(format!("{ROMFS}/blocks.bin")),
    ) else {
        eprintln!("note: no models.bin/blocks.bin in {ROMFS}; run n3dsr-build");
        return;
    };
    let models = ModelData::from_bytes(&models).unwrap();
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let matched = StateModels::build(&table, &models);
    assert_eq!(matched.states.len(), table.state_count());

    let mut drawing = 0;
    for b in 0..table.block_count() {
        let block = BlockId(b as u16);
        let file = models
            .blockstates
            .iter()
            .find(|f| f.id == table.name(block));
        let properties = table.properties(block);
        let first = table.default_state(block).0 as usize - table.default_offset(block);
        for offset in 0..table.states_in(block) {
            let state = StateId((first + offset) as u16);
            let value = |name: &str| {
                let p = properties.iter().position(|p| p.name == name)?;
                Some(properties[p].values[table.value(state, p)].as_str())
            };
            for [x, y, z] in POSITIONS {
                let mut a = JavaRandom::new(position_seed(x, y, z));
                let mut c = JavaRandom::new(position_seed(x, y, z));
                let expected = file.map(|f| f.models(&value, &mut a)).unwrap_or_default();
                let got = matched.models(state, &mut c);
                assert_eq!(
                    got,
                    expected,
                    "{} state {offset} at {x},{y},{z}",
                    table.name(block)
                );
                // And the random is left where the old selection left it.
                assert_eq!(
                    a.next_long(),
                    c.next_long(),
                    "{} state {offset}",
                    table.name(block)
                );
                if !got.is_empty() {
                    drawing += 1;
                }
            }
        }
    }
    assert!(drawing > 0);
    let again = StateModels::from_bytes(&matched.to_bytes()).unwrap();
    assert_eq!(again, matched);
}
