//! Our light against the game's own (DESIGN.md §5, §11.2): chunks of the overworld in
//! `$N3DSR_TEST_WORLD` carry the `SkyLight` and `BlockLight` the game saved. For chunks whose eight
//! neighbours exist, light is computed over the 3x3 window and compared cell by cell. Needs the
//! player's world and `n3dsr-build`'s `blocks.bin` (both gitignored); without them it says so.
//! `$N3DSR_LIGHT_SAMPLE` chunks (default 200) are taken, spread over the regions.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use n3dsr_core::block::BlockTable;
use n3dsr_core::chunk::{Chunk, index};
use n3dsr_core::light::Light;
use n3dsr_core::nbt::Tag;
use n3dsr_core::region::Region;

const BLOCKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/romfs/blocks.bin"
);

fn nibble(array: &[i8], i: usize) -> u8 {
    let byte = array[i / 2] as u8;
    if i.is_multiple_of(2) {
        byte & 15
    } else {
        byte >> 4
    }
}

fn stored<'a>(chunk: &'a Chunk, y: i8, key: &str) -> Option<&'a [i8]> {
    let section = chunk.sections.iter().find(|s| s.y == y)?;
    match section.rest.get(key)? {
        Tag::ByteArray(a) if a.len() == 2048 => Some(a),
        _ => None,
    }
}

#[test]
fn our_light_matches_the_games() {
    let (Some(world), Ok(blocks)) = (std::env::var_os("N3DSR_TEST_WORLD"), fs::read(BLOCKS)) else {
        eprintln!("note: set N3DSR_TEST_WORLD (and run n3dsr-build for blocks.bin) to run this");
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let sample: usize = std::env::var("N3DSR_LIGHT_SAMPLE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);

    // Load every overworld chunk of one region neighbourhood at a time would be heavy; load all.
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let Ok(entries) = fs::read_dir(Path::new(&world).join("region")) else {
        eprintln!("note: no overworld region folder");
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".mca"))
        .collect();
    files.sort_by_key(|e| e.file_name());
    for entry in files {
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut parts = name.trim_end_matches(".mca").split('.').skip(1);
        let (rx, rz): (i32, i32) = (
            parts.next().unwrap().parse().unwrap(),
            parts.next().unwrap().parse().unwrap(),
        );
        let mut region = Region::open_path(&entry.path()).unwrap();
        let mut local: Vec<_> = region.chunks().collect();
        local.sort();
        for (lx, lz) in local {
            let root = region
                .read_nbt(rx * 32 + lx, rz * 32 + lz)
                .unwrap()
                .unwrap();
            let chunk = Chunk::from_nbt(root, &table).unwrap();
            chunks.insert((chunk.x, chunk.z), chunk);
        }
        if chunks.len() > 6000 {
            break;
        }
    }

    let full = |c: &Chunk| {
        c.rest.get("Status").and_then(Tag::as_str) == Some("minecraft:full")
            && c.rest.get("isLightOn").and_then(Tag::as_i64) == Some(1)
    };
    let mut targets: Vec<(i32, i32)> = chunks
        .keys()
        .copied()
        .filter(|&(x, z)| {
            (-1..=1).all(|dz| (-1..=1).all(|dx| chunks.get(&(x + dx, z + dz)).is_some_and(full)))
        })
        .collect();
    targets.sort();
    let step = (targets.len() / sample.max(1)).max(1);
    let targets: Vec<_> = targets.into_iter().step_by(step).take(sample).collect();
    assert!(
        !targets.is_empty(),
        "no chunk with all eight neighbours and light"
    );

    let (mut cells, mut sky_bad, mut block_bad) = (0u64, 0u64, 0u64);
    let mut shown = 0;
    let (mut previewed_clean, mut previewed_bad) = (0, 0);
    for &(cx, cz) in &targets {
        let mut here = 0;
        let mut first_bad = None;
        let light = Light::compute(
            &table,
            |x, z| chunks.get(&(x, z)),
            cx - 1,
            cz - 1,
            3,
            3,
            -64,
            384,
        );
        let chunk = &chunks[&(cx, cz)];
        for section in &chunk.sections {
            if !(-4..20).contains(&section.y) {
                continue;
            }
            let sky = stored(chunk, section.y, "SkyLight");
            // The game leaves out an array that is one level throughout, and for sky light that is
            // 0 below ground and 15 above it: then ours must be uniform at one of the two.
            let sky_uniform = sky.is_none().then(|| {
                let first = light
                    .sky(cx * 16, i32::from(section.y) * 16, cz * 16)
                    .unwrap();
                let all = (0..16).all(|y| {
                    (0..16).all(|z| {
                        (0..16).all(|x| {
                            light.sky(cx * 16 + x, i32::from(section.y) * 16 + y, cz * 16 + z)
                                == Some(first)
                        })
                    })
                });
                all && (first == 0 || first == 15)
            });
            let block = stored(chunk, section.y, "BlockLight");
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let i = index(x, y, z);
                        let (ax, ay, az) = (
                            cx * 16 + x as i32,
                            i32::from(section.y) * 16 + y as i32,
                            cz * 16 + z as i32,
                        );
                        let want_block = block.map_or(0, |a| nibble(a, i));
                        let got_sky = light.sky(ax, ay, az).unwrap();
                        let want_sky = sky.map_or(got_sky, |a| nibble(a, i));
                        let got_block = light.block(ax, ay, az).unwrap();
                        cells += 1;
                        let sky_wrong = match sky_uniform {
                            Some(ok) => !ok,
                            None => got_sky != want_sky,
                        };
                        if sky_wrong {
                            sky_bad += 1;
                        }
                        if got_block != want_block {
                            block_bad += 1;
                        }
                        if (sky_wrong || got_block != want_block) && first_bad.is_none() {
                            first_bad = Some((ax, ay, az));
                        }
                        if (sky_wrong || got_block != want_block) && shown < 24 && here < 2 {
                            shown += 1;
                            here += 1;
                            let state = section.blocks.get(i);
                            eprintln!(
                                "  {ax},{ay},{az} {}: sky {got_sky} (game {want_sky}), block {got_block} (game {want_block})",
                                table.name(table.block_of(state))
                            );
                        }
                    }
                }
            }
        }
        let clean = first_bad.is_none();
        if (clean && previewed_clean < 2) || (!clean && previewed_bad < 8) {
            let (px, py, pz) = first_bad.unwrap_or((cx * 16 + 8, 70, cz * 16 + 8));
            let tag = format!("chunk_{cx}_{cz}{}", if clean { "_clean" } else { "" });
            let dir = Path::new(PREVIEW);
            // Looking down at the level of the first difference; and from the side through it.
            preview(
                &dir.join(format!("{tag}_top.png")),
                &table,
                chunk,
                &light,
                16,
                16,
                12,
                |u, v| (cx * 16 + u as i32, py, cz * 16 + v as i32),
            );
            preview(
                &dir.join(format!("{tag}_side.png")),
                &table,
                chunk,
                &light,
                16,
                48,
                8,
                |u, v| (cx * 16 + u as i32, py - 24 + v as i32, pz),
            );
            let _ = px;
            if clean {
                previewed_clean += 1;
            } else {
                previewed_bad += 1;
            }
        }
    }

    eprintln!(
        "{} chunks, {cells} cells: sky differs in {sky_bad} ({:.4}%), block in {block_bad} ({:.4}%)",
        targets.len(),
        sky_bad as f64 * 100.0 / cells as f64,
        block_bad as f64 * 100.0 / cells as f64
    );
    // Known: a few thousandths of a percent differ, around thin plants and leaves, cause not yet
    // found (the table's values are right; the saved light may be stale there). Guards against more.
    assert!(
        (sky_bad + block_bad) as f64 / (2.0 * cells as f64) < 0.0005,
        "light drifted from the game's"
    );
}

