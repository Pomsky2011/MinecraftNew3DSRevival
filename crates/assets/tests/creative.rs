//! The creative tabs as `lcer-build` writes them (`romfs/creative.bin`, Mojang-derived and
//! gitignored; without it the test says so and passes): the game's two rows of tabs in order, their
//! names, and what the first lists.

use lcer_assets::creative::Creative;

const ROMFS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");

#[test]
fn the_tabs_are_the_games() {
    let Ok(bytes) = std::fs::read(format!("{ROMFS}/creative.bin")) else {
        eprintln!("note: no creative.bin in {ROMFS}; run lcer-build");
        return;
    };
    let c = Creative::from_bytes(&bytes).unwrap();
    let top: Vec<&str> = c
        .tabs
        .iter()
        .filter(|t| t.row == 0)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(top[0], "Building Blocks");
    assert_eq!(c.tabs.iter().filter(|t| t.row == 1).count(), 7);
    let building = &c.tabs[0];
    assert_eq!(building.icon, "minecraft:bricks");
    assert_eq!(
        &building.items[..2],
        ["minecraft:oak_log", "minecraft:oak_wood"]
    );
    assert_eq!(c.name("minecraft:oak_planks"), "Oak Planks");
    assert_eq!(c.name("minecraft:diamond_pickaxe"), "Diamond Pickaxe");
}
