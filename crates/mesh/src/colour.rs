//! The biome colours: the game's colour maps looked up by climate, a biome's own colours over
//! them, and the average over the blend radius around a block (`BiomeColors`).

use lcer_core::biome::{BiomeData, GrassModifier};
use lcer_core::block::{StateId, Tint};

use crate::{Assets, World};

/// The three colour maps (`textures/colormap/grass.png`, `foliage.png`, `dry_foliage.png`), 256 x
/// 256 RGB each, row by row.
pub struct Colormaps {
    pub grass: Vec<u8>,
    pub foliage: Vec<u8>,
    pub dry_foliage: Vec<u8>,
}

impl Colormaps {
    pub const SIDE: usize = 256;

    pub fn new(grass: Vec<u8>, foliage: Vec<u8>, dry_foliage: Vec<u8>) -> Result<Self, String> {
        let size = Self::SIDE * Self::SIDE * 3;
        if [&grass, &foliage, &dry_foliage]
            .iter()
            .any(|m| m.len() != size)
        {
            return Err(format!("a colour map isn't 256 x 256 RGB ({size} bytes)"));
        }
        Ok(Self {
            grass,
            foliage,
            dry_foliage,
        })
    }

    /// From `lcer-build`'s `colormaps.bin`: the three maps one after another.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let size = Self::SIDE * Self::SIDE * 3;
        if bytes.len() != 3 * size {
            return Err(format!(
                "colormaps.bin is {} bytes, not {}",
                bytes.len(),
                3 * size
            ));
        }
        Self::new(
            bytes[..size].to_vec(),
            bytes[size..2 * size].to_vec(),
            bytes[2 * size..].to_vec(),
        )
    }

    /// `GrassColor.get` and its twins: temperature along x, downfall scaled by it along y.
    pub fn look_up(map: &[u8], temperature: f32, downfall: f32) -> u32 {
        let temperature = temperature.clamp(0.0, 1.0);
        let downfall = downfall.clamp(0.0, 1.0) * temperature;
        let x = ((1.0 - temperature) * 255.0) as usize;
        let y = ((1.0 - downfall) * 255.0) as usize;
        let at = (y << 8 | x) * 3;
        u32::from(map[at]) << 16 | u32::from(map[at + 1]) << 8 | u32::from(map[at + 2])
    }
}

fn grass(biome: &BiomeData, maps: &Colormaps) -> u32 {
    let base = biome
        .grass_color
        .unwrap_or_else(|| Colormaps::look_up(&maps.grass, biome.temperature, biome.downfall));
    match biome.grass_modifier {
        GrassModifier::None => base,
        GrassModifier::DarkForest => ((base & 0xFE_FEFE) + 0x28_340A) >> 1 & 0xFF_FFFF,
        // The game picks between two colours by a noise of the position (`Biome.TEMPERATURE_NOISE`
        // family), which isn't reimplemented yet: the lighter of its two, the common one.
        GrassModifier::Swamp => 0x6A_7039,
    }
}

fn foliage(biome: &BiomeData, maps: &Colormaps) -> u32 {
    biome
        .foliage_color
        .unwrap_or_else(|| Colormaps::look_up(&maps.foliage, biome.temperature, biome.downfall))
}

fn dry_foliage(biome: &BiomeData, maps: &Colormaps) -> u32 {
    biome
        .dry_foliage_color
        .unwrap_or_else(|| Colormaps::look_up(&maps.dry_foliage, biome.temperature, biome.downfall))
}

/// The tint of tint index `index` of `state` at a block, as RGB; none when untinted.
pub fn tint(
    world: &dyn World,
    assets: &Assets,
    state: StateId,
    index: u8,
    x: i32,
    y: i32,
    z: i32,
) -> Option<[u8; 3]> {
    let resolve: fn(&BiomeData, &Colormaps) -> u32 = match assets.blocks.tint(state, index)? {
        Tint::Fixed(rgb) => return Some(split(rgb)),
        Tint::Grass => grass,
        Tint::Foliage => foliage,
        Tint::DryFoliage => dry_foliage,
        Tint::Water => |biome, _| biome.water_color,
    };
    Some(blend(world, assets, resolve, x, y, z))
}

/// The water colour at a block (`BiomeColors.getAverageWaterColor`), as RGB.
pub fn water(world: &dyn World, assets: &Assets, x: i32, y: i32, z: i32) -> [u8; 3] {
    blend(world, assets, |biome, _| biome.water_color, x, y, z)
}

/// A colour from the biomes around a block, averaged per channel over the columns within the
/// blend radius, each at its own biome.
fn blend(
    world: &dyn World,
    assets: &Assets,
    resolve: impl Fn(&BiomeData, &Colormaps) -> u32,
    x: i32,
    y: i32,
    z: i32,
) -> [u8; 3] {
    let r = assets.blend_radius.max(0);
    let (mut sum, mut n) = ([0u32; 3], 0u32);
    for dz in -r..=r {
        for dx in -r..=r {
            let biome = assets.biomes.get(world.biome(x + dx, y, z + dz));
            let [cr, cg, cb] = split(resolve(biome, assets.colormaps));
            sum[0] += u32::from(cr);
            sum[1] += u32::from(cg);
            sum[2] += u32::from(cb);
            n += 1;
        }
    }
    sum.map(|s| (s / n) as u8)
}

fn split(rgb: u32) -> [u8; 3] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}
