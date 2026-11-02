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
    for &(cx, cz) in &targets {
        let mut here = 0;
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
