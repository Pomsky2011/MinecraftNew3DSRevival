//! Chunk sections turned into quads (DESIGN.md §7): each block's models picked as the game picks
//! them, their faces culled against what's beside them, coloured by the biome, and lit by the
//! light in front of them. No drawing: the client uploads what comes out.
//!
//! Fluids (water, lava) have no model quads, since the game draws them from their heights: `fluid`
//! meshes them.

mod colour;
mod fluid;
mod window;

use lcer_assets::blockentity::Table as BlockEntityTable;
pub use lcer_assets::blockentity::{Cut, TextureRef};
use lcer_assets::modeldata::{FIXED_ONE, ModelData, SpriteRef};
use lcer_assets::statemodels::StateModels;
use lcer_core::biome::{BiomeId, BiomeTable};
use lcer_core::block::{BlockTable, Face, Layer, StateId, flags};
use lcer_core::random::{JavaRandom, position_seed};

pub use colour::{Colormaps, tint};
pub use fluid::FluidSprites;
pub use window::ChunkWindow;

/// What the mesher asks of the world around a section, in absolute block coordinates. Anything
/// outside what's loaded answers as open air, fully lit by the sky.
pub trait World {
    fn state(&self, x: i32, y: i32, z: i32) -> StateId;
    /// Sky and block light, 0..=15 each.
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8);
    fn biome(&self, x: i32, y: i32, z: i32) -> BiomeId;
}

/// Everything built from the game's data that meshing reads.
pub struct Assets<'a> {
    pub blocks: &'a BlockTable,
    pub models: &'a ModelData,
    pub states: &'a StateModels,
    pub biomes: &'a BiomeTable,
    pub colormaps: &'a Colormaps,
    /// Biome colours are averaged over (2r+1)^2 columns; the game's default is 2.
    pub blend_radius: i32,
    /// Each exposed leaf face (but a bottom one) gets a darker copy this far inside the block, so
    /// a canopy looks dense through the holes in the leaf texture; 0 for none.
    pub leaf_depth: f32,
    /// An overlay quad (a grass side's fringe, on its base's plane) is lifted this far off the face,
    /// so it passes a depth test whatever happens to equal depths; 0 for none.
    pub overlay_lift: f32,
    /// The sprites water and lava show; none leaves fluids out.
    pub fluid_sprites: Option<FluidSprites>,
    /// Block entities (chests, signs, beds…) baked at rest; none leaves them out.
    pub block_entities: Option<&'a BlockEntityTable>,
}

/// One quad, with positions in blocks from the section's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub positions: [[f32; 3]; 4],
    /// Within the sprite, in 1/4096 of it.
    pub uvs: [[i16; 2]; 4],
    pub sprite: SpriteRef,
    /// Tint times the direction's shading, 0..=255.
    pub colour: [u8; 3],
    /// The light in front of the face.
    pub sky: u8,
    pub block: u8,
    /// The block is a kind of leaves, which the client draws as a semi-opaque layer.
    pub leaves: bool,
    /// Another quad of its model lies exactly under it (a grass block's side fringe over its dirt):
    /// it must be drawn after that one, which the client's grouping by atlas page doesn't keep.
    pub overlay: bool,
}

/// A face of a block entity, with positions in blocks from the section's corner. Its texture is
/// any atlas's sprite or a texture of its own, so it isn't a `Quad`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityQuad {
    pub positions: [[f32; 3]; 4],
    /// Over the sprite or texture, 0 to 1.
    pub uvs: [[f32; 2]; 4],
    pub texture: TextureRef,
    /// The draw's tint times the level's two lights on the face, 0..=255; and the tint's alpha.
    pub colour: [u8; 4],
    /// The light at the block entity's own block, as the game lights it.
    pub sky: u8,
    pub block: u8,
    pub cut: Cut,
}

/// The quads of one section, by the pass that draws them.
#[derive(Default, Debug)]
pub struct SectionMesh {
    pub solid: Vec<Quad>,
    pub cutout: Vec<Quad>,
    pub translucent: Vec<Quad>,
    pub tripwire: Vec<Quad>,
    /// Block entities' faces, each saying how it's cut.
    pub entities: Vec<EntityQuad>,
}

