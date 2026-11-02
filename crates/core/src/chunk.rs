//! Chunks (DESIGN.md §6, §13 2026-11-01): sections of paletted blocks, read from and written to
//! the NBT Java stores them as. What isn't modelled yet (biomes, light, heightmaps, block
//! entities, structures, anything else) is kept as the NBT it was and written back untouched; it
//! goes stale where blocks change, until each part is modelled.

use std::fmt;

use crate::block::{BlockTable, StateId};
use crate::nbt::{Compound, Tag};

pub const SECTION_VOLUME: usize = 4096;

/// Where block (`x`, `y`, `z`), each 0..16, is in a section's 4096: Java's `y << 8 | z << 4 | x`.
pub fn index(x: usize, y: usize, z: usize) -> usize {
    debug_assert!(x < 16 && y < 16 && z < 16);
    y << 8 | z << 4 | x
}

/// The blocks of one 16x16x16 section, as Java's paletted container holds them: none to store when
/// every block is one state, otherwise indices into a palette, packed `bits` each into longs with
/// no index spanning two (so 64 / `bits` to a long, the rest of it unused).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocks {
    palette: Vec<StateId>,
    /// 0 for a single state; otherwise at least 4.
    bits: u8,
    data: Vec<u64>,
}

fn ceil_log2(n: usize) -> u8 {
    (usize::BITS - n.saturating_sub(1).leading_zeros()) as u8
}

fn longs_for(bits: u8) -> usize {
    SECTION_VOLUME.div_ceil(64 / bits as usize)
}

impl Blocks {
    pub fn filled(state: StateId) -> Self {
        Self {
            palette: vec![state],
            bits: 0,
            data: Vec::new(),
        }
    }

    pub fn get(&self, i: usize) -> StateId {
        if self.bits == 0 {
            return self.palette[0];
        }
        self.palette[self.read(i)]
    }

    /// Sets block `i`, returning what it was.
    pub fn set(&mut self, i: usize, state: StateId) -> StateId {
        let old = self.get(i);
        if old == state {
            return old;
        }
        let at = match self.palette.iter().position(|&s| s == state) {
            Some(at) => at,
            None => {
                self.palette.push(state);
                if self.palette.len() > 1 << self.bits {
                    self.repack(self.palette.len());
                }
                self.palette.len() - 1
            }
        };
        self.write(i, at);
        old
    }

    /// The distinct states used, in the order a scan first meets them; and how many are in the
    /// palette, which only grows (as Java's does) until the section is saved.
    pub fn used(&self) -> Vec<StateId> {
        let mut seen = Vec::new();
        for i in 0..SECTION_VOLUME {
            let state = self.get(i);
            if !seen.contains(&state) {
                seen.push(state);
            }
        }
        seen
    }

    /// From a saved palette and its packed data (empty when the palette has one entry, as Java
    /// writes it).
    pub fn from_packed(palette: Vec<StateId>, data: &[i64]) -> Result<Self, ChunkError> {
        match palette.len() {
            0 => return Err(ChunkError::Invalid("an empty block palette")),
            1 => {
                return Ok(Self {
                    palette,
                    bits: 0,
                    data: Vec::new(),
                });
            }
            _ => {}
        }
        let bits = ceil_log2(palette.len()).max(4);
        if data.len() != longs_for(bits) {
            return Err(ChunkError::Invalid("block data of the wrong length"));
        }
        let blocks = Self {
            palette,
            bits,
            data: data.iter().map(|&l| l as u64).collect(),
        };
        if (0..SECTION_VOLUME).any(|i| blocks.read(i) >= blocks.palette.len()) {
            return Err(ChunkError::Invalid("a block index outside its palette"));
        }
        Ok(blocks)
    }

    /// The palette and data Java would save: only the states in use, in the order they're first
    /// met, packed to the fewest bits (at least 4); no data for a single state.
    pub fn to_packed(&self) -> (Vec<StateId>, Vec<i64>) {
        let used = self.used();
        if used.len() == 1 {
            return (used, Vec::new());
        }
        let mut packed = Self {
            palette: used.clone(),
            bits: ceil_log2(used.len()).max(4),
            data: Vec::new(),
        };
        packed.data = vec![0; longs_for(packed.bits)];
        for i in 0..SECTION_VOLUME {
            let at = used.iter().position(|&s| s == self.get(i)).unwrap();
            packed.write(i, at);
        }
        (used, packed.data.iter().map(|&l| l as i64).collect())
    }

    fn read(&self, i: usize) -> usize {
        let per = 64 / self.bits as usize;
        let shift = (i % per) * self.bits as usize;
        (self.data[i / per] >> shift & ((1 << self.bits) - 1)) as usize
    }

