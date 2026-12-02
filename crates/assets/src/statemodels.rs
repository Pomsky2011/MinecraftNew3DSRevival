//! Block states matched to their models ahead of time (DESIGN.md §3.7): `state_models.bin`. The
//! blockstate files select by property strings, which `models.bin` keeps for tools; the app, which
//! has `core`'s state table, wants "this state draws these weighted choices" by index. Matching is
//! done once here, by the same code the runtime selection is checked against; only the position's
//! weighted draw is left for the game.
//!
//! States are in the block table's order (`lcer_core::block::StateId`).

use std::collections::HashMap;

use lcer_core::block::{BlockId, BlockTable, StateId};
use lcer_core::random::JavaRandom;
use serde::{Deserialize, Serialize};

use crate::modeldata::{BlockStateData, Choice, ModelData, SpriteRef, pick};

/// Bumped when the shape changes.
pub const FORMAT: u32 = 2;

/// What a state draws. Many states share one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shape {
    /// Multipart: every matching part draws from one reseeded random, even when none match.
    pub multipart: bool,
    /// A variant has one list of choices; a multipart state one per matching part.
    pub parts: Vec<Vec<Choice>>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateModels {
    pub format: u32,
    /// Per state, the index of its shape.
    pub states: Vec<u32>,
    pub shapes: Vec<Shape>,
    /// Per state, the texture the bits of it show when it breaks (`BlockStateModel.particleIcon`):
    /// the first model of its variant, or of the first part of a multipart file whether or not
    /// that part applies.
    pub particles: Vec<SpriteRef>,
}

impl StateModels {
    /// Matches every state of `table` against the blockstate file of the block of its name. A block
    /// with no file draws nothing.
    pub fn build(table: &BlockTable, models: &ModelData) -> Self {
        let files: HashMap<&str, &BlockStateData> = models
            .blockstates
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect();
        let mut out = Self {
            format: FORMAT,
            ..Self::default()
        };
        let mut seen: HashMap<Shape, u32> = HashMap::new();
        for b in 0..table.block_count() {
            let block = BlockId(b as u16);
            let properties = table.properties(block);
            let first = table.default_state(block).0 as usize - table.default_offset(block);
            for offset in 0..table.states_in(block) {
                let state = StateId((first + offset) as u16);
                let value = |name: &str| {
                    let p = properties.iter().position(|p| p.name == name)?;
                    Some(properties[p].values[table.value(state, p)].as_str())
                };
                let file = files.get(table.name(block));
                let shape = match file {
                    Some(file) => shape_of(file, &value),
                    None => Shape::default(),
                };
                let first = file.and_then(|file| match (shape.multipart, shape.parts.first()) {
                    (false, Some(choices)) => choices.first(),
                    _ => file
                        .multipart
                        .first()
                        .and_then(|(_, choices)| choices.first()),
                });
                out.particles.push(first.map_or(SpriteRef::Missing, |c| {
                    models.models[c.model as usize].particle
                }));
                let next = seen.len() as u32;
                let index = *seen.entry(shape.clone()).or_insert_with(|| {
                    out.shapes.push(shape);
                    next
                });
                out.states.push(index);
            }
        }
        out
    }

    /// The texture the bits of `state` show when it breaks.
    pub fn particle(&self, state: StateId) -> SpriteRef {
        self.particles
            .get(state.0 as usize)
            .copied()
            .unwrap_or(SpriteRef::Missing)
    }

    /// The baked models `state` draws at a position whose random is `random`: the same picks, in
    /// the same order, as [`BlockStateData::models`].
    pub fn models(&self, state: StateId, random: &mut JavaRandom) -> Vec<u32> {
        let shape = &self.shapes[self.states[state.0 as usize] as usize];
        if !shape.multipart {
            return shape
                .parts
                .first()
                .map(|choices| vec![pick(choices, random).model])
                .unwrap_or_default();
        }
        let seed = random.next_long();
        shape
            .parts
            .iter()
            .map(|choices| {
                random.set_seed(seed);
                pick(choices, random).model
            })
            .collect()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("state models serialise")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let data: Self = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
        if data.format != FORMAT {
            return Err(format!(
                "state_models.bin is format {}, this reads {FORMAT}",
                data.format
            ));
        }
        Ok(data)
    }
}

/// A variant first; multipart only for states no variant takes, as `BlockStateData::models`.
fn shape_of<'a>(file: &BlockStateData, value: &impl Fn(&str) -> Option<&'a str>) -> Shape {
    if let Some((_, choices)) = file
        .variants
        .iter()
        .find(|(key, _)| crate::modeldata::variant_matches(key, value))
    {
        return Shape {
            multipart: false,
            parts: vec![choices.clone()],
        };
    }
    if file.multipart.is_empty() {
        return Shape::default();
    }
    Shape {
        multipart: true,
        parts: file
            .multipart
            .iter()
            .filter(|(when, _)| when.as_ref().is_none_or(|c| c.matches(value)))
            .map(|(_, choices)| choices.clone())
            .collect(),
    }
}
