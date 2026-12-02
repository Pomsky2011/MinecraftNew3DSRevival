//! Blocks and their states (DESIGN.md §5, §13 2026-11-01). What exists, and every state's
//! attributes, is data the game has only as code: `lcer-build` has a helper walk the registry and
//! writes a [`TableData`], which [`BlockTable`] indexes. What blocks do stays written here.
//!
//! The game numbers states with Java's global ids; we number them densely in table order
//! ([`StateId`]) and map at the edges ([`BlockTable::java_id`], [`BlockTable::from_java_id`]) for
//! saves, the protocol and the parity tests.
//!
//! A block's states are laid out one after another, the first property varying slowest and the
//! last fastest, as the game's own state list is, so a state's property values are arithmetic on
//! its offset in the block; none are stored per state.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// A state, numbered densely in table order. Not Java's global id.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct StateId(pub u16);

/// A block, numbered in registry order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct BlockId(pub u16);

/// Bits of [`StateData::flags`].
pub mod flags {
    pub const OCCLUDES: u8 = 1;
    pub const AIR: u8 = 2;
    pub const HAS_FLUID: u8 = 4;
    pub const RANDOM_TICKS: u8 = 8;
    pub const REPLACEABLE: u8 = 16;
    /// Light passing the block depends on its shape (stairs, slabs), not only `light_block`.
    pub const SHAPE_LIGHT: u8 = 32;
    /// The game's `BlockState.isSolid`: a collision shape that nearly fills the block.
    pub const SOLID: u8 = 64;
}

/// A side of a block, in the game's order (its bit in a state's `face_full` and `skips_same`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Face {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Face {
    pub const ALL: [Face; 6] = [
        Face::Down,
        Face::Up,
        Face::North,
        Face::South,
        Face::West,
        Face::East,
    ];

    pub fn opposite(self) -> Face {
        Face::ALL[self as usize ^ 1]
    }

    /// One block over that way: (x, y, z). North is -z, east +x, as the game's.
    pub fn offset(self) -> (i32, i32, i32) {
        match self {
            Face::Down => (0, -1, 0),
            Face::Up => (0, 1, 0),
            Face::North => (0, 0, -1),
            Face::South => (0, 0, 1),
            Face::West => (-1, 0, 0),
            Face::East => (1, 0, 0),
        }
    }
}

/// Which pass draws a state's quads, as the game's chunk section layers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Layer {
    Solid,
    /// Fully opaque or fully clear texels.
    Cutout,
    Translucent,
    Tripwire,
}

/// What colours a block's tinted quads: from the biome's colour, or one the state fixes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Tint {
    Grass,
    Foliage,
    DryFoliage,
    Water,
    /// 0xRRGGBB.
    Fixed(u32),
}

/// One provider result: `state` (dense index) tints quads of the tint indices in `mask` (bit i for
/// index i) this way.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TintData {
    pub state: u32,
    pub mask: u8,
    pub tint: Tint,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PropertyData {
    pub name: String,
    /// In the game's order.
    pub values: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BlockData {
    /// With its namespace: `minecraft:stone`.
    pub name: String,
    pub properties: Vec<PropertyData>,
    /// The default state, as an offset into the block's states.
    pub default: u32,
}

/// What moving through a state asks of it, as the game caches it per state (DESIGN.md §14 step 4).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Physics {
    /// How slippery the block is to stand on (0.6, ice 0.98).
    pub friction: f32,
    /// How much it slows walking through it (soul sand, honey), 1 for none.
    pub speed_factor: f32,
    /// How much it dampens jumping (honey), 1 for none.
    pub jump_factor: f32,
    /// The block's position shifts its shape (flowers, bamboo), by an offset not stored here.
    pub offset: bool,
    /// The block is in the game's `climbable` tag (ladders, vines, scaffolding): a body in it climbs.
    pub climbable: bool,
    /// The collision shape as boxes, `[min x, min y, min z, max x, max y, max z]` in the block.
    pub boxes: Vec<[f64; 6]>,
}

