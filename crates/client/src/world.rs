//! The world mode (DESIGN.md §14 step 3): chunks of a world on the SD card read, lit and meshed,
//! and made into the batches the viewer draws. For now the whole thing is built at once on the
//! main thread, around one chunk; `sdmc:/3ds/lce-revival/saves/test/` holds the world (its `region/`
//! folder) and `view.txt`, "cx cz radius".

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::time::Instant;

use lcer_assets::modeldata::{ModelData, SpriteRef};
use lcer_assets::statemodels::StateModels;
use lcer_core::biome::{BiomeId, BiomeTable, decode_section, quart_index};
use lcer_core::block::{BlockTable, Layer, StateId};
use lcer_core::chunk::Chunk;
use lcer_core::light::Light;
use lcer_core::physics::Blocks;
use lcer_core::region::Region;
use lcer_mesh::{Assets as MeshAssets, ChunkWindow, Colormaps, FluidSprites, Quad, mesh_section};

use crate::data::{self, Atlas};
use crate::viewer::Vertex;

pub const WORLD: &str = "sdmc:/3ds/lce-revival/saves/test/";

/// What meshing reads, beside the models and the blocks atlas.
pub struct Assets {
    blocks: BlockTable,
    states: StateModels,
    biomes: BiomeTable,
    colormaps: Colormaps,
}

impl Assets {
    /// The block table, which the physics reads along with the chunks.
    pub fn table(&self) -> &BlockTable {
        &self.blocks
    }
}

/// The chunks of the built world, for the physics: a block is air where its chunk has no section
/// there, and nothing where the chunk isn't held.
pub struct ChunkBlocks {
    chunks: HashMap<(i32, i32), Chunk>,
    air: StateId,
    /// Each section's biomes, by four-block cell, decoded once (the camera's sky blends them).
    biomes: HashMap<(i32, i32, i8), [BiomeId; 64]>,
    /// What an unloaded place counts as, as the game's empty chunks do.
    plains: BiomeId,
    min_y: i32,
    height: i32,
}

impl ChunkBlocks {
    /// The biome of the four-block cell `(qx, qy, qz)` (block coordinates over four), the height
    /// held within the world's as the game's chunks do.
    pub fn biome_at_quart(&self, qx: i32, qy: i32, qz: i32) -> BiomeId {
        let low = self.min_y >> 2;
        let high = low + (self.height >> 2) - 1;
        let qy = qy.clamp(low, high);
        let (x, y, z) = (qx << 2, qy << 2, qz << 2);
        let Ok(section) = i8::try_from(y >> 4) else {
            return self.plains;
        };
        self.biomes
            .get(&(x >> 4, z >> 4, section))
            .map_or(self.plains, |grid| {
                grid[quart_index((x & 15) as usize, (y & 15) as usize, (z & 15) as usize)]
            })
    }
}

impl Blocks for ChunkBlocks {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<StateId> {
        let chunk = self.chunks.get(&(x >> 4, z >> 4))?;
        Some(
            chunk
                .block((x & 15) as usize, y, (z & 15) as usize)
                .unwrap_or(self.air),
        )
    }
}

impl Assets {
    pub fn biomes(&self) -> &BiomeTable {
        &self.biomes
    }
}

pub fn load_assets() -> Result<Assets, String> {
    let read = |name: &str| {
        let path = format!("{}{name}", data::root());
        fs::read(&path).map_err(|e| format!("{path}: {e}"))
    };
    Ok(Assets {
        blocks: BlockTable::from_bytes(&read("blocks.bin")?)
            .map_err(|e| format!("blocks.bin: {e}"))?,
        states: StateModels::from_bytes(&read("state_models.bin")?)
            .map_err(|e| format!("state_models.bin: {e}"))?,
        biomes: BiomeTable::from_bytes(&read("biomes.bin")?)
            .map_err(|e| format!("biomes.bin: {e}"))?,
        colormaps: Colormaps::from_bytes(&read("colormaps.bin")?)
            .map_err(|e| format!("colormaps.bin: {e}"))?,
    })
}

/// One draw: vertices on one atlas page, drawn a certain way.
pub struct Draw {
    pub kind: Kind,
    pub page: usize,
    pub vertices: Vec<Vertex>,
}