const PREVIEW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/preview/light"
);

/// What the game stored at a block: `None` where it left the array out (uniform 0 or 15).
fn game_level(chunk: &Chunk, key: &str, x: i32, y: i32, z: i32) -> Option<u8> {
    let i = index(x as usize & 15, (y & 15) as usize, z as usize & 15);
    stored(chunk, (y >> 4) as i8, key).map(|a| nibble(a, i))
}

/// A preview image: a plane of the chunk (`at(u, v)` gives a block's absolute x, y, z; `w` x `h`
/// of them), as sky light then block light (rows) in ours, the game's and the difference
/// (columns). Opaque blocks are brown; red is where ours is darker than the game's, blue brighter.
#[allow(clippy::too_many_arguments)]
fn preview(
    path: &Path,
    table: &BlockTable,
    chunk: &Chunk,
    light: &Light,
    w: usize,
    h: usize,
    scale: usize,
    at: impl Fn(usize, usize) -> (i32, i32, i32),
) {
    let (pw, ph) = (w * scale, h * scale);
    let (width, height) = (pw * 3 + 8, ph * 2 + 4);
    let mut pixels = vec![24u8; width * height * 3];
    for (row, key) in ["SkyLight", "BlockLight"].into_iter().enumerate() {
        let sky = row == 0;
        for v in 0..h {
            for u in 0..w {
                let (x, y, z) = at(u, h - 1 - v);
                let ours = if sky {
                    light.sky(x, y, z)
                } else {
                    light.block(x, y, z)
                }
                .unwrap_or(0);
                let section = chunk.sections.iter().find(|s| i32::from(s.y) == y >> 4);
                let state = section.map(|s| {
                    s.blocks
                        .get(index(x as usize & 15, (y & 15) as usize, z as usize & 15))
                });
                let opaque = state.is_some_and(|st| table.light_block(st) == 15);
                let theirs =
                    game_level(chunk, key, x, y, z).unwrap_or(if sky { ours.min(15) } else { 0 });
                let shade = |l: u8| -> [u8; 3] {
                    let g = u32::from(l) * 17;
                    if sky {
                        [(g * 6 / 10) as u8, (g * 85 / 100) as u8, g as u8]
                    } else {
                        [g as u8, (g * 8 / 10) as u8, (g * 3 / 10) as u8]
                    }
                };
                let brown = [70, 52, 40];
                let colours = [
                    if opaque { brown } else { shade(ours) },
                    if opaque { brown } else { shade(theirs) },
                    if opaque || ours == theirs {
                        [0, 0, 0]
                    } else {
                        let d = (u32::from(ours.abs_diff(theirs)) * 60 + 100).min(255) as u8;
                        if ours < theirs { [d, 0, 0] } else { [0, 0, d] }
                    },
                ];
                for (col, rgb) in colours.iter().enumerate() {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let (px, py) = (
                                col * (pw + 4) + u * scale + dx,
                                row * (ph + 4) + v * scale + dy,
                            );
                            let o = (py * width + px) * 3;
                            pixels[o..o + 3].copy_from_slice(rgb);
                        }
                    }
                }
            }
        }
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create(path).unwrap()),
        width as u32,
        height as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}