impl Default for Physics {
    /// What a state with no data of its own gets: ordinary, with nothing to collide with.
    fn default() -> Self {
        Self {
            friction: 0.6,
            speed_factor: 1.0,
            jump_factor: 1.0,
            offset: false,
            climbable: false,
            boxes: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StateData {
    pub java_id: u32,
    pub light: u8,
    /// How much the block dims light passing through it, 0..=15.
    pub light_block: u8,
    pub flags: u8,
    /// Bit `Face as u8` set when the state's side that way is a full square, which hides a face
    /// of a block against it.
    pub face_full: u8,
    /// Bit set when a state of its own kind beside it that way hides its face (glass against glass).
    pub skips_same: u8,
    pub layer: Layer,
    /// Its entry in the table's `physics`.
    pub phys: u32,
}

/// The table as `lcer-build` writes it (postcard): the blocks, and all their states in the same
/// order.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct TableData {
    pub blocks: Vec<BlockData>,
    pub states: Vec<StateData>,
    /// By state, then mask.
    pub tints: Vec<TintData>,
    /// What each state asks of movement, deduplicated; a state's `phys` indexes it. Empty for a table
    /// from before the helper said, which gives every state the default.
    pub physics: Vec<Physics>,
}

/// Which fluid a state holds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FluidKind {
    Water,
    Lava,
}

/// The fluid in a state, as the game's `FluidState` (a flowing and a still one of a kind count as
/// the same fluid, as `Fluid.isSame`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fluid {
    pub kind: FluidKind,
    /// 1..=8: how full the block is, in ninths; 8 for a source and for a falling fluid.
    pub amount: u8,
    /// Falling water or lava (the game's `level` 8 and over): full height, flowing down.
    pub falling: bool,
}

impl Fluid {
    /// How high the fluid stands in its own block (`FluidState.getOwnHeight`).
    pub fn own_height(self) -> f32 {
        f32::from(self.amount) / 9.0
    }
}

#[derive(Debug)]
pub struct BlockTable {
    data: TableData,
    /// Each block's first state, plus the total at the end.
    first: Vec<u32>,
    by_name: HashMap<String, BlockId>,
    /// Java's global id to our state; `u16::MAX` where Java has no state.
    from_java: Vec<u16>,
    /// Which blocks are leaves (named `*_leaves`).
    leaves: Vec<bool>,
    /// The fluid each state holds, by state.
    fluids: Vec<Option<Fluid>>,
    /// Which blocks are the game's `HalfTransparentBlock`s (glass, ice, slime...).
    half_transparent: Vec<bool>,
}

impl BlockTable {
    pub fn new(mut data: TableData) -> Result<Self, String> {
        if data.physics.is_empty() {
            data.physics.push(Physics::default());
        }
        if data
            .states
            .iter()
            .any(|s| s.phys as usize >= data.physics.len())
        {
            return Err("a state's physics is out of range".into());
        }
        let mut first = Vec::with_capacity(data.blocks.len() + 1);
        let mut total = 0u32;
        for block in &data.blocks {
            first.push(total);
            let count = block
                .properties
                .iter()
                .try_fold(1u32, |n, p| n.checked_mul(p.values.len() as u32))
                .ok_or_else(|| format!("{}: too many states", block.name))?;
            if block.default >= count {
                return Err(format!(
                    "{}: default state {} of {count}",
                    block.name, block.default
                ));
            }
            total += count;
        }
        first.push(total);
        if total as usize != data.states.len() {
            return Err(format!(
                "{total} states from the properties, {} listed",
                data.states.len()
            ));
        }
        if total > u32::from(u16::MAX) {
            return Err(format!("{total} states don't fit a StateId"));
        }
        if data.tints.windows(2).any(|w| w[0].state > w[1].state)
            || data
                .tints
                .iter()
                .any(|t| t.state as usize >= data.states.len())
        {
            return Err("tints out of order or out of range".into());
        }
        let top = data
            .states
            .iter()
            .map(|s| s.java_id)
            .max()
            .map_or(0, |m| m as usize + 1);
        let mut from_java = vec![u16::MAX; top];
        for (i, state) in data.states.iter().enumerate() {
            if from_java[state.java_id as usize] != u16::MAX {
                return Err(format!("Java state id {} twice", state.java_id));
            }
            from_java[state.java_id as usize] = i as u16;
        }
        let mut by_name = HashMap::with_capacity(data.blocks.len());
        for (i, block) in data.blocks.iter().enumerate() {
            if by_name
                .insert(block.name.clone(), BlockId(i as u16))
                .is_some()
            {
                return Err(format!("block {} twice", block.name));
            }
        }
        let leaves = data
            .blocks
            .iter()
            .map(|b| b.name.ends_with("_leaves"))
            .collect();
        let fluids = fluids_of(&data, &first);
        let half_transparent = data
            .blocks
            .iter()
            .map(|b| is_half_transparent(&b.name))
            .collect();
        Ok(Self {
            data,
            first,
            by_name,
            from_java,
            leaves,
            fluids,
            half_transparent,
        })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::new(postcard::from_bytes(bytes).map_err(|e| e.to_string())?)
    }

