//! A window of loaded chunks as the world the mesher reads.

use std::borrow::Cow;
use std::collections::HashMap;

use lcer_core::biome::{BiomeId, BiomeTable, decode_section, quart_index};
use lcer_core::block::{BlockTable, StateId};
use lcer_core::chunk::{Chunk, ChunkError};
use lcer_core::light::Light;

use crate::World;

pub struct ChunkWindow<'a> {
    chunks: &'a HashMap<(i32, i32), Chunk>,
    light: &'a Light,
    air: StateId,
    /// Each section's biomes, decoded once.
    biomes: Cow<'a, HashMap<(i32, i32, i8), [BiomeId; 64]>>,
}

impl<'a> ChunkWindow<'a> {
    /// The chunk at (`x`, `z`), if it's loaded: for what meshing doesn't cover (block entities' data).
    pub fn chunk(&self, x: i32, z: i32) -> Option<&'a Chunk> {
        self.chunks.get(&(x, z))
    }

    /// Over `chunks`, lit by `light` (which should cover the chunks to be meshed and a ring more).
    /// Fails if a section's biomes don't decode.
    pub fn new(
        blocks: &BlockTable,
        biomes: &BiomeTable,
        chunks: &'a HashMap<(i32, i32), Chunk>,
        light: &'a Light,
    ) -> Result<Self, ChunkError> {
        let air = blocks
            .block_by_name("minecraft:air")
            .map(|b| blocks.default_state(b))
            .ok_or(ChunkError::Invalid("no air in the block table"))?;
        let mut grids = HashMap::new();
        for chunk in chunks.values() {
            for section in chunk.sections.iter().filter(|s| s.has_blocks) {
                grids.insert(
                    (chunk.x, chunk.z, section.y),
                    decode_section(&section.rest, biomes)?,
                );
            }
        }
        Ok(Self {
            chunks,
            light,
            air,
            biomes: Cow::Owned(grids),
        })
    }

    /// Over `chunks` and `light` with biome grids already decoded (the world keeps them, so an edit
    /// need not decode every section again).
    pub fn with_biomes(
        blocks: &BlockTable,
        chunks: &'a HashMap<(i32, i32), Chunk>,
        light: &'a Light,
        biomes: &'a HashMap<(i32, i32, i8), [BiomeId; 64]>,
    ) -> Result<Self, ChunkError> {
        let air = blocks
            .block_by_name("minecraft:air")
            .map(|b| blocks.default_state(b))
            .ok_or(ChunkError::Invalid("no air in the block table"))?;
        Ok(Self {
            chunks,
            light,
            air,
            biomes: Cow::Borrowed(biomes),
        })
    }
}

impl World for ChunkWindow<'_> {
    fn state(&self, x: i32, y: i32, z: i32) -> StateId {
        self.chunks
            .get(&(x >> 4, z >> 4))
            .and_then(|c| c.block((x & 15) as usize, y, (z & 15) as usize))
            .unwrap_or(self.air)
    }

    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        match (self.light.sky(x, y, z), self.light.block(x, y, z)) {
            (Some(sky), Some(block)) => (sky, block),
            // Beyond the lit window, above the world is open sky and below it is dark.
            _ if y >= self.light.min_y => (15, 0),
            _ => (0, 0),
        }
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> BiomeId {
        let Ok(sy) = i8::try_from(y >> 4) else {
            return BiomeId(0);
        };
        self.biomes
            .get(&(x >> 4, z >> 4, sy))
            .map_or(BiomeId(0), |grid| {
                grid[quart_index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize)]
            })
    }
}
