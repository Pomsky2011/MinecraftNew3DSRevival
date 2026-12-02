//! The block sound table: what the game's `SoundType`s give for placing, breaking, stepping and
//! hitting, and the tags that change a step. Reads `romfs/blocks.bin` and `romfs/blocksounds.bin`
//! (Mojang-derived, gitignored); without them it says so and passes.

use std::fs;

use lcer_core::block::BlockTable;
use lcer_core::blocksound::{BlockSounds, COMBINATION_STEP, CRYSTAL, INSIDE_STEP};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");

#[test]
fn block_sounds_follow_the_game_arithmetic() {
    let (Ok(blocks), Ok(sounds)) = (
        fs::read(format!("{ROOT}/blocks.bin")),
        fs::read(format!("{ROOT}/blocksounds.bin")),
    ) else {
        eprintln!("note: blocks.bin or blocksounds.bin is absent (lcer-build)");
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let sounds = BlockSounds::from_bytes(&sounds).unwrap();
    let state = |name: &str| table.default_state(table.block_by_name(name).unwrap());
    let stone = state("minecraft:stone");
    let placed = sounds.placed(stone);
    assert_eq!(placed.event, "minecraft:block.stone.place");
    assert_eq!(placed.volume.to_bits(), 1.0f32.to_bits());
    assert_eq!(placed.pitch.to_bits(), 0.8f32.to_bits());
    let broken = sounds.broken(stone);
    assert_eq!(broken.event, "minecraft:block.stone.break");
    assert_eq!(sounds.hit(stone).volume.to_bits(), 0.25f32.to_bits());
    assert_eq!(sounds.hit(stone).pitch.to_bits(), 0.5f32.to_bits());
    assert_eq!(sounds.step(stone).volume.to_bits(), 0.15f32.to_bits());
    assert_eq!(sounds.step(stone).event, "minecraft:block.stone.step");
    assert_eq!(sounds.fall(stone).pitch.to_bits(), 0.75f32.to_bits());
    assert_eq!(
        sounds.muffled_step(stone).volume.to_bits(),
        (1.0f32 * 0.05).to_bits()
    );
    // Grass and wood differ, and a type with another volume (the game's own numbers) is carried.
    assert_eq!(
        sounds.step(state("minecraft:oak_planks")).event,
        "minecraft:block.wood.step"
    );
    assert_ne!(
        sounds.sound_type(state("minecraft:grass_block")),
        sounds.sound_type(stone)
    );
    assert!(sounds.flags(state("minecraft:amethyst_block")) & CRYSTAL != 0);
    assert!(sounds.flags(stone) == 0);
    // Snow lies over the block under it, so a step on it sounds as snow.
    let flags: Vec<u8> = ["minecraft:snow", "minecraft:powder_snow"]
        .iter()
        .map(|n| sounds.flags(state(n)))
        .collect();
    assert!(
        flags
            .iter()
            .any(|f| f & (INSIDE_STEP | COMBINATION_STEP) != 0),
        "{flags:?}"
    );
}
