//! Procedural animation: each model family's `setupAnim`, reimplemented from what it does. A
//! layer is bound to its family once (`Model::for_layer`, which also finds the parts it moves and
//! the keyframe animations it plays), then posed for each frame's render state.
//! `tests/pose_vanilla` runs every layer bound here against the game's own code, bit for bit.

use n3dsr_assets::entitymodel::{EntityModels, Layer};

use crate::state::State;
use crate::{PartPose, rest};

mod animals;
mod bigmobs;
mod creatures;
mod humanoid;
mod humanoids;
mod keyframed;
mod mobs;
mod quadruped;
mod small;

pub use animals::{Chicken, Dolphin, Equine, Feline, Hoglin, Llama, Rabbit, Wolf};
pub use humanoid::Humanoid;
pub use humanoids::{ArmorStand, Bogged, Cape, Piglin, Player};
pub use keyframed::{
    Armadillo, Bat, Breeze, Camel, CopperGolem, Creaking, Frog, Nautilus, Sniffer, Warden,
};
pub use quadruped::{Goat, Quadruped, Turtle};
pub use small::{Creeper, EndCrystal, Phantom, Swish};

/// A layer's procedural animation: which layer, its family, and the parts it moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub layer: usize,
    family: Family,
}

#[derive(Debug, Clone, PartialEq)]
enum Family {
    /// `QuadrupedModel` alone: cows, mooshrooms, pigs.
    Quadruped(Quadruped),
    /// `SheepModel`, `SheepFurModel`: a quadruped that grazes.
    Sheep(Quadruped),
    Turtle(Turtle),
    PolarBear(Quadruped),
    Panda(Quadruped),
    Goat(Goat),
    /// Zombies, husks, giants, zombie villagers.
    Zombie(Humanoid),
    Drowned(Humanoid),
    /// Skeletons, strays, wither skeletons, the parched; a bogged's armor and coat.
    Skeleton(Humanoid),
    Bogged(Bogged),
    Enderman(Humanoid),
    Piglin(Piglin),
    ZombifiedPiglin(Piglin),
    ArmorStandArmor(Humanoid),
    ArmorStand(ArmorStand),
    Player(Player),
    Cape(Cape),
    Warden(Warden),
    Camel(Camel),
    Sniffer(Sniffer),
    Frog(Frog),
    Armadillo(Armadillo),
    Breeze(Breeze),
    Creaking(Creaking),
    Bat(Bat),
    CopperGolem(CopperGolem),
    Nautilus(Nautilus),
    Equine(Equine),
    Feline(Feline),
    Chicken(Chicken),
    Rabbit(Rabbit),
    Llama(Llama),
    Wolf(Wolf),
    Hoglin(Hoglin),
    Dolphin(Dolphin),
    Small(small::Small),
    Creature(creatures::Creature),
    Mob(mobs::Mob),
    Big(bigmobs::Big),
}

/// The entity a layer is for, without the variants that share its model: `zombie_villager` for
/// `zombie_villager_baby_no_hat`, `player` for `player_slim`. (Not `_small`: the small salmon
/// and pufferfish are models of their own.)
fn entity_of(name: &str) -> String {
    let mut entity = name.replace("_baby", "");
    while let Some(base) = ["_no_hat", "_slim"]
        .iter()
        .find_map(|suffix| entity.strip_suffix(suffix))
    {
        entity = base.to_owned();
    }
    entity
}

