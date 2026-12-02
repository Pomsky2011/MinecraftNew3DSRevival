//! How items sit in an inventory slot: each baked model's `display.gui` and `gui_light`, inherited
//! from its parents as the game resolves them. Reads `romfs/models.bin` (Mojang-derived, gitignored);
//! without it the test says so and passes.

use lcer_assets::modeldata::ModelData;

const ROMFS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");

#[test]
fn blocks_tilt_and_flat_items_face_the_front() {
    let Ok(bytes) = std::fs::read(format!("{ROMFS}/models.bin")) else {
        eprintln!("note: no models.bin in {ROMFS}; run lcer-build");
        return;
    };
    let data = ModelData::from_bytes(&bytes).unwrap();
    let model = |item: &str| {
        let i = data.items.iter().find(|i| i.id == item).unwrap();
        &data.models[i.models[0].1 as usize]
    };
    // A full block: block/block's gui display, lit from the side.
    let stone = model("minecraft:stone");
    let gui = stone.gui.expect("stone has a gui transform");
    assert_eq!(gui.rotation, [30.0, 225.0, 0.0]);
    assert_eq!(gui.scale, [0.625; 3]);
    assert!(!stone.gui_light_front);
    // A generated item: flat and lit from the front.
    let torch = model("minecraft:torch");
    assert!(torch.gui_light_front);
}

/// A block's icon shows three faces: the client keeps the quads whose corners run one way round
/// on the screen (y down), the cross product of the first two edges not positive.
#[test]
fn a_block_icon_keeps_three_faces() {
    let Ok(bytes) = std::fs::read(format!("{ROMFS}/models.bin")) else {
        eprintln!("note: no models.bin in {ROMFS}; run lcer-build");
        return;
    };
    let data = ModelData::from_bytes(&bytes).unwrap();
    let item = data
        .items
        .iter()
        .find(|i| i.id == "minecraft:stone")
        .unwrap();
    let model = &data.models[item.models[0].1 as usize];
    let quads = lcer_assets::icon::icon(model, 32.0);
    let shown: Vec<f32> = quads
        .iter()
        .filter(|q| {
            let [a, b, c] = [q.positions[0], q.positions[1], q.positions[2]];
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) <= 0.0
        })
        .map(|q| q.shade)
        .collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    // The top (the most light) is among them.
    assert!(shown.iter().any(|s| *s > 0.9), "{shown:?}");
}