    pub fn block_count(&self) -> usize {
        self.data.blocks.len()
    }

    pub fn state_count(&self) -> usize {
        self.data.states.len()
    }

    pub fn block_by_name(&self, name: &str) -> Option<BlockId> {
        self.by_name.get(name).copied()
    }

    pub fn name(&self, block: BlockId) -> &str {
        &self.data.blocks[block.0 as usize].name
    }

    pub fn properties(&self, block: BlockId) -> &[PropertyData] {
        &self.data.blocks[block.0 as usize].properties
    }

    /// Whether `block` is a kind of leaves, which the game draws with every face of a canopy (and
    /// the mesher can leave the ones between two leaves out, as Fast graphics does).
    pub fn is_leaves(&self, block: BlockId) -> bool {
        self.leaves[block.0 as usize]
    }

    /// Whether `block` is a kind of glass, ice, slime or honey: what the game gives water a flat
    /// overlay against instead of a side (`HalfTransparentBlock`).
    pub fn half_transparent(&self, block: BlockId) -> bool {
        self.half_transparent[block.0 as usize]
    }

    pub fn block_of(&self, state: StateId) -> BlockId {
        // The last block that starts at or before the state.
        let after = self
            .first
            .partition_point(|&start| start <= u32::from(state.0));
        BlockId((after - 1) as u16)
    }

    /// How many states `block` has.
    pub fn states_in(&self, block: BlockId) -> usize {
        let i = block.0 as usize;
        (self.first[i + 1] - self.first[i]) as usize
    }

    /// The default state's offset into the block's states.
    pub fn default_offset(&self, block: BlockId) -> usize {
        self.data.blocks[block.0 as usize].default as usize
    }

    pub fn default_state(&self, block: BlockId) -> StateId {
        let i = block.0 as usize;
        StateId((self.first[i] + self.data.blocks[i].default) as u16)
    }

    /// The state of `block` with each property at the given value index.
    pub fn state(&self, block: BlockId, values: &[usize]) -> Option<StateId> {
        let properties = self.properties(block);
        if values.len() != properties.len() {
            return None;
        }
        let mut offset = 0usize;
        for (property, &value) in properties.iter().zip(values) {
            if value >= property.values.len() {
                return None;
            }
            offset = offset * property.values.len() + value;
        }
        Some(StateId(
            (self.first[block.0 as usize] as usize + offset) as u16,
        ))
    }

    /// The value index property `property` of `block` has in `state`.
    pub fn value(&self, state: StateId, property: usize) -> usize {
        let block = self.block_of(state);
        let properties = self.properties(block);
        let mut offset = (u32::from(state.0) - self.first[block.0 as usize]) as usize;
        // Peel the faster properties off the end.
        for p in properties[property + 1..].iter().rev() {
            offset /= p.values.len();
        }
        offset % properties[property].values.len()
    }

    /// `state` with one property changed.
    pub fn with(&self, state: StateId, property: usize, value: usize) -> Option<StateId> {
        let block = self.block_of(state);
        let mut values: Vec<usize> = (0..self.properties(block).len())
            .map(|p| self.value(state, p))
            .collect();
        *values.get_mut(property)? = value;
        self.state(block, &values)
    }

    pub fn java_id(&self, state: StateId) -> u32 {
        self.data.states[state.0 as usize].java_id
    }

    pub fn from_java_id(&self, java_id: u32) -> Option<StateId> {
        match self.from_java.get(java_id as usize) {
            Some(&u16::MAX) | None => None,
            Some(&i) => Some(StateId(i)),
        }
    }

    pub fn light_emission(&self, state: StateId) -> u8 {
        self.data.states[state.0 as usize].light
    }

    pub fn light_block(&self, state: StateId) -> u8 {
        self.data.states[state.0 as usize].light_block
    }

    /// Whether `state`'s side `face` is a full square.
    pub fn face_full(&self, state: StateId, face: Face) -> bool {
        self.data.states[state.0 as usize].face_full >> face as u8 & 1 != 0
    }

    pub fn skips_same(&self, state: StateId, face: Face) -> bool {
        self.data.states[state.0 as usize].skips_same >> face as u8 & 1 != 0
    }