impl SectionMesh {
    pub fn layer(&self, layer: Layer) -> &[Quad] {
        match layer {
            Layer::Solid => &self.solid,
            Layer::Cutout => &self.cutout,
            Layer::Translucent => &self.translucent,
            Layer::Tripwire => &self.tripwire,
        }
    }

    fn layer_mut(&mut self, layer: Layer) -> &mut Vec<Quad> {
        match layer {
            Layer::Solid => &mut self.solid,
            Layer::Cutout => &mut self.cutout,
            Layer::Translucent => &mut self.translucent,
            Layer::Tripwire => &mut self.tripwire,
        }
    }

    pub fn len(&self) -> usize {
        self.solid.len()
            + self.cutout.len()
            + self.translucent.len()
            + self.tripwire.len()
            + self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// How bright an entity's face is for its normal: the level's two lights (`minecraft_mix_light`), a
/// floor of 0.4 and the rest from lights toward (0.2, 1, -0.7) and (-0.2, 1, 0.7).
pub fn entity_shade(normal: [f32; 3]) -> f32 {
    fn unit(v: [f32; 3]) -> [f32; 3] {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
        v.map(|c| c / l)
    }
    let n = unit(normal);
    let dot = |l: [f32; 3]| {
        let l = unit(l);
        (l[0] * n[0] + l[1] * n[1] + l[2] * n[2]).max(0.0)
    };
    ((dot([0.2, 1.0, -0.7]) + dot([-0.2, 1.0, 0.7])) * 0.6 + 0.4).min(1.0)
}

/// How bright a face is for its direction when the model asks for shading: the game's own.
fn direction_shade(face: Face) -> f32 {
    match face {
        Face::Down => 0.5,
        Face::Up => 1.0,
        Face::North | Face::South => 0.8,
        Face::West | Face::East => 0.6,
    }
}

fn face_of(d: lcer_assets::model::Direction) -> Face {
    // Both enumerate down, up, north, south, west, east.
    Face::ALL[d as usize]
}

/// Whether the face of the block `state`, looking `face` at `neighbour`, is hidden (the game's
/// `Block.shouldRenderFace`, with the neighbour's covering faces taken from the table).
fn hidden(blocks: &BlockTable, state: StateId, neighbour: StateId, face: Face) -> bool {
    let same_kind = blocks.block_of(state) == blocks.block_of(neighbour);
    if same_kind && blocks.skips_same(state, face) {
        return true;
    }
    // Leaves beside leaves: none of the faces between are seen through the one in front, but each
    // costs the GPU its pixels, many layers deep; Fast graphics leaves them out, and so do we.
    if same_kind && blocks.is_leaves(blocks.block_of(state)) {
        return true;
    }
    blocks.has_flag(neighbour, flags::OCCLUDES) && blocks.face_full(neighbour, face.opposite())
}

/// Meshes the section at section height `sy` of the chunk at (`cx`, `cz`).
pub fn mesh_section(world: &dyn World, assets: &Assets, cx: i32, sy: i32, cz: i32) -> SectionMesh {
    let mut mesh = SectionMesh::default();
    let blocks = assets.blocks;
    let (ox, oy, oz) = (cx * 16, sy * 16, cz * 16);
    for y in 0..16 {
        for z in 0..16 {
            for x in 0..16 {
                let (ax, ay, az) = (ox + x, oy + y, oz + z);
                let state = world.state(ax, ay, az);
                if blocks.has_flag(state, flags::AIR) {
                    continue;
                }
                if let Some(sprites) = &assets.fluid_sprites {
                    fluid::mesh_fluid(
                        &mut mesh,
                        world,
                        assets,
                        sprites,
                        state,
                        [x, y, z],
                        [ax, ay, az],
                    );
                }
                if let Some(shape) = assets.block_entities.and_then(|t| t.shape(state.0)) {
                    let (sky, block) = world.light(ax, ay, az);
                    let corner = [x as f32, y as f32, z as f32];
                    for quad in &shape.quads {
                        let shade = entity_shade(quad.normal);
                        let [a, r, g, b] = quad.colour.to_be_bytes();
                        let lit = |c: u8| (f32::from(c) * shade).round() as u8;
                        mesh.entities.push(EntityQuad {
                            positions: quad
                                .positions
                                .map(|p| [p[0] + corner[0], p[1] + corner[1], p[2] + corner[2]]),
                            uvs: quad.uvs,
                            texture: quad.texture,
                            colour: [lit(r), lit(g), lit(b), a],
                            sky,
                            block,
                            cut: quad.cut,
                        });
                    }
                }
                let mut random = JavaRandom::new(position_seed(ax, ay, az));
                let picked = assets.states.models(state, &mut random);
                if picked.is_empty() {
                    continue;
                }
                let layer = blocks.layer(state);
                let is_leaves = blocks.is_leaves(blocks.block_of(state));
                let mut tints: [Option<[u8; 3]>; 4] = [None; 4];
                for model in picked {
                    let quads = &assets.models.models[model as usize].quads;
                    for (index, quad) in quads.iter().enumerate() {
                        let cull = quad.cull().map(face_of);
                        if let Some(face) = cull {
                            let (dx, dy, dz) = face.offset();
                            let neighbour = world.state(ax + dx, ay + dy, az + dz);
                            if hidden(blocks, state, neighbour, face) {
                                continue;
                            }
                        }
                        let facing = face_of(quad.facing());
                        let (dx, dy, dz) = facing.offset();
                        // Lit by the block in front, unless that is solid: then by this one.
                        let front = world.state(ax + dx, ay + dy, az + dz);
                        let at = if blocks.face_full(front, facing.opposite())
                            && blocks.has_flag(front, flags::OCCLUDES)
                        {
                            (ax, ay, az)
                        } else {
                            (ax + dx, ay + dy, az + dz)
                        };
                        let (sky, block) = world.light(at.0, at.1, at.2);
                        let mut rgb = [255.0f32; 3];
                        if quad.tint >= 0 {
                            let slot = quad.tint as usize & 3;
                            let tint = *tints[slot].get_or_insert_with(|| {
                                colour::tint(world, assets, state, quad.tint as u8, ax, ay, az)
                                    .unwrap_or([255; 3])
                            });
                            rgb = tint.map(f32::from);
                        }
                        if quad.shade() {
                            let shade = direction_shade(facing);
                            rgb = rgb.map(|c| c * shade);
                        }
                        let overlay = quads[..index]
                            .iter()
                            .any(|under| under.positions == quad.positions);
                        // An overlay is lifted off its base's plane along the face's normal.
                        let (nx, ny, nz) = facing.offset();
                        let lift = if overlay { assets.overlay_lift } else { 0.0 };
                        let origin = [
                            x as f32 + nx as f32 * lift,
                            y as f32 + ny as f32 * lift,
                            z as f32 + nz as f32 * lift,
                        ];
                        let positions = quad.positions.map(|p| {
                            [
                                origin[0] + f32::from(p[0]) / FIXED_ONE,
                                origin[1] + f32::from(p[1]) / FIXED_ONE,
                                origin[2] + f32::from(p[2]) / FIXED_ONE,
                            ]
                        });
                        let quad = Quad {
                            positions,
                            uvs: quad.uvs,
                            sprite: quad.sprite,
                            colour: rgb.map(|c| c.round().clamp(0.0, 255.0) as u8),
                            sky,
                            block: block.max(quad.light_emission()),
                            leaves: is_leaves,
                            overlay,
                        };
                        mesh.layer_mut(layer).push(quad);
                        if is_leaves && assets.leaf_depth > 0.0 && facing != Face::Down {
                            let (dx, dy, dz) = facing.offset();
                            let inward = [-dx, -dy, -dz].map(|d| d as f32 * assets.leaf_depth);
                            mesh.layer_mut(layer).push(Quad {
                                positions: quad
                                    .positions
                                    .map(|p| [0, 1, 2].map(|i| p[i] + inward[i])),
                                colour: quad.colour.map(|c| (f32::from(c) * 0.7) as u8),
                                ..quad
                            });
                        }
                    }
                }
            }
        }
    }
    mesh
}