/// What one chunk section draws, and where it is (for skipping it when it's out of view).
pub struct SectionDraws {
    /// In blocks from the middle chunk's corner.
    pub centre: [f32; 3],
    pub draws: Vec<Draw>,
}

pub struct Built {
    pub sections: Vec<SectionDraws>,
    pub quads: usize,
    /// Where to start, in blocks from the middle chunk's corner.
    pub start: [f32; 3],
    pub summary: String,
    /// The blocks atlas sprites any drawn quad shows, by index, sorted: what is worth animating.
    pub sprites: Vec<usize>,
    /// The chunks as blocks, to walk on.
    pub blocks: ChunkBlocks,
    /// The world position of the middle chunk's corner, x and z: what the meshes are relative to.
    pub origin: [i32; 2],
    /// How many chunks out from the middle one are loaded.
    pub radius: i32,
}

/// How a batch is drawn: what happens to its texels' alpha.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Whole blocks: alpha doesn't matter.
    Opaque,
    /// A fringe on a block's face (the grass side's), drawn over the block after the whole blocks,
    /// cut at half alpha like a cutout.
    Overlay,
    /// Plants and the like: texels under half alpha dropped.
    Cutout,
    /// Leaves: one layer, its holes a dark veil at half opacity (see the client's texenv stages).
    Leaves,
    Translucent,
    /// Water: translucent, with its own opacity (the client's X changes it).
    Water,
}