    fn write(&mut self, i: usize, value: usize) {
        let per = 64 / self.bits as usize;
        let shift = (i % per) * self.bits as usize;
        let mask = ((1u64 << self.bits) - 1) << shift;
        let long = &mut self.data[i / per];
        *long = *long & !mask | (value as u64) << shift;
    }

    /// Widens the indices to hold a palette of `size` (the new entry, the last, not yet written).
    fn repack(&mut self, size: usize) {
        let bits = ceil_log2(size).max(4);
        let old = std::mem::take(&mut self.data);
        let old_bits = self.bits;
        let mut wide = Self {
            palette: Vec::new(),
            bits,
            data: vec![0; longs_for(bits)],
        };
        if old_bits != 0 {
            let narrow = Self {
                palette: Vec::new(),
                bits: old_bits,
                data: old,
            };
            for i in 0..SECTION_VOLUME {
                wide.write(i, narrow.read(i));
            }
        }
        self.bits = bits;
        self.data = wide.data;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// The section's height in sections: block y 0..16 is 0, -64..-48 is -4.
    pub y: i8,
    pub blocks: Blocks,
    /// Whether the section stored blocks: the game's sections just outside the world's height hold
    /// only light, and are written back so.
    pub has_blocks: bool,
    /// Everything else the section's compound held (biomes, light).
    pub rest: Compound,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub x: i32,
    pub z: i32,
    pub data_version: i32,
    /// By `y`, ascending.
    pub sections: Vec<Section>,
    /// Everything else the chunk's compound held.
    pub rest: Compound,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ChunkError {
    Invalid(&'static str),
    /// A block the table doesn't have: a newer release's, or a mod's.
    UnknownBlock(String),
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChunkError::Invalid(what) => write!(f, "bad chunk: {what}"),
            ChunkError::UnknownBlock(name) => write!(f, "bad chunk: unknown block {name}"),
        }
    }
}

impl std::error::Error for ChunkError {}

impl Chunk {
    /// A chunk as stored (1.18 onward: `xPos`, `zPos`, `sections`).
    pub fn from_nbt(mut root: Compound, table: &BlockTable) -> Result<Self, ChunkError> {
        let int = |root: &Compound, key, what| match root.get(key) {
            Some(Tag::Int(v)) => Ok(*v),
            _ => Err(ChunkError::Invalid(what)),
        };
        let x = int(&root, "xPos", "no xPos")?;
        let z = int(&root, "zPos", "no zPos")?;
        let data_version = int(&root, "DataVersion", "no DataVersion")?;
        let Some(Tag::List(_, listed)) = root.remove("sections") else {
            return Err(ChunkError::Invalid("no sections"));
        };
        let mut sections = Vec::with_capacity(listed.len());
        for tag in listed {
            let Tag::Compound(mut c) = tag else {
                return Err(ChunkError::Invalid("a section that isn't a compound"));
            };
            let y = match c.remove("Y") {
                Some(Tag::Byte(y)) => y,
                _ => return Err(ChunkError::Invalid("a section without Y")),
            };
            let (blocks, has_blocks) = match c.remove("block_states") {
                Some(Tag::Compound(states)) => (blocks_from_nbt(&states, table)?, true),
                Some(_) => return Err(ChunkError::Invalid("block_states that isn't a compound")),
                None => (Blocks::filled(air(table)?), false),
            };
            sections.push(Section {
                y,
                blocks,
                has_blocks,
                rest: c,
            });
        }
        sections.sort_by_key(|s| s.y);
        if sections.windows(2).any(|w| w[0].y == w[1].y) {
            return Err(ChunkError::Invalid("two sections at one height"));
        }
        Ok(Self {
            x,
            z,
            data_version,
            sections,
            rest: root,
        })
    }

    pub fn to_nbt(&self, table: &BlockTable) -> Compound {
        let mut root = self.rest.clone();
        root.insert("xPos", Tag::Int(self.x));
        root.insert("zPos", Tag::Int(self.z));
        root.insert("DataVersion", Tag::Int(self.data_version));
        let sections = self
            .sections
            .iter()
            .map(|s| {
                let mut c = Compound(vec![("Y".into(), Tag::Byte(s.y))]);
                c.0.extend(s.rest.0.iter().cloned());
                if s.has_blocks {
                    c.insert(
                        "block_states",
                        Tag::Compound(blocks_to_nbt(&s.blocks, table)),
                    );
                }
                Tag::Compound(c)
            })
            .collect();
        root.insert("sections", Tag::List(10, sections));
        root
    }

