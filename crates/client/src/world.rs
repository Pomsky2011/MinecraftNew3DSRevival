//! The world mode (DESIGN.md §14 step 3): chunks of a world on the SD card read, lit and meshed,
//! and made into the batches the viewer draws. For now the whole thing is built at once on the
//! main thread, around one chunk; `sdmc:/3ds/lce-revival/saves/test/` holds the world (its `region/`
//! folder) and `view.txt`, "cx cz radius".

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::time::Instant;

use citro3d::texture::Texture;
use lcer_assets::blockentity::{Cut, Table as BlockEntityTable, TextureRef};
use lcer_assets::modeldata::{ModelData, SpriteRef};
use lcer_assets::statemodels::StateModels;
use lcer_core::biome::{BiomeId, BiomeTable, decode_section, quart_index};
use lcer_core::block::{BlockTable, Layer, StateId};
use lcer_core::blocksound::BlockSounds;
use lcer_core::chunk::Chunk;
use lcer_core::light::Light;
use lcer_core::physics::Blocks;
use lcer_core::region::Region;
use lcer_core::shapes::ShapeTable;
use lcer_core::support::SupportTable;
use lcer_mesh::{
    Assets as MeshAssets, ChunkWindow, Colormaps, EntityQuad, FluidSprites, Quad, World,
    mesh_section,
};

use crate::data::{self, Atlas};
use crate::viewer::Vertex;

pub const WORLD: &str = "sdmc:/3ds/lce-revival/saves/test/";

/// What meshing reads, beside the models and the blocks atlas.
pub struct Assets {
    blocks: BlockTable,
    states: StateModels,
    biomes: BiomeTable,
    colormaps: Colormaps,
    shapes: ShapeTable,
    support: SupportTable,
    block_sounds: BlockSounds,
    /// Block entities baked at rest, if this build has them (`block_entities.bin`).
    block_entities: Option<BlockEntityTable>,
    pub entity_textures: EntityTextures,
}

/// Which texture a draw reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DrawTex {
    /// A page of the blocks atlas.
    Blocks(usize),
    /// A page of a block entity atlas (`EntityTextures::sheets`).
    Sheet(u8, usize),
    /// A texture of its own (`EntityTextures::own`).
    Own(u16),
    /// A page of the game's font (signs' text).
    Font(u16),
}

/// The textures block entities read, as the table lists them.
#[derive(Default)]
pub struct EntityTextures {
    /// Per sheet: its atlas, or none for the blocks atlas (which the world has already) or one
    /// that didn't load.
    pub sheets: Vec<Option<Atlas>>,
    /// Per texture: it, and how much of its padded GPU texture the image fills.
    pub own: Vec<Option<(Texture, [f32; 2])>>,
    /// The game's font and its pages (with their GPU sizes), for signs' text.
    pub font: Option<lcer_assets::font::Font>,
    pub font_pages: Vec<Option<(Texture, (u32, u32))>>,
}