pub fn build(
    models: &ModelData,
    assets: &Assets,
    atlas: &Atlas,
    budget: usize,
    progress: &mut dyn FnMut(&str),
) -> Result<Built, String> {
    let started = Instant::now();
    let view = fs::read_to_string(format!("{WORLD}view.txt"))
        .map_err(|e| format!("{WORLD}view.txt: {e} (write \"cx cz radius\")"))?;
    let numbers: Vec<i32> = view
        .split_whitespace()
        .map(|w| {
            w.parse()
                .map_err(|_| format!("view.txt: {w:?} isn't a number"))
        })
        .collect::<Result<_, _>>()?;
    let [cx, cz, radius] = numbers[..] else {
        return Err("view.txt: expected \"cx cz radius\"".into());
    };
    let radius = radius.clamp(0, 4);

    // The chunks to mesh, and a ring more for what lies beside them.
    progress("Reading chunks…");
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let mut regions: HashMap<(i32, i32), Option<Region<fs::File>>> = HashMap::new();
    for z in cz - radius - 1..=cz + radius + 1 {
        for x in cx - radius - 1..=cx + radius + 1 {
            let region = regions.entry((x >> 5, z >> 5)).or_insert_with(|| {
                let path = format!("{WORLD}region/r.{}.{}.mca", x >> 5, z >> 5);
                Region::open_existing(Path::new(&path)).ok().flatten()
            });
            let Some(region) = region else { continue };
            let Some(root) = region
                .read_nbt(x, z)
                .map_err(|e| format!("chunk {x},{z}: {e}"))?
            else {
                continue;
            };
            let chunk =
                Chunk::from_nbt(root, &assets.blocks).map_err(|e| format!("chunk {x},{z}: {e}"))?;
            chunks.insert((x, z), chunk);
        }
    }
    if !chunks.contains_key(&(cx, cz)) {
        return Err(format!("no chunk {cx},{cz} in {WORLD}region/"));
    }
    progress(&format!(
        "{} chunks read, {:.1} s",
        chunks.len(),
        started.elapsed().as_secs_f32()
    ));

    // The light only needs the layers there are blocks in, and a section of sky above.
    let (low, high) = chunks
        .values()
        .flat_map(|c| c.sections.iter().filter(|s| s.has_blocks))
        .fold((i32::MAX, i32::MIN), |(lo, hi), s| {
            (lo.min(i32::from(s.y)), hi.max(i32::from(s.y)))
        });
    let (min_y, height) = (low * 16, ((high - low + 2) * 16) as usize);
    let size = (2 * radius + 3) as usize;
    progress("Lighting…");
    let light = Light::compute(
        &assets.blocks,
        |x, z| chunks.get(&(x, z)),
        cx - radius - 1,
        cz - radius - 1,
        size,
        size,
        min_y,
        height,
    );
    progress(&format!("lit, {:.1} s", started.elapsed().as_secs_f32()));

    let window = ChunkWindow::new(&assets.blocks, &assets.biomes, &chunks, &light)
        .map_err(|e| format!("biomes: {e}"))?;
    let fluids = fluid_sprites(atlas);
    let mesh_assets = MeshAssets {
        blocks: &assets.blocks,
        models,
        states: &assets.states,
        biomes: &assets.biomes,
        colormaps: &assets.colormaps,
        blend_radius: 1,
        leaf_depth: 0.0,
        overlay_lift: 0.004,
        fluid_sprites: fluids,
    };
    let is_water = |sprite: SpriteRef| {
        fluids.is_some_and(|f| [f.water_still, f.water_flow, f.water_overlay].contains(&sprite))
    };

    let kind_of = |layer: Layer, leaves: bool, overlay: bool| match (layer, leaves) {
        (Layer::Translucent, _) => Kind::Translucent,
        (_, true) => Kind::Leaves,
        // An overlay is drawn after the whole blocks, so it lands over its base whatever the pages'
        // order.
        (Layer::Solid | Layer::Cutout, false) if overlay => Kind::Overlay,
        (Layer::Solid, false) => Kind::Opaque,
        (Layer::Cutout | Layer::Tripwire, false) => Kind::Cutout,
    };
    // One draw call takes at most this many vertices (the wrapper's range is a u16, and the first
    // radius-1 test lost whole trees from the tail of a bigger one). A multiple of 6.
    const PER_DRAW: usize = 30_000;
    let mut sections: Vec<SectionDraws> = Vec::new();
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let (mut quads, mut top) = (0usize, f32::MIN);
    for z in cz - radius..=cz + radius {
        for x in cx - radius..=cx + radius {
            let Some(chunk) = chunks.get(&(x, z)) else {
                continue;
            };
            for section in chunk.sections.iter().filter(|s| s.has_blocks) {
                let mesh = mesh_section(&window, &mesh_assets, x, i32::from(section.y), z);
                let origin = [
                    ((x - cx) * 16) as f32,
                    f32::from(section.y) * 16.0,
                    ((z - cz) * 16) as f32,
                ];
                let mut by_page: BTreeMap<(Kind, usize), Vec<Vertex>> = BTreeMap::new();
                for layer in [
                    Layer::Solid,
                    Layer::Cutout,
                    Layer::Tripwire,
                    Layer::Translucent,
                ] {
                    for quad in mesh.layer(layer) {
                        // Enclosed faces (no light at all) can't be seen lit; leave them out.
                        if quad.sky == 0 && quad.block == 0 {
                            continue;
                        }
                        let Some((page, bush, vertices)) = vertices(quad, origin, atlas) else {
                            continue;
                        };
                        top = top.max(quad.positions[0][1] + origin[1]);
                        if let SpriteRef::Blocks(i) = quad.sprite {
                            used.insert(usize::from(i));
                        }
                        let kind = if layer == Layer::Translucent && is_water(quad.sprite) {
                            Kind::Water
                        } else {
                            kind_of(layer, quad.leaves && !bush, quad.overlay)
                        };
                        by_page.entry((kind, page)).or_default().extend(vertices);
                        quads += 1;
                    }
                }
                let mut draws = Vec::new();
                for ((kind, page), vertices) in by_page {
                    for part in vertices.chunks(PER_DRAW) {
                        draws.push(Draw {
                            kind,
                            page,
                            vertices: part.to_vec(),
                        });
                    }
                }
                if !draws.is_empty() {
                    sections.push(SectionDraws {
                        centre: [origin[0] + 8.0, origin[1] + 8.0, origin[2] + 8.0],
                        draws,
                    });
                }
            }
        }
        progress(&format!(
            "meshed to z {z}, {:.1} s",
            started.elapsed().as_secs_f32()
        ));
    }
    // The GPU buffers come out of linear memory, which is small: stop here rather than run it out.
    let bytes = quads * 6 * std::mem::size_of::<Vertex>();
    if bytes > budget {
        return Err(format!(
            "{quads} quads is {:.0} MB of vertices, over the {:.0} MB of linear memory free: use a smaller radius in view.txt",
            bytes as f64 / 1e6,
            budget as f64 / 1e6
        ));
    }
    let draws: usize = sections.iter().map(|s| s.draws.len()).sum();
    Ok(Built {
        sections,
        quads,
        sprites: used.into_iter().collect(),
        radius,
        blocks: ChunkBlocks {
            biomes: chunk_biomes(&chunks, &assets.biomes)?,
            plains: assets
                .biomes
                .by_name("minecraft:plains")
                .unwrap_or(BiomeId(0)),
            // The Overworld's, until the world has dimensions to ask.
            min_y: -64,
            height: 384,
            chunks,
            air: assets
                .blocks
                .block_by_name("minecraft:air")
                .map(|b| assets.blocks.default_state(b))
                .ok_or("no air in the block table")?,
        },
        origin: [cx * 16, cz * 16],
        start: [8.0, top + 6.0, 8.0],
        summary: format!(
            "chunk {cx},{cz} radius {radius}: {quads} quads, {:.1} MB, {} draws, {:.1} s",
            (quads * 6 * std::mem::size_of::<Vertex>()) as f64 / 1e6,
            draws,
            started.elapsed().as_secs_f32()
        ),
    })
}

