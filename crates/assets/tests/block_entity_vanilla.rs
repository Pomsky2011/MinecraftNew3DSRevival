//! Our baked block entity draws against the game's own vertices (DESIGN.md §3.8, §11.2), every
//! vertex, floats as raw bits: vectors written by `mod/`'s `./gradlew blockEntityVectors` from the
//! game into the gitignored `assets/`. Without them there's nothing to compare, and the test says so.

use std::collections::HashMap;
use std::fs;

use lcer_assets::blockentity::{Draw, Recording, Table};
use lcer_assets::entitymodel::EntityModels;

const VECTORS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/vectors/block-entities"
);

#[test]
fn every_block_entity_draw_bakes_as_the_game_bakes_it() {
    let Ok(geometry) = fs::read_to_string(format!("{VECTORS}/entity_geometry.txt")) else {
        eprintln!(
            "No vectors at {VECTORS}: run `./gradlew blockEntityVectors` in mod/ to compare."
        );
        return;
    };
    let models = EntityModels::parse(&geometry).unwrap();
    let layers: HashMap<&str, _> = models.layers.iter().map(|l| (l.id.as_str(), l)).collect();
    let recording =
        Recording::parse(&fs::read_to_string(format!("{VECTORS}/block_entities.txt")).unwrap())
            .unwrap();

    let (mut draws, mut vertices, mut wrong) = (0, 0, Vec::new());
    for state in &recording.states {
        for draw in &state.draws {
            let Draw::Model(draw) = draw else { continue };
            let Some(layer) = layers.get(draw.layer.as_str()) else {
                wrong.push(format!("{}: no layer {}", state.state, draw.layer));
                continue;
            };
            let ours = draw.bake(layer).unwrap();
            draws += 1;
            vertices += ours.len();
            if ours.len() != draw.vertices.len() {
                wrong.push(format!(
                    "{} {}{}: {} vertices, the game made {}",
                    state.state,
                    draw.layer,
                    draw.part,
                    ours.len(),
                    draw.vertices.len()
                ));
                continue;
            }
            for (i, (ours, theirs)) in ours.iter().zip(&draw.vertices).enumerate() {
                let ours = [
                    ours.position[0],
                    ours.position[1],
                    ours.position[2],
                    ours.uv[0],
                    ours.uv[1],
                    ours.normal[0],
                    ours.normal[1],
                    ours.normal[2],
                ];
                if ours.map(f32::to_bits) != theirs.map(f32::to_bits) {
                    wrong.push(format!(
                        "{} {}{} vertex {i}: ours {ours:?}, the game's {theirs:?}",
                        state.state, draw.layer, draw.part
                    ));
                    break;
                }
            }
        }
    }
    eprintln!(
        "{} states, {draws} model draws, {vertices} vertices; {} wrong",
        recording.states.len(),
        wrong.len()
    );
    for w in wrong.iter().take(10) {
        eprintln!("  {w}");
    }
    assert!(wrong.is_empty());
    assert!(draws > 0);
}

/// The app's table built from the same record, against lcer-build's last block table and atlas
/// indexes: every state found, every sprite found, nothing left out but what isn't a model.
#[test]
fn the_table_finds_every_state_and_sprite() {
    let romfs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");
    let (Ok(geometry), Ok(blocks)) = (
        fs::read_to_string(format!("{VECTORS}/entity_geometry.txt")),
        fs::read(format!("{romfs}/blocks.bin")),
    ) else {
        eprintln!("No vectors or no romfs: run `./gradlew blockEntityVectors` and lcer-build.");
        return;
    };
    let models = EntityModels::parse(&geometry).unwrap();
    let layers: HashMap<&str, _> = models.layers.iter().map(|l| (l.id.as_str(), l)).collect();
    let recording =
        Recording::parse(&fs::read_to_string(format!("{VECTORS}/block_entities.txt")).unwrap())
            .unwrap();
    let blocks = lcer_core::block::BlockTable::from_bytes(&blocks).unwrap();
    let sprite = |sheet: &str, id: &str| {
        let index: serde_json::Value =
            serde_json::from_slice(&fs::read(format!("{romfs}/atlases/{sheet}.json")).ok()?)
                .ok()?;
        let at = index["sprites"]
            .as_array()?
            .iter()
            .position(|s| s["id"] == id)?;
        Some(at as u16)
    };
    let (table, notes) = Table::build(&recording, &layers, &blocks, &sprite);
    let drawn = table.states.iter().filter(|&&s| s != 0).count();
    let quads: usize = table.shapes.iter().map(|s| s.quads.len()).sum();
    eprintln!(
        "{drawn} states drawn, {} shapes, {quads} quads, sheets {:?}, {} own textures",
        table.shapes.len(),
        table.sheets,
        table.textures.len()
    );
    let unexpected: Vec<_> = notes
        .iter()
        .filter(|n| !n.contains("not drawn: "))
        .collect();
    for n in unexpected.iter().take(10) {
        eprintln!("  {n}");
    }
    assert!(unexpected.is_empty());
    // Every recorded state with a model draw draws.
    let with_models = recording
        .states
        .iter()
        .filter(|s| s.draws.iter().any(|d| matches!(d, Draw::Model(_))))
        .count();
    assert_eq!(drawn, with_models);
}
