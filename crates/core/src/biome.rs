//! Biomes (DESIGN.md §5): the table of what the game has, read from its data at build time
//! (`biomes.bin`), and a section's biomes as saved: a 4x4x4 grid of palette indices, one per 4
//! blocks each way, packed as Java's paletted containers pack them (no index spans two longs).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::chunk::ChunkError;
use crate::nbt::{Compound, Tag};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct BiomeId(pub u16);

/// How a biome changes the grass colour from the colour map's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum GrassModifier {
    None,
    DarkForest,
    Swamp,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BiomeData {
    /// With its namespace: `minecraft:plains`.
    pub name: String,
    pub temperature: f32,
    pub downfall: f32,
    /// `temperature_modifier` is `frozen`.
    pub frozen: bool,
    pub grass_modifier: GrassModifier,
    /// RGB, 0xRRGGBB.
    pub water_color: u32,
    /// Fixed colours, where the biome sets them instead of reading the colour maps.
    pub grass_color: Option<u32>,
    pub foliage_color: Option<u32>,
    pub dry_foliage_color: Option<u32>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct TableData {
    pub biomes: Vec<BiomeData>,
}

#[derive(Debug)]
pub struct BiomeTable {
    data: TableData,
    by_name: HashMap<String, BiomeId>,
}

impl BiomeTable {
    pub fn new(data: TableData) -> Result<Self, String> {
        if data.biomes.len() > usize::from(u16::MAX) {
            return Err("too many biomes".into());
        }
        let mut by_name = HashMap::new();
        for (i, biome) in data.biomes.iter().enumerate() {
            if by_name
                .insert(biome.name.clone(), BiomeId(i as u16))
                .is_some()
            {
                return Err(format!("biome {} twice", biome.name));
            }
        }
        Ok(Self { data, by_name })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::new(postcard::from_bytes(bytes).map_err(|e| e.to_string())?)
    }

    pub fn len(&self) -> usize {
        self.data.biomes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.biomes.is_empty()
    }

    pub fn by_name(&self, name: &str) -> Option<BiomeId> {
        self.by_name.get(name).copied()
    }

    pub fn get(&self, id: BiomeId) -> &BiomeData {
        &self.data.biomes[id.0 as usize]
    }
}

/// Where the biome of block (`x`, `y`, `z`), each 0..16 within the section, is in the 64: the
/// game's `y << 4 | z << 2 | x` on quarter coordinates.
pub fn quart_index(x: usize, y: usize, z: usize) -> usize {
    (y >> 2) << 4 | (z >> 2) << 2 | (x >> 2)
}

fn ceil_log2(n: usize) -> u32 {
    usize::BITS - n.saturating_sub(1).leading_zeros()
}

/// The 64 biomes of a section, from its `biomes` compound (a palette of names, and `data` unless
/// there is one name).
pub fn decode_section(section: &Compound, table: &BiomeTable) -> Result<[BiomeId; 64], ChunkError> {
    let Some(Tag::Compound(biomes)) = section.get("biomes") else {
        return Err(ChunkError::Invalid("a section without biomes"));
    };
    let Some(Tag::List(_, names)) = biomes.get("palette") else {
        return Err(ChunkError::Invalid("biomes without a palette"));
    };
    let palette = names
        .iter()
        .map(|n| match n.as_str() {
            Some(name) => table
                .by_name(name)
                .ok_or_else(|| ChunkError::UnknownBlock(name.into())),
            None => Err(ChunkError::Invalid("a biome name that isn't a string")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    match palette.len() {
        0 => return Err(ChunkError::Invalid("an empty biome palette")),
        1 => return Ok([palette[0]; 64]),
        _ => {}
    }
    let Some(Tag::LongArray(data)) = biomes.get("data") else {
        return Err(ChunkError::Invalid("biomes with a palette and no data"));
    };
    let bits = ceil_log2(palette.len());
    let per = 64 / bits as usize;
    if data.len() != 64usize.div_ceil(per) {
        return Err(ChunkError::Invalid("biome data of the wrong length"));
    }
    let mut grid = [palette[0]; 64];
    for (i, slot) in grid.iter_mut().enumerate() {
        let index =
            (data[i / per] as u64 >> ((i % per) as u32 * bits) & ((1 << bits) - 1)) as usize;
        *slot = *palette
            .get(index)
            .ok_or(ChunkError::Invalid("a biome index outside its palette"))?;
    }
    Ok(grid)
}
