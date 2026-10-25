//! Procedural animation: each model family's `setupAnim`, reimplemented from what it does. A
//! layer is bound to its family once (`Model::for_layer`, which also finds the parts it moves),
//! then posed for each frame's render state. `tests/pose_vanilla.rs` runs every layer bound here
//! against the game's own code, bit for bit.

use n3dsr_assets::entitymodel::Layer;

use crate::state::{Kind, State};
use crate::{PartPose, rest};

mod quadruped;

pub use quadruped::{Goat, Quadruped, Turtle};

/// A layer's procedural animation: its family, and the parts it moves.
#[derive(Debug, Clone, PartialEq)]
pub enum Model {
    /// `QuadrupedModel` alone: cows, mooshrooms, pigs.
    Quadruped(Quadruped),
    /// `SheepModel`, `SheepFurModel`: a quadruped that grazes.
    Sheep(Quadruped),
    Turtle(Turtle),
    PolarBear(Quadruped),
    Panda(Quadruped),
    Goat(Goat),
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
            ("turtle", "main") => Model::Turtle(Turtle::find(layer)?),
            ("polar_bear", "main") => Model::PolarBear(Quadruped::find(layer)?),
            ("panda", "main") => Model::Panda(Quadruped::find(layer)?),
            ("goat", "main") => Model::Goat(Goat::find(layer)?),
            _ => return None,
        })
    }

    /// Every part's pose for this render state: the rest pose, then the model's own moves (as
    /// `setupAnim`, which starts from `resetPose`). A state of another kind than the model's
    /// counts as that kind's defaults.
    pub fn pose(&self, layer: &Layer, state: &State) -> Vec<PartPose> {
        let mut poses = rest(layer);
        let living = &state.living;
        match (self, state.kind) {
            (Model::Quadruped(parts), _) => parts.setup(living, &mut poses),
            (Model::Sheep(parts), kind) => {
                let sheep = match kind {
                    Kind::Sheep(sheep) => sheep,
                    _ => Default::default(),
                };
                parts.sheep(living, &sheep, &mut poses)
            }
            (Model::Turtle(parts), kind) => {
                let turtle = match kind {
                    Kind::Turtle(turtle) => turtle,
                    _ => Default::default(),
                };
                parts.setup(living, &turtle, &mut poses)
            }
            (Model::PolarBear(parts), kind) => {
                let bear = match kind {
                    Kind::PolarBear(bear) => bear,
                    _ => Default::default(),
                };
                parts.polar_bear(living, &bear, &mut poses)
            }
            (Model::Panda(parts), kind) => {
                let panda = match kind {
                    Kind::Panda(panda) => panda,
                    _ => Default::default(),
                };
                parts.panda(living, &panda, &mut poses)
            }
            (Model::Goat(parts), kind) => {
                let goat = match kind {
                    Kind::Goat(goat) => goat,
                    _ => Default::default(),
                };
                parts.setup(living, &goat, &mut poses)
            }
        }
        poses
    }
}
