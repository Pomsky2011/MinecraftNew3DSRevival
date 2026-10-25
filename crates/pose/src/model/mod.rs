//! Procedural animation: each model family's `setupAnim`, reimplemented from what it does. A
//! layer is bound to its family once (`Model::for_layer`, which also finds the parts it moves),
//! then posed for each frame's render state. `tests/pose_vanilla.rs` runs every layer bound here
//! against the game's own code, bit for bit.

use n3dsr_assets::entitymodel::Layer;

use crate::state::{Kind, Sheep, State};
use crate::{PartPose, rest};

mod quadruped;

pub use quadruped::Quadruped;

/// A layer's procedural animation: its family, and the parts it moves.
#[derive(Debug, Clone, PartialEq)]
pub enum Model {
    /// `QuadrupedModel` alone: cows, mooshrooms, pigs.
    Quadruped(Quadruped),
    /// `SheepModel`, `SheepFurModel`: a quadruped that grazes.
    Sheep(Quadruped),
}

impl Model {
    /// The model the game builds on this layer, if its family is done yet.
    pub fn for_layer(layer: &Layer) -> Option<Model> {
        let (_, name) = layer.id.split_once(':')?;
        let (entity, part) = name.split_once('#')?;
        let entity = entity.strip_suffix("_baby").unwrap_or(entity);
        Some(match (entity, part) {
            ("cow" | "cold_cow" | "warm_cow" | "mooshroom" | "pig" | "cold_pig", "main")
            | ("pig", "saddle") => Model::Quadruped(Quadruped::find(layer)?),
            ("sheep", "main" | "wool" | "wool_undercoat") => Model::Sheep(Quadruped::find(layer)?),
            _ => return None,
        })
    }

    /// Every part's pose for this render state: the rest pose, then the model's own moves (as
    /// `setupAnim`, which starts from `resetPose`).
    pub fn pose(&self, layer: &Layer, state: &State) -> Vec<PartPose> {
        let mut poses = rest(layer);
        match self {
            Model::Quadruped(parts) => parts.setup(&state.living, &mut poses),
            Model::Sheep(parts) => {
                let sheep = match state.kind {
                    Kind::Sheep(sheep) => sheep,
                    _ => Sheep::default(),
                };
                parts.setup_sheep(&state.living, &sheep, &mut poses)
            }
        }
        poses
    }
}
