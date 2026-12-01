//! Where a vanilla world has water: reads every chunk of every overworld region file and prints
//! the chunks that hold fluid, best view centres first (a chunk whose 3x3 around it also has water,
//! then nearest the world's origin).
//!
//! usage: cargo run --release -p n3dsr-core --example find_fluid -- <world folder> [lava]
//! (reads `assets/1.21.11/romfs/blocks.bin`, the player's build output.)

use std::collections::HashMap;
use std::path::Path;

use n3dsr_core::block::{BlockTable, FluidKind};
use n3dsr_core::chunk::Chunk;
use n3dsr_core::region::Region;

const BLOCKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/romfs/blocks.bin"
);

fn main() {
    let mut args = std::env::args().skip(1);
    let world = args
        .next()
        .expect("usage: find_fluid <world folder> [lava]");
    let kind = if args.next().as_deref() == Some("lava") {
        FluidKind::Lava
    } else {
        FluidKind::Water
    };
    let table = BlockTable::from_bytes(&std::fs::read(BLOCKS).expect("blocks.bin")).unwrap();

    // Chunk -> how many sections hold the fluid.
    let mut found: HashMap<(i32, i32), u32> = HashMap::new();
    let mut files: Vec<_> = std::fs::read_dir(Path::new(&world).join("region"))
        .expect("no region folder")
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let parts: Vec<&str> = name.split('.').collect();
        let (Some(Ok(rx)), Some(Ok(rz))) = (
            parts.get(1).map(|p| p.parse::<i32>()),
            parts.get(2).map(|p| p.parse::<i32>()),
        ) else {
            continue;
        };
        let Ok(Some(mut region)) = Region::open_existing(&path) else {
            continue;
        };
        for dz in 0..32 {
            for dx in 0..32 {
                let (x, z) = (rx * 32 + dx, rz * 32 + dz);
                let Ok(Some(root)) = region.read_nbt(x, z) else {
                    continue;
                };
                let Ok(chunk) = Chunk::from_nbt(root, &table) else {
                    continue;
                };
                let sections = chunk
                    .sections
                    .iter()
                    .filter(|s| {
                        s.has_blocks
                            && s.blocks
                                .used()
                                .iter()
                                .any(|&st| table.fluid(st).is_some_and(|f| f.kind == kind))
                    })
                    .count() as u32;
                if sections > 0 {
                    found.insert((x, z), sections);
                }
            }
        }
    }

    // How many of the 3x3 around each chunk have it, and how far it lies from the origin.
    let mut best: Vec<_> = found
        .keys()
        .map(|&(x, z)| {
            let around = (-1..=1)
                .flat_map(|dz| (-1..=1).map(move |dx| (x + dx, z + dz)))
                .filter(|c| found.contains_key(c))
                .count();
            (around, x, z)
        })
        .collect();
    best.sort_by_key(|&(around, x, z)| (std::cmp::Reverse(around), x.abs() + z.abs()));
    println!(
        "{} chunks with {kind:?}; best centres (chunk x z, of 9 around):",
        found.len()
    );
    for (around, x, z) in best.iter().take(12) {
        println!("  {x} {z}  {around}/9   region r.{}.{}", x >> 5, z >> 5);
    }
}
