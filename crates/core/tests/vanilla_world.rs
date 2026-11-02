//! Chunks from a real vanilla world (DESIGN.md §6, §11.2): every chunk of every region file in
//! `$N3DSR_TEST_WORLD` is read, saved into a fresh region, read back, and compared; and every
//! block must be one the table knows. The world is the player's own and the block table is
//! `n3dsr-build`'s (gitignored), so without both the test says so and passes. With
//! `$N3DSR_TEST_OUT` the re-saved regions are also written there, to be opened in the game.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use n3dsr_core::biome::{BiomeTable, decode_section};
use n3dsr_core::block::BlockTable;
use n3dsr_core::chunk::{Chunk, SECTION_VOLUME};
use n3dsr_core::region::Region;

const BIOMES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/romfs/biomes.bin"
);
const BLOCKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/romfs/blocks.bin"
);

fn region_files(world: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for dimension in ["region", "DIM-1/region", "DIM1/region"] {
        let Ok(entries) = fs::read_dir(world.join(dimension)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".mca") {
                found.push((entry.path(), format!("{dimension}/{name}")));
            }
        }
    }
    found.sort();
    found
}

fn coordinates(name: &str) -> (i32, i32) {
    let stem = name.rsplit('/').next().unwrap();
    let mut parts = stem.trim_end_matches(".mca").split('.').skip(1);
    (
        parts.next().unwrap().parse().unwrap(),
        parts.next().unwrap().parse().unwrap(),
    )
}

#[test]
fn a_vanilla_world_loads_and_saves_without_loss() {
    let (Some(world), Ok(blocks)) = (std::env::var_os("N3DSR_TEST_WORLD"), fs::read(BLOCKS)) else {
        eprintln!("note: set N3DSR_TEST_WORLD (and run n3dsr-build for blocks.bin) to run this");
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    // The biomes too, when the table is there: every section's must decode to biomes the game has.
    let biomes = fs::read(BIOMES)
        .ok()
        .map(|b| BiomeTable::from_bytes(&b).unwrap());
    let out = std::env::var_os("N3DSR_TEST_OUT").map(PathBuf::from);

    let (mut chunks, mut sections, mut single) = (0, 0, 0);
    for (path, name) in region_files(Path::new(&world)) {
        let (rx, rz) = coordinates(&name);
        let mut region = Region::open_path(&path).unwrap();
        let mut saved = Region::open(
            Cursor::new(Vec::new()),
            path.parent().map(Path::to_path_buf),
        )
        .unwrap();
        let mut local: Vec<_> = region.chunks().collect();
        local.sort();
        for (lx, lz) in local {
            let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
            let root = region.read_nbt(cx, cz).unwrap().unwrap();
            let chunk = Chunk::from_nbt(root.clone(), &table)
                .unwrap_or_else(|e| panic!("{name} chunk {cx},{cz}: {e}"));
            assert_eq!((chunk.x, chunk.z), (cx, cz), "{name}");

            let again = Chunk::from_nbt(chunk.to_nbt(&table), &table).unwrap();
            assert_eq!(again.rest, chunk.rest, "{name} chunk {cx},{cz}");
            assert_eq!(again.sections.len(), chunk.sections.len());
            for (a, b) in again.sections.iter().zip(&chunk.sections) {
                assert_eq!((a.y, &a.rest), (b.y, &b.rest), "{name} chunk {cx},{cz}");
                assert!((0..SECTION_VOLUME).all(|i| a.blocks.get(i) == b.blocks.get(i)));
                sections += 1;
                // Sections outside the world's height hold only light, no biomes.
                if let Some(biomes) = biomes.as_ref().filter(|_| a.has_blocks) {
                    decode_section(&a.rest, biomes)
                        .unwrap_or_else(|e| panic!("{name} chunk {cx},{cz} section {}: {e}", a.y));
                }
                single += (a.blocks.used().len() == 1) as usize;
            }
            // And through a region file, as it would be saved.
            saved.write_nbt(cx, cz, &chunk.to_nbt(&table), 1).unwrap();
            let loaded = Chunk::from_nbt(saved.read_nbt(cx, cz).unwrap().unwrap(), &table).unwrap();
            assert_eq!(loaded.rest, chunk.rest);
            assert!(
                loaded
                    .sections
                    .iter()
                    .zip(&chunk.sections)
                    .all(|(a, b)| a.y == b.y
                        && (0..SECTION_VOLUME).all(|i| a.blocks.get(i) == b.blocks.get(i)))
            );
            chunks += 1;
        }
        if let Some(out) = &out {
            let target = out.join(&name);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, saved.into_inner().into_inner()).unwrap();
        }
    }
    eprintln!("{chunks} chunks, {sections} sections ({single} of one block)");
    assert!(chunks > 0, "no chunks found under {world:?}");
}
