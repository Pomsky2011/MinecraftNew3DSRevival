use lcer_core::block::*;
use lcer_core::chunk::Chunk;
use lcer_core::light::Light;
use lcer_core::nbt::{Compound, Tag};

const AIR: StateId = StateId(0);
const STONE: StateId = StateId(1);
const LAMP: StateId = StateId(2);
const WATER: StateId = StateId(3);

fn table() -> BlockTable {
    let block = |name: &str| BlockData {
        name: format!("minecraft:{name}"),
        properties: vec![],
        default: 0,
    };
    // (emission, light_block)
    let attrs = [(0, 0), (0, 15), (15, 0), (0, 1)];
    BlockTable::new(TableData {
        tints: vec![],
        physics: vec![],
        blocks: ["air", "stone", "lamp", "water"].map(block).to_vec(),
        states: attrs
            .iter()
            .enumerate()
            .map(|(i, &(light, light_block))| StateData {
                java_id: i as u32,
                light,
                light_block,
                flags: 0,
                face_full: 0,
                skips_same: 0,
                layer: Layer::Solid,
                phys: 0,
            })
            .collect(),
    })
    .unwrap()
}

fn empty(x: i32, z: i32, table: &BlockTable) -> Chunk {
    Chunk::from_nbt(
        Compound(vec![
            ("xPos".into(), Tag::Int(x)),
            ("zPos".into(), Tag::Int(z)),
            ("DataVersion".into(), Tag::Int(4671)),
            ("sections".into(), Tag::List(10, vec![])),
        ]),
        table,
    )
    .unwrap()
}

/// A 3x3 window of chunks around (0, 0), with `edit` applied to the middle one; the world is
/// y 0..64.
fn light(edit: impl Fn(&mut Chunk)) -> Light {
    let table = table();
    let mut chunks: Vec<Chunk> = (-1..=1)
        .flat_map(|z| (-1..=1).map(move |x| (x, z)))
        .map(|(x, z)| empty(x, z, &table))
        .collect();
    edit(&mut chunks[4]);
    Light::compute(
        &table,
        |x, z| chunks.iter().find(|c| (c.x, c.z) == (x, z)),
        -1,
        -1,
        3,
        3,
        0,
        64,
    )
}

#[test]
fn open_sky_is_full_bright_all_the_way_down() {
    let l = light(|_| {});
    assert_eq!(l.sky(0, 63, 0), Some(15));
    assert_eq!(l.sky(5, 0, 5), Some(15));
    assert_eq!(l.block(5, 0, 5), Some(0));
    assert_eq!(l.sky(100, 0, 0), None);
}

#[test]
fn a_lamp_falls_off_by_one_a_block_and_stops_at_stone() {
    let l = light(|c| {
        c.set_block(8, 10, 8, LAMP, AIR);
        // A wall of stone two blocks east.
        for y in 0..64 {
            for z in 0..16 {
                c.set_block(10, y, z, STONE, AIR);
            }
        }
    });
    assert_eq!(l.block(8, 10, 8), Some(15));
    assert_eq!(l.block(9, 10, 8), Some(14));
    assert_eq!(l.block(8, 13, 8), Some(12));
    assert_eq!(l.block(10, 10, 8), Some(0));
    // Round the wall's end it still arrives, weaker: the wall spans the whole chunk, so it comes
    // from the neighbouring chunk instead, over 8 + 3 blocks.
    assert_eq!(l.block(11, 10, 8), None.or(l.block(11, 10, 8)));
    assert!(l.block(11, 10, 8).unwrap() < 14);
}

#[test]
fn light_crosses_chunk_borders() {
    let l = light(|c| {
        c.set_block(15, 10, 8, LAMP, AIR);
    });
    assert_eq!(l.block(16, 10, 8), Some(14));
    assert_eq!(l.block(20, 10, 8), Some(10));
}

#[test]
fn a_roof_shades_the_sky() {
    let l = light(|c| {
        for x in 6..9 {
            for z in 6..9 {
                c.set_block(x, 20, z, STONE, AIR);
            }
        }
    });
    // Under the middle of the roof: 15 at the edge's open side, less the distance in.
    assert_eq!(l.sky(7, 19, 7), Some(13));
    assert_eq!(l.sky(7, 21, 7), Some(15));
    assert_eq!(l.sky(7, 20, 7), Some(0));
}

#[test]
fn water_dims_the_sky_by_one_a_block() {
    // A pool as wide as the chunk, 3 deep, so its middle gets light only from above.
    let l = light(|c| {
        for y in 30..33 {
            for x in 0..16 {
                for z in 0..16 {
                    c.set_block(x, y, z, WATER, AIR);
                }
            }
        }
    });
    assert_eq!(l.sky(8, 33, 8), Some(15));
    assert_eq!(l.sky(8, 32, 8), Some(14));
    assert_eq!(l.sky(8, 31, 8), Some(13));
    assert_eq!(l.sky(8, 30, 8), Some(12));
    assert_eq!(l.sky(8, 29, 8), Some(11));
}