impl Model {
    /// The model the game builds on this layer, if its family is done yet.
    pub fn for_layer(models: &EntityModels, layer: usize) -> Option<Model> {
        let l: &Layer = models.layers.get(layer)?;
        let (_, name) = l.id.split_once(':')?;
        let (entity, part) = name.split_once('#')?;
        let armor = matches!(part, "helmet" | "chestplate" | "leggings" | "boots");
        let entity = entity_of(entity);
        let family = match (entity.as_str(), part) {
            ("cow" | "cold_cow" | "warm_cow" | "mooshroom" | "pig" | "cold_pig", "main")
            | ("pig", "saddle") => Family::Quadruped(Quadruped::find(l)?),
            ("sheep", "main" | "wool" | "wool_undercoat") => Family::Sheep(Quadruped::find(l)?),
            ("turtle", "main") => Family::Turtle(Turtle::find(l)?),
            ("polar_bear", "main") => Family::PolarBear(Quadruped::find(l)?),
            ("panda", "main") => Family::Panda(Quadruped::find(l)?),
            ("goat", "main") => Family::Goat(Goat::find(l)?),
            ("zombie" | "husk" | "giant" | "zombie_villager", _) if armor || part == "main" => {
                Family::Zombie(Humanoid::find(l)?)
            }
            ("drowned", _) if armor || matches!(part, "main" | "outer") => {
                Family::Drowned(Humanoid::find(l)?)
            }
            ("bogged", "main") => Family::Bogged(Bogged::find(l)?),
            ("skeleton" | "stray" | "wither_skeleton" | "parched" | "bogged", _)
                if armor || matches!(part, "main" | "outer") =>
            {
                Family::Skeleton(Humanoid::find(l)?)
            }
            ("enderman", "main") => Family::Enderman(Humanoid::find(l)?),
            ("piglin" | "piglin_brute", _) if armor || part == "main" => {
                Family::Piglin(Piglin::find(l)?)
            }
            ("zombified_piglin", _) if armor || part == "main" => {
                Family::ZombifiedPiglin(Piglin::find(l)?)
            }
            ("armor_stand" | "armor_stand_small", "main") => {
                Family::ArmorStand(ArmorStand::find(l)?)
            }
            ("armor_stand" | "armor_stand_small", _) if armor => {
                Family::ArmorStandArmor(Humanoid::find(l)?)
            }
            ("player", "cape") => Family::Cape(Cape::find(l)?),
            ("player", _) if armor || matches!(part, "main" | "ears") => {
                Family::Player(Player::find(l)?)
            }
            ("warden", _) => Family::Warden(Warden::find(models, layer)?),
            ("camel" | "camel_husk", "main") => Family::Camel(Camel::find(models, layer, false)?),
            ("camel" | "camel_husk", "saddle") => Family::Camel(Camel::find(models, layer, true)?),
            ("sniffer", "main") => Family::Sniffer(Sniffer::find(models, layer)?),
            ("frog", "main") => Family::Frog(Frog::find(models, layer)?),
            ("armadillo", "main") => Family::Armadillo(Armadillo::find(models, layer)?),
            ("breeze", _) => Family::Breeze(Breeze::find(models, layer)?),
            ("creaking", _) => Family::Creaking(Creaking::find(models, layer)?),
            ("bat", "main") => Family::Bat(Bat::find(models, layer)?),
            ("copper_golem", "main") => Family::CopperGolem(CopperGolem::find(models, layer)?),
            ("nautilus" | "zombie_nautilus" | "nautilus_armor", _) => {
                Family::Nautilus(Nautilus::find(models, layer, false)?)
            }
            ("zombie_nautilus_coral", "main") => {
                Family::Nautilus(Nautilus::find(models, layer, true)?)
            }
            (
                "horse" | "horse_armor" | "skeleton_horse" | "zombie_horse" | "undead_horse_armor",
                "main",
            ) => Family::Equine(Equine::find(l, false, false)?),
            ("donkey" | "mule", "main") => Family::Equine(Equine::find(l, true, false)?),
            ("horse" | "skeleton_horse" | "zombie_horse" | "donkey" | "mule", "saddle") => {
                Family::Equine(Equine::find(l, false, true)?)
            }
            ("cat", "main" | "collar") | ("ocelot", "main") => Family::Feline(Feline::find(l)?),
            ("chicken" | "cold_chicken", "main") => Family::Chicken(Chicken::find(l)?),
            ("rabbit", "main") => Family::Rabbit(Rabbit::find(l)?),
            ("llama" | "trader_llama", "main" | "decor") => Family::Llama(Llama::find(l)?),
            ("wolf" | "wolf_armor", "main") => Family::Wolf(Wolf::find(l)?),
            ("hoglin" | "zoglin", "main") => Family::Hoglin(Hoglin::find(l)?),
            ("dolphin", "main") => Family::Dolphin(Dolphin::find(l)?),
            _ => {
                if let Some(creature) = creatures::Creature::find(l, entity.as_str(), part) {
                    Family::Creature(creature?)
                } else if let Some(mob) = mobs::Mob::find(l, entity.as_str(), part) {
                    Family::Mob(mob?)
                } else if let Some(big) = bigmobs::Big::find(l, entity.as_str(), part) {
                    Family::Big(big?)
                } else {
                    // The small families, or nothing done yet.
                    Family::Small(small::Small::find(l, entity.as_str(), part)??)
                }
            }
        };
        Some(Model { layer, family })
    }

