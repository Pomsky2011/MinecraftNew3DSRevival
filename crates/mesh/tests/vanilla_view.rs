//! A real world through the whole pipeline (DESIGN.md §14 step 3, on the PC): chunks of
//! `$LCER_TEST_WORLD` read, lit, meshed and drawn by a small software rasteriser into a PNG under
//! the gitignored `assets/1.21.11/preview/world/`, using the real atlas pages. Needs the world and
//! `lcer-build`'s output; without them it says so. `$LCER_VIEW=cx,cz` picks the middle chunk
//! (default: the most varied of a sample).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use lcer_assets::image::Image;
use lcer_assets::modeldata::{ModelData, SpriteRef};
use lcer_assets::statemodels::StateModels;
use lcer_core::biome::BiomeTable;
use lcer_core::block::BlockTable;
use lcer_core::chunk::Chunk;
use lcer_core::light::Light;
use lcer_core::region::Region;
use lcer_mesh::{Assets, ChunkWindow, Colormaps, FluidSprites, Quad, SectionMesh, mesh_section};

/// How far inside the block the leaf trick puts its second layer.
const LEAF_DEPTH: f32 = 0.35;
const OVERLAY_LIFT: f32 = 0.004;

const ROMFS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");
const PREVIEW: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/preview");

struct Sprite {
    page: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

fn load_atlas(name: &str) -> (Vec<Sprite>, Vec<Image>) {
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(format!("{ROMFS}/atlases/{name}.json")).unwrap()).unwrap();
    let sprites = index["sprites"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let at = &s["frames"][0][1];
            Sprite {
                page: s["page"].as_u64().unwrap() as usize,
                x: at[0].as_u64().unwrap() as u32,
                y: at[1].as_u64().unwrap() as u32,
                w: s["width"].as_u64().unwrap() as u32,
                h: s["height"].as_u64().unwrap() as u32,
            }
        })
        .collect();
    let pages = (0..index["pages"].as_array().unwrap().len())
        .map(|i| {
            Image::decode_png(fs::File::open(format!("{PREVIEW}/{name}-{i}.png")).unwrap()).unwrap()
        })
        .collect();
    (sprites, pages)
}

/// The world's chunks around (`cx`, `cz`), `radius` chunks each way.
fn load_chunks(
    world: &Path,
    table: &BlockTable,
    around: (i32, i32),
    radius: i32,
) -> HashMap<(i32, i32), Chunk> {
    let mut chunks = HashMap::new();
    for cz in around.1 - radius..=around.1 + radius {
        for cx in around.0 - radius..=around.0 + radius {
            let path = world.join(format!("region/r.{}.{}.mca", cx >> 5, cz >> 5));
            let Ok(mut region) = Region::open_path(&path) else {
                continue;
            };
            if let Some(root) = region.read_nbt(cx, cz).unwrap() {
                chunks.insert((cx, cz), Chunk::from_nbt(root, table).unwrap());
            }
        }
    }
    chunks
}

/// The most varied chunk (by distinct blocks) among a sample of those with all eight neighbours.
fn pick_chunk(world: &Path, table: &BlockTable) -> (i32, i32) {
    let mut regions: Vec<_> = fs::read_dir(world.join("region"))
        .unwrap()
        .flatten()
        .collect();
    regions.sort_by_key(|e| e.file_name());
    let mut best = (0usize, (0, 0));
    for entry in regions.iter().step_by((regions.len() / 6).max(1)).take(6) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut parts = name.trim_end_matches(".mca").split('.').skip(1);
        let (rx, rz): (i32, i32) = (
            parts.next().unwrap().parse().unwrap(),
            parts.next().unwrap().parse().unwrap(),
        );
        let mut region = Region::open_path(&entry.path()).unwrap();
        for (lx, lz) in region
            .chunks()
            .filter(|&(x, z)| (2..30).contains(&x) && (2..30).contains(&z))
            .step_by(11)
            .take(40)
            .collect::<Vec<_>>()
        {
            let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
            let Ok(Some(root)) = region.read_nbt(cx, cz) else {
                continue;
            };
            let Ok(chunk) = Chunk::from_nbt(root, table) else {
                continue;
            };
            let kinds: HashSet<_> = chunk
                .sections
                .iter()
                .flat_map(|s| s.blocks.used())
                .collect();
            if kinds.len() > best.0 {
                best = (kinds.len(), (cx, cz));
            }
        }
    }
    best.1
}