    fn section_at(&self, y: i32) -> Option<&Section> {
        let sy = i8::try_from(y >> 4).ok()?;
        self.sections
            .binary_search_by_key(&sy, |s| s.y)
            .ok()
            .map(|i| &self.sections[i])
    }

    /// The block at (`x`, `z`) within the chunk, 0..16, and block height `y`; none where the chunk
    /// has no section (air, the caller's to say).
    pub fn block(&self, x: usize, y: i32, z: usize) -> Option<StateId> {
        let section = self.section_at(y)?;
        Some(section.blocks.get(index(x, (y & 15) as usize, z)))
    }

    /// Sets a block, making its section (filled with `air`) if the chunk has none there.
    pub fn set_block(
        &mut self,
        x: usize,
        y: i32,
        z: usize,
        state: StateId,
        air: StateId,
    ) -> Option<StateId> {
        let sy = i8::try_from(y >> 4).ok()?;
        let at = match self.sections.binary_search_by_key(&sy, |s| s.y) {
            Ok(at) => at,
            Err(at) => {
                self.sections.insert(
                    at,
                    Section {
                        y: sy,
                        blocks: Blocks::filled(air),
                        has_blocks: true,
                        rest: Compound::default(),
                    },
                );
                at
            }
        };
        self.sections[at].has_blocks = true;
        Some(
            self.sections[at]
                .blocks
                .set(index(x, (y & 15) as usize, z), state),
        )
    }
}

fn air(table: &BlockTable) -> Result<StateId, ChunkError> {
    table
        .block_by_name("minecraft:air")
        .map(|b| table.default_state(b))
        .ok_or(ChunkError::Invalid("no air in the block table"))
}

fn blocks_from_nbt(states: &Compound, table: &BlockTable) -> Result<Blocks, ChunkError> {
    let Some(Tag::List(_, entries)) = states.get("palette") else {
        return Err(ChunkError::Invalid("block_states without a palette"));
    };
    let palette = entries
        .iter()
        .map(|entry| match entry {
            Tag::Compound(c) => state_from_nbt(c, table),
            _ => Err(ChunkError::Invalid("a palette entry that isn't a compound")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let data = match states.get("data") {
        Some(Tag::LongArray(data)) => data.as_slice(),
        Some(_) => return Err(ChunkError::Invalid("block data that isn't a long array")),
        None => &[],
    };
    Blocks::from_packed(palette, data)
}

fn blocks_to_nbt(blocks: &Blocks, table: &BlockTable) -> Compound {
    let (palette, data) = blocks.to_packed();
    let mut c = Compound(vec![(
        "palette".into(),
        Tag::List(
            10,
            palette
                .iter()
                .map(|&s| Tag::Compound(state_to_nbt(s, table)))
                .collect(),
        ),
    )]);
    if !data.is_empty() {
        c.insert("data", Tag::LongArray(data));
    }
    c
}

/// A palette entry (`Name`, and `Properties` of strings): properties it leaves out take the
/// block's default, and ones the block doesn't have are ignored, as Java does.
pub fn state_from_nbt(entry: &Compound, table: &BlockTable) -> Result<StateId, ChunkError> {
    let Some(Tag::String(name)) = entry.get("Name") else {
        return Err(ChunkError::Invalid("a palette entry without a Name"));
    };
    let block = table
        .block_by_name(name)
        .ok_or_else(|| ChunkError::UnknownBlock(name.clone()))?;
    let default = table.default_state(block);
    let given = entry.get("Properties").and_then(Tag::as_compound);
    let values: Vec<usize> = table
        .properties(block)
        .iter()
        .enumerate()
        .map(|(p, property)| {
            given
                .and_then(|g| g.get(&property.name))
                .and_then(Tag::as_str)
                .and_then(|v| property.values.iter().position(|x| x == v))
                .unwrap_or_else(|| table.value(default, p))
        })
        .collect();
    table
        .state(block, &values)
        .ok_or(ChunkError::Invalid("a state out of range"))
}

pub fn state_to_nbt(state: StateId, table: &BlockTable) -> Compound {
    let block = table.block_of(state);
    let mut c = Compound(vec![("Name".into(), Tag::String(table.name(block).into()))]);
    let properties = table.properties(block);
    if !properties.is_empty() {
        c.insert(
            "Properties",
            Tag::Compound(Compound(
                properties
                    .iter()
                    .enumerate()
                    .map(|(p, property)| {
                        (
                            property.name.clone(),
                            Tag::String(property.values[table.value(state, p)].clone()),
                        )
                    })
                    .collect(),
            )),
        );
    }
    c
}