impl EntityTextures {
    fn load(table: &BlockEntityTable) -> Self {
        let sizes = data::load_texture_index().unwrap_or_default();
        let font = fs::read(format!("{}font.bin", data::root()))
            .map_err(|e| e.to_string())
            .and_then(|b| lcer_assets::font::Font::from_bytes(&b).map_err(|e| e.to_string()));
        if let Err(e) = &font {
            println!("font.bin: {e}: signs' text isn't drawn");
        }
        Self {
            sheets: table
                .sheets
                .iter()
                .map(|name| {
                    (name != "blocks")
                        .then(|| data::load_atlas(name).map_err(|e| println!("{e}")).ok())
                        .flatten()
                })
                .collect(),
            own: table
                .textures
                .iter()
                .map(|id| {
                    let size = sizes.get(id)?;
                    let (namespace, path) = id.split_once(':')?;
                    let (texture, (w, h)) =
                        data::load_texture(&format!("{namespace}:textures/{path}.png"))
                            .map_err(|e| println!("{e}"))
                            .ok()?;
                    let fill = [size.width as f32 / w as f32, size.height as f32 / h as f32];
                    Some((texture, fill))
                })
                .collect(),
            font: font.as_ref().ok().cloned(),
            font_pages: font
                .as_ref()
                .map(|f| {
                    f.textures
                        .iter()
                        .map(|id| {
                            let (namespace, path) = id.split_once(':')?;
                            data::load_texture(&format!("{namespace}:textures/{path}.png")).ok()
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The texture a draw reads, the blocks atlas given for its own pages.
    pub fn get<'a>(&'a self, blocks: &'a Atlas, tex: DrawTex) -> Option<&'a Texture> {
        match tex {
            DrawTex::Blocks(page) => blocks.pages.get(page),
            DrawTex::Sheet(sheet, page) => self
                .sheets
                .get(usize::from(sheet))?
                .as_ref()?
                .pages
                .get(page),
            DrawTex::Own(i) => self.own.get(usize::from(i))?.as_ref().map(|(t, _)| t),
            DrawTex::Font(i) => self
                .font_pages
                .get(usize::from(i))?
                .as_ref()
                .map(|(t, _)| t),
        }
    }
}

impl Assets {
    /// Block entities baked at rest, if this build has them.
    pub fn block_entities(&self) -> Option<&BlockEntityTable> {
        self.block_entities.as_ref()
    }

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
    /// Sets a block, returning what was there; none if its chunk isn't loaded or it is out of the
    /// world's height. A section this makes new takes the biomes of the nearest one of its chunk,
    /// as the game's chunks give them above and below what they hold.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, state: StateId) -> Option<StateId> {
        if !(self.min_y..self.min_y + self.height).contains(&y) {
            return None;
        }
        let chunk = self.chunks.get_mut(&(x >> 4, z >> 4))?;
        let section = i8::try_from(y >> 4).ok()?;
        let had = chunk.sections.iter().any(|s| s.y == section);
        let old = chunk.block((x & 15) as usize, y, (z & 15) as usize);
        chunk.set_block((x & 15) as usize, y, (z & 15) as usize, state, self.air)?;
        if !had {
            let near = chunk
                .sections
                .iter()
                .filter(|s| s.y != section)
                .min_by_key(|s| (i32::from(s.y) - i32::from(section)).abs())
                .map(|s| s.y);
            if let Some(grid) = near.and_then(|n| self.biomes.get(&(x >> 4, z >> 4, n)).copied()) {
                self.biomes.insert((x >> 4, z >> 4, section), grid);
            }
        }
        Some(old.unwrap_or(self.air))
    }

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

impl ChunkBlocks {
    /// The sign at a block, as its block entity holds it.
    pub fn sign(&self, x: i32, y: i32, z: i32) -> Option<lcer_core::sign::Sign> {
        let chunk = self.chunks.get(&(x >> 4, z >> 4))?;
        lcer_core::sign::block_entities(&chunk.rest)
            .find(|(at, _)| *at == (x, y, z))
            .and_then(|(_, nbt)| lcer_core::sign::Sign::from_nbt(nbt))
    }

    /// Writes a sign's text into its block entity (made if it has none).
    pub fn write_sign(
        &mut self,
        (x, y, z): (i32, i32, i32),
        sign: &lcer_core::sign::Sign,
        hanging: bool,
    ) {
        let Some(chunk) = self.chunks.get_mut(&(x >> 4, z >> 4)) else {
            return;
        };
        let id = if hanging {
            "minecraft:hanging_sign"
        } else {
            "minecraft:sign"
        };
        sign.write(lcer_core::sign::block_entity_mut(
            &mut chunk.rest,
            (x, y, z),
            id,
        ));
    }

    /// Takes a block's block entity away (the block there became another).
    pub fn remove_block_entity(&mut self, (x, y, z): (i32, i32, i32)) {
        if let Some(chunk) = self.chunks.get_mut(&(x >> 4, z >> 4)) {
            lcer_core::sign::remove_block_entity(&mut chunk.rest, (x, y, z));
        }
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

    pub fn shapes(&self) -> &ShapeTable {
        &self.shapes
    }

    pub fn colormaps(&self) -> &Colormaps {
        &self.colormaps
    }

    pub fn states(&self) -> &StateModels {
        &self.states
    }

    pub fn support(&self) -> &SupportTable {
        &self.support
    }

    pub fn block_sounds(&self) -> &BlockSounds {
        &self.block_sounds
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
        shapes: ShapeTable::from_bytes(&read("shapes.bin")?)
            .map_err(|e| format!("shapes.bin: {e}"))?,
        support: SupportTable::from_bytes(&read("support.bin")?)
            .map_err(|e| format!("support.bin: {e}"))?,
        block_sounds: BlockSounds::from_bytes(&read("blocksounds.bin")?)
            .map_err(|e| format!("blocksounds.bin: {e}"))?,
        entity_textures: EntityTextures::default(),
        block_entities: None,
    }
    .with_block_entities(read("block_entities.bin").ok()))
}

impl Assets {
    /// Block entities from `block_entities.bin`, if the build wrote one (it needs a mod new
    /// enough to record them); without it they are left out.
    fn with_block_entities(mut self, bytes: Option<Vec<u8>>) -> Self {
        match bytes.map(|b| BlockEntityTable::from_bytes(&b)) {
            Some(Ok(table)) => {
                self.entity_textures = EntityTextures::load(&table);
                self.block_entities = Some(table);
            }
            Some(Err(e)) => println!("block_entities.bin: {e}"),
            None => println!("No block_entities.bin: block entities aren't drawn"),
        }
        self
    }
}

/// One draw: vertices on one atlas page, drawn a certain way.
pub struct Draw {
    pub kind: Kind,
    pub tex: DrawTex,
    pub vertices: Vec<Vertex>,
}

/// What one chunk section draws, and where it is (for skipping it when it's out of view).
pub struct SectionDraws {
    /// Which section: its chunk's x and z and its height in sections.
    pub key: (i32, i32, i8),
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
    /// What changing a block needs to relight and mesh again.
    pub edit: Edit,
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
    let mesh_assets = mesh_assets(models, assets, atlas);

    let mut sections: Vec<SectionDraws> = Vec::new();
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let (mut quads, mut top) = (0usize, f32::MIN);
    for z in cz - radius..=cz + radius {
        for x in cx - radius..=cx + radius {
            let Some(chunk) = chunks.get(&(x, z)) else {
                continue;
            };
            for section in chunk.sections.iter().filter(|s| s.has_blocks) {
                let out = section_draws(
                    &window,
                    &mesh_assets,
                    atlas,
                    &assets.entity_textures,
                    (cx, cz),
                    (x, section.y, z),
                );
                quads += out.quads;
                top = top.max(out.top);
                used.extend(out.used);
                if let Some(draws) = out.draws {
                    sections.push(draws);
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
        edit: Edit {
            light,
            centre: (cx, cz),
            radius,
        },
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

/// A block entity quad's six vertices on its texture, and the texture.
fn entity_vertices(
    quad: &EntityQuad,
    origin: [f32; 3],
    blocks: &Atlas,
    entities: &EntityTextures,
) -> Option<(DrawTex, [Vertex; 6])> {
    // Where (0, 0) to (1, 1) of the sprite or texture lands on its page, top left first.
    let (tex, [u0, v0, du, dv]) = match quad.texture {
        TextureRef::Sprite { sheet, sprite } => {
            let atlas = match entities.sheets.get(usize::from(sheet))? {
                Some(atlas) => atlas,
                None => blocks,
            };
            let placement = atlas.sprites.get(usize::from(sprite))?;
            let (page_w, page_h) = atlas.sizes[placement.page];
            let [x, y] = placement.frame_at(0);
            let tex = if std::ptr::eq(atlas, blocks) {
                DrawTex::Blocks(placement.page)
            } else {
                DrawTex::Sheet(sheet, placement.page)
            };
            (
                tex,
                [
                    x as f32 / page_w as f32,
                    y as f32 / page_h as f32,
                    placement.width as f32 / page_w as f32,
                    placement.height as f32 / page_h as f32,
                ],
            )
        }
        TextureRef::Own(i) => {
            let (_, [fill_u, fill_v]) = entities.own.get(usize::from(i))?.as_ref()?;
            (DrawTex::Own(i), [0.0, 0.0, *fill_u, *fill_v])
        }
    };
    let [r, g, b, a] = quad.colour.map(|c| f32::from(c) / 255.0);
    // The shader takes the fourth component for the light; the tint's alpha (banner layers are
    // opaque white) isn't carried.
    let _ = a;
    let colour = [r, g, b, f32::from(quad.block) * 16.0 + f32::from(quad.sky)];
    let corner = |i: usize| {
        let p = quad.positions[i];
        let [u, v] = quad.uvs[i];
        Vertex {
            position: [p[0] + origin[0], p[1] + origin[1], p[2] + origin[2]],
            uv: [u0 + u * du, 1.0 - (v0 + v * dv)],
            colour,
        }
    };
    Some((tex, [0, 1, 2, 0, 2, 3].map(corner)))
}

/// Every section's biomes of `chunks`, decoded.
fn chunk_biomes(
    chunks: &HashMap<(i32, i32), Chunk>,
    table: &BiomeTable,
) -> Result<HashMap<(i32, i32, i8), [BiomeId; 64]>, String> {
    let mut grids = HashMap::new();
    for chunk in chunks.values() {
        // Sections outside the world's height (the light-only one under the bottom) have no biomes.
        for section in chunk.sections.iter().filter(|s| s.has_blocks) {
            grids.insert(
                (chunk.x, chunk.z, section.y),
                decode_section(&section.rest, table).map_err(|e| format!("biomes: {e}"))?,
            );
        }
    }
    Ok(grids)
}

/// One draw call takes at most this many vertices (the wrapper's range is a u16, and the first
/// radius-1 test lost whole trees from the tail of a bigger one). A multiple of 6.
const PER_DRAW: usize = 30_000;

fn mesh_assets<'a>(models: &'a ModelData, assets: &'a Assets, atlas: &Atlas) -> MeshAssets<'a> {
    MeshAssets {
        blocks: &assets.blocks,
        models,
        states: &assets.states,
        biomes: &assets.biomes,
        colormaps: &assets.colormaps,
        blend_radius: 1,
        leaf_depth: 0.0,
        overlay_lift: 0.004,
        fluid_sprites: fluid_sprites(atlas),
        block_entities: assets.block_entities.as_ref(),
    }
}

fn is_water(fluids: Option<FluidSprites>, sprite: SpriteRef) -> bool {
    fluids.is_some_and(|f| [f.water_still, f.water_flow, f.water_overlay].contains(&sprite))
}

fn kind_of(layer: Layer, leaves: bool, overlay: bool) -> Kind {
    match (layer, leaves) {
        (Layer::Translucent, _) => Kind::Translucent,
        (_, true) => Kind::Leaves,
        // An overlay is drawn after the whole blocks, so it lands over its base whatever the pages'
        // order.
        (Layer::Solid | Layer::Cutout, false) if overlay => Kind::Overlay,
        (Layer::Solid, false) => Kind::Opaque,
        (Layer::Cutout | Layer::Tripwire, false) => Kind::Cutout,
    }
}

/// What meshing a section gave.
struct SectionOut {
    /// None if it draws nothing.
    draws: Option<SectionDraws>,
    quads: usize,
    /// The highest quad's height.
    top: f32,
    /// The blocks atlas sprites its quads show.
    used: Vec<usize>,
}

/// Meshes one section of chunk `(x, z)` into draws, positioned from `centre`'s chunk corner.
fn section_draws(
    window: &ChunkWindow,
    mesh_assets: &MeshAssets,
    atlas: &Atlas,
    entities: &EntityTextures,
    centre: (i32, i32),
    (x, sy, z): (i32, i8, i32),
) -> SectionOut {
    let mesh = mesh_section(window, mesh_assets, x, i32::from(sy), z);
    let origin = [
        ((x - centre.0) * 16) as f32,
        f32::from(sy) * 16.0,
        ((z - centre.1) * 16) as f32,
    ];
    let mut by_page: BTreeMap<(Kind, DrawTex), Vec<Vertex>> = BTreeMap::new();
    let (mut quads, mut top) = (0usize, f32::MIN);
    let mut used = Vec::new();
    for layer in [
        Layer::Solid,
        Layer::Cutout,
        Layer::Tripwire,
        Layer::Translucent,
    ] {
        for quad in mesh.layer(layer) {
            let Some((page, bush, vertices)) = vertices(quad, origin, atlas) else {
                continue;
            };
            top = top.max(quad.positions[0][1] + origin[1]);
            if let SpriteRef::Blocks(i) = quad.sprite {
                used.push(usize::from(i));
            }
            let kind = if layer == Layer::Translucent
                && is_water(mesh_assets.fluid_sprites, quad.sprite)
            {
                Kind::Water
            } else {
                kind_of(layer, quad.leaves && !bush, quad.overlay)
            };
            by_page
                .entry((kind, DrawTex::Blocks(page)))
                .or_default()
                .extend(vertices);
            quads += 1;
        }
    }
    for quad in &mesh.entities {
        let Some((tex, vertices)) = entity_vertices(quad, origin, atlas, entities) else {
            continue;
        };
        let kind = match quad.cut {
            Cut::Solid => Kind::Opaque,
            Cut::Cutout => Kind::Cutout,
            Cut::Translucent => Kind::Translucent,
        };
        top = top.max(quad.positions[0][1] + origin[1]);
        by_page.entry((kind, tex)).or_default().extend(vertices);
        quads += 1;
    }
    // Signs' text.
    if let (Some(table), Some(font), Some(chunk)) = (
        mesh_assets.block_entities,
        entities.font.as_ref(),
        window.chunk(x, z),
    ) {
        let pages: Vec<Option<(u32, u32)>> = entities
            .font_pages
            .iter()
            .map(|p| p.as_ref().map(|(_, size)| *size))
            .collect();
        let mut text = Vec::new();
        for ((bx, by, bz), nbt) in lcer_core::sign::block_entities(&chunk.rest) {
            if by >> 4 != i32::from(sy) {
                continue;
            }
            let (Some(sign), Some(shape)) = (
                lcer_core::sign::Sign::from_nbt(nbt),
                table.shape(window.state(bx, by, bz).0),
            ) else {
                continue;
            };
            let corner = [
                (bx - centre.0 * 16) as f32,
                by as f32,
                (bz - centre.1 * 16) as f32,
            ];
            let light = window.light(bx, by, bz);
            crate::signdraw::sign_vertices(
                font,
                &pages,
                table,
                shape,
                &sign,
                corner,
                (light.1, light.0),
                &mut text,
            );
        }
        for (page, vertex) in text {
            by_page
                .entry((Kind::Cutout, DrawTex::Font(page)))
                .or_default()
                .push(vertex);
        }
    }
    let mut draws = Vec::new();
    for ((kind, tex), vertices) in by_page {
        for part in vertices.chunks(PER_DRAW) {
            draws.push(Draw {
                kind,
                tex,
                vertices: part.to_vec(),
            });
        }
    }
    SectionOut {
        draws: (!draws.is_empty()).then(|| SectionDraws {
            key: (x, z, sy),
            centre: [origin[0] + 8.0, origin[1] + 8.0, origin[2] + 8.0],
            draws,
        }),
        quads,
        top,
        used,
    }
}

/// What changing blocks needs: the world's light to keep up to date, and where the meshes are
/// built round.
pub struct Edit {
    light: Light,
    /// The middle chunk, and how far out the meshed chunks go.
    centre: (i32, i32),
    radius: i32,
}

/// A section meshed again after an edit: which, and what it draws now (none: nothing).
pub struct Remeshed {
    pub key: (i32, i32, i8),
    pub draws: Option<SectionDraws>,
}

impl Edit {
    /// The world's light, as kept up to date.
    pub fn light(&self) -> &Light {
        &self.light
    }

    /// The colour the bits of `state` broken at `at` are tinted (`BlockColors.getColor`, tint 0, as
    /// the game's terrain particles take it; none for grass blocks, whose tint is only their top's).
    pub fn particle_tint(
        &self,
        blocks: &ChunkBlocks,
        models: &ModelData,
        assets: &Assets,
        atlas: &Atlas,
        state: StateId,
        (x, y, z): (i32, i32, i32),
    ) -> Option<[f32; 3]> {
        if assets.blocks.name(assets.blocks.block_of(state)) == "minecraft:grass_block" {
            return None;
        }
        let window =
            ChunkWindow::with_biomes(&assets.blocks, &blocks.chunks, &self.light, &blocks.biomes)
                .ok()?;
        let mesh = mesh_assets(models, assets, atlas);
        lcer_mesh::tint(&window, &mesh, state, 0, x, y, z).map(|c| c.map(|v| f32::from(v) / 255.0))
    }

    /// Sets the block at (`x`, `y`, `z`) to `state` and brings the light up to date. Returns the
    /// sections whose meshes are now out of date (the one the block is in first), for the caller to
    /// mesh again when it has time: none if the place isn't in the loaded world.
    pub fn set_block(
        &mut self,
        blocks: &mut ChunkBlocks,
        assets: &Assets,
        (x, y, z): (i32, i32, i32),
        state: StateId,
    ) -> Option<Vec<(i32, i32, i8)>> {
        let old = blocks.set_block(x, y, z, state)?;
        // Another block takes the old one's block entity with it (a sign's text); the same block
        // in another state (waterlogged) keeps it.
        if assets.blocks.block_of(old) != assets.blocks.block_of(state) {
            blocks.remove_block_entity((x, y, z));
        }
        let changed = self.light.update(
            &assets.blocks,
            |cx, cz| blocks.chunks.get(&(cx, cz)),
            x,
            y,
            z,
        );
        // The cells whose faces may look different: the block itself and what its light changed,
        // and a cell round either (a face takes the light of the cell it faces).
        let (mut lo, mut hi) = ([x, y, z], [x, y, z]);
        if let Some((a, b)) = changed {
            for i in 0..3 {
                lo[i] = lo[i].min(a[i]);
                hi[i] = hi[i].max(b[i]);
            }
        }
        let mut sections = Vec::new();
        for cz in (lo[2] - 1) >> 4..=(hi[2] + 1) >> 4 {
            for cx in (lo[0] - 1) >> 4..=(hi[0] + 1) >> 4 {
                if (cx - self.centre.0).abs() > self.radius
                    || (cz - self.centre.1).abs() > self.radius
                {
                    continue;
                }
                for sy in (lo[1] - 1) >> 4..=(hi[1] + 1) >> 4 {
                    if let Ok(sy) = i8::try_from(sy) {
                        if blocks
                            .chunks
                            .get(&(cx, cz))
                            .is_some_and(|c| c.sections.iter().any(|s| s.y == sy && s.has_blocks))
                        {
                            sections.push((cx, cz, sy));
                        }
                    }
                }
            }
        }
        // The block's own section first: it is what the player is looking at.
        let own = (x >> 4, z >> 4, (y >> 4) as i8);
        sections.sort_by_key(|k| *k != own);
        Some(sections)
    }

    /// Meshes a section again from the world as it is now.
    pub fn remesh(
        &self,
        blocks: &ChunkBlocks,
        models: &ModelData,
        assets: &Assets,
        atlas: &Atlas,
        (cx, cz, sy): (i32, i32, i8),
    ) -> Option<Remeshed> {
        let window =
            ChunkWindow::with_biomes(&assets.blocks, &blocks.chunks, &self.light, &blocks.biomes)
                .ok()?;
        let mesh = mesh_assets(models, assets, atlas);
        Some(Remeshed {
            key: (cx, cz, sy),
            draws: section_draws(
                &window,
                &mesh,
                atlas,
                &assets.entity_textures,
                self.centre,
                (cx, sy, cz),
            )
            .draws,
        })
    }
}