struct Canvas {
    width: usize,
    height: usize,
    colour: Vec<[u8; 3]>,
    depth: Vec<f32>,
}

/// Looking from +x, +y, +z toward the origin: the isometric view. Returns screen x, y and depth
/// (bigger is nearer).
fn project(p: [f32; 3], scale: f32, origin: (f32, f32)) -> (f32, f32, f32) {
    let sx = (p[0] - p[2]) * std::f32::consts::FRAC_1_SQRT_2;
    let sy = (p[0] + p[2]) / 6f32.sqrt() - p[1] * (2.0f32 / 3.0).sqrt();
    (
        origin.0 + sx * scale,
        origin.1 + sy * scale,
        p[0] + p[1] + p[2],
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_quad(
    canvas: &mut Canvas,
    quad: &Quad,
    offset: [f32; 3],
    scale: f32,
    origin: (f32, f32),
    sprites: &[Sprite],
    pages: &[Image],
    blend: bool,
) {
    let v: Vec<_> = quad
        .positions
        .iter()
        .map(|p| {
            project(
                [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]],
                scale,
                origin,
            )
        })
        .collect();
    let sprite = match quad.sprite {
        SpriteRef::Blocks(i) => sprites.get(i as usize),
        _ => None,
    };
    // Brightness from the stronger of the two lights, as a gentle curve.
    let level = f32::from(quad.sky.max(quad.block)) / 15.0;
    let light = 0.04 + 0.96 * level * level.sqrt();
    for tri in [[0, 1, 2], [0, 2, 3]] {
        let (a, b, c) = (v[tri[0]], v[tri[1]], v[tri[2]]);
        let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
        if area.abs() < 1e-6 {
            continue;
        }
        let (x0, x1) = (
            a.0.min(b.0).min(c.0).floor().max(0.0) as usize,
            (a.0.max(b.0).max(c.0).ceil() as usize).min(canvas.width - 1),
        );
        let (y0, y1) = (
            a.1.min(b.1).min(c.1).floor().max(0.0) as usize,
            (a.1.max(b.1).max(c.1).ceil() as usize).min(canvas.height - 1),
        );
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                let w0 = ((b.0 - fx) * (c.1 - fy) - (c.0 - fx) * (b.1 - fy)) / area;
                let w1 = ((c.0 - fx) * (a.1 - fy) - (a.0 - fx) * (c.1 - fy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let depth = w0 * a.2 + w1 * b.2 + w2 * c.2;
                let at = py * canvas.width + px;
                // Equal depth passes, as the game's depth test does (a grass side's fringe lies on its dirt).
                if depth < canvas.depth[at] {
                    continue;
                }
                let corner = |i: usize, w: f32, axis: usize| f32::from(quad.uvs[i][axis]) * w;
                let (u, vv) = [(tri[0], w0), (tri[1], w1), (tri[2], w2)]
                    .iter()
                    .fold((0.0, 0.0), |(u, v), &(i, w)| {
                        (u + corner(i, w, 0), v + corner(i, w, 1))
                    });
                let texel = match sprite {
                    Some(s) => {
                        let tx = ((u / 4096.0 * s.w as f32) as i64).clamp(0, s.w as i64 - 1) as u32;
                        let ty =
                            ((vv / 4096.0 * s.h as f32) as i64).clamp(0, s.h as i64 - 1) as u32;
                        pages[s.page].texel(s.x + tx, s.y + ty)
                    }
                    None => [255, 0, 255, 255],
                };
                if texel[3] < 8 || (!blend && texel[3] < 128) {
                    continue;
                }
                let shaded = [0, 1, 2].map(|i| {
                    (f32::from(texel[i]) * f32::from(quad.colour[i]) / 255.0 * light).min(255.0)
                });
                let colour = if blend {
                    let a = f32::from(texel[3]) / 255.0;
                    let under = canvas.colour[at];
                    [0, 1, 2].map(|i| (shaded[i] * a + f32::from(under[i]) * (1.0 - a)) as u8)
                } else {
                    shaded.map(|c| c as u8)
                };
                canvas.colour[at] = colour;
                if !blend {
                    canvas.depth[at] = depth;
                }
            }
        }
    }
}

/// The blocks atlas's water and lava sprites, by id.
fn fluid_sprites() -> Option<FluidSprites> {
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(format!("{ROMFS}/atlases/blocks.json")).unwrap()).unwrap();
    let sprites = index["sprites"].as_array().unwrap();
    let find = |name: &str| {
        let id = format!("minecraft:block/{name}");
        let at = sprites.iter().position(|s| s["id"] == id.as_str())?;
        Some(SpriteRef::Blocks(at as u16))
    };
    Some(FluidSprites {
        water_still: find("water_still")?,
        water_flow: find("water_flow")?,
        water_overlay: find("water_overlay")?,
        lava_still: find("lava_still")?,
        lava_flow: find("lava_flow")?,
    })
}

