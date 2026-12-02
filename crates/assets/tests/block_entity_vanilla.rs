//! Our baked block entity draws against the game's own vertices (DESIGN.md §3.8, §11.2), every
//! vertex, floats as raw bits: vectors written by `mod/`'s `./gradlew blockEntityVectors` from the
//! game into the gitignored `assets/`. Without them there's nothing to compare, and the test says so.

use std::collections::HashMap;
use std::fs;

use lcer_assets::blockentity::{Draw, Recording};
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