    /// Every part's pose for this render state: the rest pose, then the model's own moves (as
    /// `setupAnim`, which starts from `resetPose`). A state of another kind than the model's
    /// counts as that kind's defaults.
    pub fn pose(&self, models: &EntityModels, state: &State) -> Vec<PartPose> {
        let mut p = rest(&models.layers[self.layer]);
        let living = &state.living;
        let kind = &state.kind;
        match &self.family {
            Family::Quadruped(q) => q.setup(living, &mut p),
            Family::Sheep(q) => q.sheep(living, &kind.sheep(), &mut p),
            Family::Turtle(t) => t.setup(living, &kind.turtle(), &mut p),
            Family::PolarBear(q) => q.polar_bear(living, &kind.polar_bear(), &mut p),
            Family::Panda(q) => q.panda(living, &kind.panda(), &mut p),
            Family::Goat(g) => g.setup(living, &kind.goat(), &mut p),
            Family::Zombie(h) => humanoids::zombie(h, state, &mut p),
            Family::Drowned(h) => humanoids::drowned(h, state, &mut p),
            Family::Skeleton(h) => humanoids::skeleton(h, state, &mut p),
            Family::Bogged(b) => b.setup(state, &mut p),
            Family::Enderman(h) => humanoids::enderman(h, state, &mut p),
            Family::Piglin(g) => g.piglin(state, &mut p),
            Family::ZombifiedPiglin(g) => g.zombified(state, &mut p),
            Family::ArmorStandArmor(h) => humanoids::armor_stand_armor(h, state, &mut p),
            Family::ArmorStand(a) => a.setup(state, &mut p),
            Family::Player(pl) => pl.setup(state, &mut p),
            Family::Cape(c) => c.setup(state, &mut p),
            Family::Warden(f) => f.setup(models, state, &mut p),
            Family::Camel(f) => f.setup(models, state, &mut p),
            Family::Sniffer(f) => f.setup(models, state, &mut p),
            Family::Frog(f) => f.setup(models, state, &mut p),
            Family::Armadillo(f) => f.setup(models, state, &mut p),
            Family::Breeze(f) => f.setup(models, state, &mut p),
            Family::Creaking(f) => f.setup(models, state, &mut p),
            Family::Bat(f) => f.setup(models, state, &mut p),
            Family::CopperGolem(f) => f.setup(models, state, &mut p),
            Family::Nautilus(f) => f.setup(models, state, &mut p),
            Family::Equine(f) => f.setup(state, &mut p),
            Family::Feline(f) => f.setup(state, &mut p),
            Family::Chicken(f) => f.setup(state, &mut p),
            Family::Rabbit(f) => f.setup(state, &mut p),
            Family::Llama(f) => f.setup(state, &mut p),
            Family::Wolf(f) => f.setup(state, &mut p),
            Family::Hoglin(f) => f.setup(state, &mut p),
            Family::Dolphin(f) => f.setup(state, &mut p),
            Family::Small(f) => f.setup(state, &mut p),
            Family::Creature(f) => f.setup(state, &mut p),
            Family::Mob(f) => f.setup(state, &mut p),
            Family::Big(f) => f.setup(state, &mut p),
        }
        p
    }
}