#[test]
fn a_real_world_is_meshed_and_drawn() {
    let read = |name: &str| fs::read(format!("{ROMFS}/{name}"));
    let (Some(world), Ok(blocks), Ok(models), Ok(states), Ok(biomes), Ok(maps)) = (
        std::env::var_os("LCER_TEST_WORLD"),
        read("blocks.bin"),
        read("models.bin"),
        read("state_models.bin"),
        read("biomes.bin"),
        read("colormaps.bin"),
    ) else {
        eprintln!(
            "note: set LCER_TEST_WORLD and run lcer-build (blocks, models, state_models, biomes, colormaps) to run this"
        );
        return;
    };
    let world = Path::new(&world);
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let models = ModelData::from_bytes(&models).unwrap();
    let states = StateModels::from_bytes(&states).unwrap();
    let biomes = BiomeTable::from_bytes(&biomes).unwrap();
    let colormaps = Colormaps::from_bytes(&maps).unwrap();
    let (sprites, pages) = load_atlas("blocks");

    let middle = match std::env::var("LCER_VIEW") {
        Ok(v) => {
            let (a, b) = v.split_once(',').unwrap();
            (a.trim().parse().unwrap(), b.trim().parse().unwrap())
        }
        Err(_) => pick_chunk(world, &table),
    };
    // Mesh the middle 3 x 3; light and biomes need a ring more.
    let chunks = load_chunks(world, &table, middle, 2);
    let light = Light::compute(
        &table,
        |x, z| chunks.get(&(x, z)),
        middle.0 - 2,
        middle.1 - 2,
        5,
        5,
        -64,
        384,
    );
    let window = ChunkWindow::new(&table, &biomes, &chunks, &light).unwrap();
    let assets = Assets {
        blocks: &table,
        models: &models,
        states: &states,
        biomes: &biomes,
        colormaps: &colormaps,
        blend_radius: 2,
        leaf_depth: LEAF_DEPTH,
        overlay_lift: OVERLAY_LIFT,
        block_entities: None,
        fluid_sprites: fluid_sprites(),
    };

    let mut meshes: Vec<([f32; 3], SectionMesh)> = Vec::new();
    for cz in middle.1 - 1..=middle.1 + 1 {
        for cx in middle.0 - 1..=middle.0 + 1 {
            let Some(chunk) = chunks.get(&(cx, cz)) else {
                continue;
            };
            for section in chunk
                .sections
                .iter()
                .filter(|s| s.has_blocks && (-4..20).contains(&s.y))
            {
                let mesh = mesh_section(&window, &assets, cx, i32::from(section.y), cz);
                if !mesh.is_empty() {
                    meshes.push((
                        [
                            cx as f32 * 16.0,
                            f32::from(section.y) * 16.0,
                            cz as f32 * 16.0,
                        ],
                        mesh,
                    ));
                }
            }
        }
    }
    let total: usize = meshes.iter().map(|(_, m)| m.len()).sum();
    let visible: usize = meshes
        .iter()
        .map(|(_, m)| {
            m.solid
                .iter()
                .chain(&m.cutout)
                .chain(&m.translucent)
                .chain(&m.tripwire)
                .filter(|q| q.sky > 0 || q.block > 0)
                .count()
        })
        .sum();
    eprintln!(
        "chunk {middle:?}: {} sections, {total} quads, {visible} with light ({:.1} MB as 6 x 32-byte vertices)",
        meshes.len(),
        (visible * 6 * 32) as f64 / 1e6
    );
    assert!(total > 0);

    if std::env::var_os("LCER_VIEW_DEBUG").is_some() {
        let index: serde_json::Value =
            serde_json::from_slice(&fs::read(format!("{ROMFS}/atlases/blocks.json")).unwrap())
                .unwrap();
        let mut by_sprite: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
        for (_, m) in &meshes {
            for q in m
                .solid
                .iter()
                .chain(&m.cutout)
                .chain(&m.translucent)
                .chain(&m.tripwire)
            {
                if let SpriteRef::Blocks(i) = q.sprite {
                    let id = index["sprites"][i as usize]["id"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    if id.contains("grass_block") {
                        let e = by_sprite.entry(id).or_default();
                        e.0 += 1;
                        e.1 += usize::from(q.overlay);
                    }
                }
            }
        }
        for (id, (n, overlay)) in &by_sprite {
            eprintln!("grass: {id}: {n} quads, {overlay} flagged overlay");
        }
    }
    if std::env::var_os("LCER_VIEW_DEBUG").is_some() {
        let ids: serde_json::Value =
            serde_json::from_slice(&fs::read(format!("{ROMFS}/atlases/blocks.json")).unwrap())
                .unwrap();
        let mut shown = 0;
        for (offset, m) in &meshes {
            for q in m.cutout.iter().chain(&m.solid).filter(|q| q.sky > 3) {
                if let SpriteRef::Blocks(i) = q.sprite {
                    let id = ids["sprites"][i as usize]["id"].as_str().unwrap_or("?");
                    if id.contains("leaves") && shown < 8 {
                        shown += 1;
                        eprintln!(
                            "{id}: colour {:?} sky {} block {}",
                            q.colour, q.sky, q.block
                        );
                        let (ax, ay, az) = (
                            (offset[0] + q.positions[0][0]) as i32,
                            (offset[1] + q.positions[0][1]) as i32,
                            (offset[2] + q.positions[0][2]) as i32,
                        );
                        let st = lcer_mesh::World::state(&window, ax, ay, az);
                        let b = lcer_mesh::World::biome(&window, ax, ay, az);
                        eprintln!(
                            "   at {ax},{ay},{az}: {} tint {:?}, biome {:?} {:?}",
                            table.name(table.block_of(st)),
                            table.tint(st, 0),
                            b,
                            biomes.get(b)
                        );
                    }
                }
            }
        }
    }
    // Fit the picture to the meshed area, around the middle chunk.
    let scale = 7.0;
    let (cx0, cz0) = (middle.0 as f32 * 16.0 - 16.0, middle.1 as f32 * 16.0 - 16.0);
    let corners = [(0.0, 0.0), (48.0, 0.0), (0.0, 48.0), (48.0, 48.0)]
        .iter()
        .flat_map(|&(dx, dz)| {
            [(-64.0, 0.0), (384.0, 0.0)]
                .map(|(y, _)| project([cx0 + dx, y, cz0 + dz], scale, (0.0, 0.0)))
        })
        .collect::<Vec<_>>();
    // Only the part of the height with terrain: from the lowest to the highest quad.
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for (offset, m) in &meshes {
        for q in m.solid.iter().chain(&m.cutout).chain(&m.translucent) {
            for p in &q.positions {
                lo = lo.min(offset[1] + p[1]);
                hi = hi.max(offset[1] + p[1]);
            }
        }
    }
    let _ = corners;
    let pts: Vec<_> = [(0.0, lo), (48.0, lo), (0.0, hi), (48.0, hi)]
        .iter()
        .flat_map(|&(d, y)| {
            [(0.0, 0.0), (48.0, 48.0), (48.0, 0.0), (0.0, 48.0)]
                .map(|(dx, dz)| project([cx0 + dx + d * 0.0, y, cz0 + dz], scale, (0.0, 0.0)))
        })
        .collect();
    let (minx, maxx) = pts
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
    let (miny, maxy) = pts
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let (width, height) = (
        (maxx - minx).ceil() as usize + 8,
        (maxy - miny).ceil() as usize + 8,
    );
    let origin = (4.0 - minx, 4.0 - miny);
    let mut canvas = Canvas {
        width,
        height,
        colour: vec![[120, 170, 255]; width * height],
        depth: vec![f32::MIN; width * height],
    };
    for pass in 0..3 {
        for (offset, mesh) in &meshes {
            let quads = [&mesh.solid, &mesh.cutout, &mesh.translucent][pass];
            // Enclosed faces (no light at all) are left out: the picture is of the surface.
            for q in quads.iter().filter(|q| q.sky > 0 || q.block > 0) {
                draw_quad(
                    &mut canvas,
                    q,
                    *offset,
                    scale,
                    origin,
                    &sprites,
                    &pages,
                    pass == 2,
                );
            }
        }
    }
    let out = Path::new(PREVIEW).join("world");
    fs::create_dir_all(&out).unwrap();
    let path = out.join(format!("chunk_{}_{}.png", middle.0, middle.1));
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create(&path).unwrap()),
        width as u32,
        height as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&canvas.colour.concat())
        .unwrap();
    eprintln!("wrote {}", path.display());
}