    /// How the quads of tint `index` on `state` are coloured; none if untinted.
    pub fn tint(&self, state: StateId, index: u8) -> Option<Tint> {
        let at = u32::from(state.0);
        let from = self.data.tints.partition_point(|t| t.state < at);
        self.data.tints[from..]
            .iter()
            .take_while(|t| t.state == at)
            .find(|t| t.mask >> index & 1 != 0)
            .map(|t| t.tint)
    }

    pub fn layer(&self, state: StateId) -> Layer {
        self.data.states[state.0 as usize].layer
    }

    pub fn has_flag(&self, state: StateId, flag: u8) -> bool {
        self.data.states[state.0 as usize].flags & flag != 0
    }

    /// The value of a property of `state` by name, as the game names it (`facing` -> `west`).
    pub fn property(&self, state: StateId, name: &str) -> Option<&str> {
        let block = self.block_of(state);
        let properties = self.properties(block);
        let mut offset = state.0 as usize - self.first[block.0 as usize] as usize;
        // The first property is the most significant digit of the offset, the last the least.
        let mut values = vec![0usize; properties.len()];
        for (i, property) in properties.iter().enumerate().rev() {
            values[i] = offset % property.values.len();
            offset /= property.values.len();
        }
        let i = properties.iter().position(|p| p.name == name)?;
        Some(properties[i].values[values[i]].as_str())
    }

    /// What moving through `state` asks of it: friction, speed and jump factors, collision boxes.
    pub fn physics(&self, state: StateId) -> &Physics {
        &self.data.physics[self.data.states[state.0 as usize].phys as usize]
    }

    /// The fluid in `state`: the water and lava blocks by their `level`, anything waterlogged, and
    /// the plants that always hold water.
    pub fn fluid(&self, state: StateId) -> Option<Fluid> {
        self.fluids[state.0 as usize]
    }
}

/// The blocks deriving from the game's `HalfTransparentBlock`: glass (plain, stained, tinted), ice
/// (plain, frosted, blue), slime, honey and the copper grates.
fn is_half_transparent(name: &str) -> bool {
    matches!(
        name,
        "minecraft:glass"
            | "minecraft:tinted_glass"
            | "minecraft:ice"
            | "minecraft:frosted_ice"
            | "minecraft:blue_ice"
            | "minecraft:slime_block"
            | "minecraft:honey_block"
    ) || name.ends_with("_stained_glass")
        || name.ends_with("copper_grate")
}

/// Blocks whose every state holds a source of water, whatever their properties say.
const ALWAYS_WATER: [&str; 5] = [
    "minecraft:kelp",
    "minecraft:kelp_plant",
    "minecraft:seagrass",
    "minecraft:tall_seagrass",
    "minecraft:bubble_column",
];

/// Each state's fluid. The helper's table says only whether a state has one; which it is and how
/// much follows from the block and its properties, as the game's `getFluidState`s have it.
fn fluids_of(data: &TableData, first: &[u32]) -> Vec<Option<Fluid>> {
    let mut fluids = Vec::with_capacity(data.states.len());
    for (b, block) in data.blocks.iter().enumerate() {
        let kind = match block.name.as_str() {
            "minecraft:water" => Some(FluidKind::Water),
            "minecraft:lava" => Some(FluidKind::Lava),
            _ => None,
        };
        let always = ALWAYS_WATER.contains(&block.name.as_str());
        for state in 0..first[b + 1] - first[b] {
            // The first property is the most significant digit of the state's offset.
            let mut rest = state as usize;
            let mut values = vec![""; block.properties.len()];
            for (i, property) in block.properties.iter().enumerate().rev() {
                values[i] = &property.values[rest % property.values.len()];
                rest /= property.values.len();
            }
            let value_of = |name: &str| {
                block
                    .properties
                    .iter()
                    .position(|p| p.name == name)
                    .map(|i| values[i])
            };
            let source = |kind| Fluid {
                kind,
                amount: 8,
                falling: false,
            };
            fluids.push(if let Some(kind) = kind {
                // `level` 0 is a source; 1..=7 flow, one ninth lower each; 8 and over fall.
                match value_of("level").and_then(|v| v.parse::<u8>().ok()) {
                    Some(0) => Some(source(kind)),
                    Some(level @ 1..=7) => Some(Fluid {
                        kind,
                        amount: 8 - level,
                        falling: false,
                    }),
                    Some(_) => Some(Fluid {
                        kind,
                        amount: 8,
                        falling: true,
                    }),
                    None => None,
                }
            } else if always || value_of("waterlogged") == Some("true") {
                Some(source(FluidKind::Water))
            } else {
                None
            });
        }
    }
    fluids
}