/// The blocks atlas's water and lava sprites, by name; none if it lacks one (fluids are left out).
fn fluid_sprites(atlas: &Atlas) -> Option<FluidSprites> {
    let find = |name: &str| {
        let id = format!("minecraft:block/{name}");
        let index = atlas.sprites.iter().position(|s| s.id == id)?;
        Some(SpriteRef::Blocks(u16::try_from(index).ok()?))
    };
    Some(FluidSprites {
        water_still: find("water_still")?,
        water_flow: find("water_flow")?,
        water_overlay: find("water_overlay")?,
        lava_still: find("lava_still")?,
        lava_flow: find("lava_flow")?,
    })
}

/// A quad's six vertices (two triangles) on its atlas page, the page, and whether its sprite is one
/// of a leaf model's bush pieces (`*_bush*`), which are drawn as plain cutouts, without the veil.
fn vertices(quad: &Quad, origin: [f32; 3], atlas: &Atlas) -> Option<(usize, bool, [Vertex; 6])> {
    let sprite = match quad.sprite {
        SpriteRef::Blocks(i) => i as usize,
        // The missing texture is the atlas's first sprite; items aren't in a block mesh.
        SpriteRef::Missing => 0,
        SpriteRef::Items(_) => return None,
    };
    let placement = atlas.sprites.get(sprite)?;
    let (page_w, page_h) = atlas.sizes[placement.page];
    let [x, y] = placement.frame_at(0);
    // The face's light goes to the shader as it is: it reads the light table (which the time of
    // day changes) for the colour.
    let [r, g, b] = quad.colour.map(|c| f32::from(c) / 255.0);
    let colour = [r, g, b, f32::from(quad.block) * 16.0 + f32::from(quad.sky)];
    let corner = |i: usize| {
        let p = quad.positions[i];
        let [u, v] = quad.uvs[i].map(|c| f32::from(c) / 4096.0);
        Vertex {
            position: [p[0] + origin[0], p[1] + origin[1], p[2] + origin[2]],
            uv: [
                (x as f32 + u * placement.width as f32) / page_w as f32,
                1.0 - (y as f32 + v * placement.height as f32) / page_h as f32,
            ],
            colour,
        }
    };
    let bush = placement.id.contains("_bush");
    Some((placement.page, bush, [0, 1, 2, 0, 2, 3].map(corner)))
}

/// Every section's biomes of `chunks`, decoded.
fn chunk_biomes(
    chunks: &HashMap<(i32, i32), Chunk>,
    table: &BiomeTable,
) -> Result<HashMap<(i32, i32, i8), [BiomeId; 64]>, String> {
    let mut grids = HashMap::new();
    for chunk in chunks.values() {
        for section in &chunk.sections {
            grids.insert(
                (chunk.x, chunk.z, section.y),
                decode_section(&section.rest, table).map_err(|e| format!("biomes: {e}"))?,
            );
        }
    }
    Ok(grids)
}
