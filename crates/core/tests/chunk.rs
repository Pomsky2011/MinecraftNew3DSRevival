use lcer_core::block::*;
use lcer_core::chunk::*;
use lcer_core::nbt::{Compound, Tag};
use lcer_core::random::JavaRandom;

fn prop(name: &str, values: &[&str]) -> PropertyData {
    PropertyData {
        name: name.into(),
        values: values.iter().map(|v| v.to_string()).collect(),
    }
}

/// air, then 40 plain blocks, then a slab (type x waterlogged, default bottom/false).
fn table() -> BlockTable {
    let mut blocks = vec![BlockData {
        name: "minecraft:air".into(),
        properties: vec![],
        default: 0,
    }];
    for i in 0..40 {
        blocks.push(BlockData {
            name: format!("minecraft:b{i}"),
            properties: vec![],
            default: 0,
        });
    }
    blocks.push(BlockData {
        name: "minecraft:slab".into(),
        properties: vec![
            prop("type", &["top", "bottom", "double"]),
            prop("waterlogged", &["true", "false"]),
        ],
        default: 3,
    });
    let states = (0..47)
        .map(|java_id| StateData {
            java_id,
            light: 0,
            light_block: 0,
            flags: 0,
            face_full: 0,
            skips_same: 0,
            layer: Layer::Solid,
            phys: 0,
        })
        .collect();
    BlockTable::new(TableData {
        blocks,
        states,
        tints: vec![],
        physics: vec![],
    })
    .unwrap()
}

#[test]
fn edits_match_a_flat_array_and_survive_packing() {
    let mut random = JavaRandom::new(42);
    // Few distinct states, then enough to pass 16, 32 and 64 palette entries.
    for distinct in [1, 3, 16, 17, 33, 47] {
        let mut blocks = Blocks::filled(StateId(0));
        let mut flat = vec![StateId(0); SECTION_VOLUME];
        for _ in 0..6000 {
            let i = random.next_int_bounded(SECTION_VOLUME as i32) as usize;
            let state = StateId(random.next_int_bounded(distinct) as u16);
            assert_eq!(blocks.set(i, state), flat[i]);
            flat[i] = state;
        }
        for (i, &want) in flat.iter().enumerate() {
            assert_eq!(blocks.get(i), want, "{distinct} states, block {i}");
        }
        let (palette, data) = blocks.to_packed();
        let used = flat.iter().collect::<std::collections::BTreeSet<_>>().len();
        assert_eq!(palette.len(), used);
        let back = Blocks::from_packed(palette, &data).unwrap();
        for (i, &want) in flat.iter().enumerate() {
            assert_eq!(back.get(i), want);
        }
    }
}

#[test]
fn a_single_state_stores_no_data_and_packing_follows_java() {
    let one = Blocks::filled(StateId(5));
    assert_eq!(one.to_packed(), (vec![StateId(5)], vec![]));
    let mut two = Blocks::filled(StateId(5));
    two.set(0, StateId(6));
    let (palette, data) = two.to_packed();
    // First met first; 4 bits each, 16 to a long, 256 longs; index 0 is the low nibble of long 0.
    assert_eq!(palette, [StateId(6), StateId(5)]);
    assert_eq!(data.len(), 256);
    assert_eq!(data[0], 0x1111_1111_1111_1110);
    assert_eq!(data[1], 0x1111_1111_1111_1111);
    // 33 distinct need 6 bits: 10 to a long, 410 longs.
    let mut many = Blocks::filled(StateId(0));
    for i in 0..33 {
        many.set(i, StateId(i as u16));
    }
    assert_eq!(many.to_packed().1.len(), 410);
}

#[test]
fn bad_saved_data_is_refused() {
    assert!(Blocks::from_packed(vec![], &[]).is_err());
    assert!(Blocks::from_packed(vec![StateId(0), StateId(1)], &[0; 255]).is_err());
    // An index of 2 in a palette of 2.
    let mut data = vec![0i64; 256];
    data[0] = 2;
    assert!(Blocks::from_packed(vec![StateId(0), StateId(1)], &data).is_err());
}

fn compound(entries: Vec<(&str, Tag)>) -> Compound {
    Compound(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn root(sections: Vec<Tag>) -> Compound {
    compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("xPos", Tag::Int(-3)),
        ("zPos", Tag::Int(7)),
        ("Status", Tag::String("minecraft:full".into())),
        (
            "block_entities",
            Tag::List(
                10,
                vec![Tag::Compound(compound(vec![(
                    "id",
                    Tag::String("x".into()),
                )]))],
            ),
        ),
        ("sections", Tag::List(10, sections)),
    ])
}

fn section(y: i8, palette: Vec<Compound>, data: Option<Vec<i64>>) -> Tag {
    let mut states = vec![(
        "palette",
        Tag::List(10, palette.into_iter().map(Tag::Compound).collect()),
    )];
    if let Some(d) = data {
        states.push(("data", Tag::LongArray(d)));
    }
    Tag::Compound(compound(vec![
        ("Y", Tag::Byte(y)),
        ("block_states", Tag::Compound(compound(states))),
        ("SkyLight", Tag::ByteArray(vec![1, 2, 3])),
    ]))
}

fn entry(name: &str) -> Compound {
    compound(vec![("Name", Tag::String(name.into()))])
}

#[test]
fn a_chunk_keeps_what_it_does_not_model_and_defaults_missing_properties() {
    let table = table();
    let slab = compound(vec![
        ("Name", Tag::String("minecraft:slab".into())),
        (
            "Properties",
            Tag::Compound(compound(vec![
                ("type", Tag::String("top".into())),
                ("gone", Tag::String("?".into())),
            ])),
        ),
    ]);
    // Sections out of order; the second is all one block.
    let tag = root(vec![
        section(1, vec![entry("minecraft:b7")], None),
        section(-4, vec![entry("minecraft:air"), slab], Some(vec![0; 256])),
    ]);
    let chunk = Chunk::from_nbt(tag, &table).unwrap();
    assert_eq!((chunk.x, chunk.z, chunk.data_version), (-3, 7, 4671));
    assert_eq!(
        chunk.sections.iter().map(|s| s.y).collect::<Vec<_>>(),
        [-4, 1]
    );
    assert_eq!(chunk.block(0, 20, 0), Some(StateId(8)));
    assert_eq!(chunk.block(0, 100, 0), None);

    let out = chunk.to_nbt(&table);
    assert_eq!(
        out.get("Status"),
        Some(&Tag::String("minecraft:full".into()))
    );
    assert!(out.get("block_entities").is_some());
    let again = Chunk::from_nbt(out, &table).unwrap();
    // Unused palette entries are dropped on saving (as Java does), so compare the blocks, not the
    // palettes.
    assert_eq!(again.rest, chunk.rest);
    assert_eq!(again.sections.len(), chunk.sections.len());
    for (a, b) in again.sections.iter().zip(&chunk.sections) {
        assert_eq!((a.y, &a.rest), (b.y, &b.rest));
        assert!((0..SECTION_VOLUME).all(|i| a.blocks.get(i) == b.blocks.get(i)));
    }
    // Light rode along in the section.
    assert!(again.sections[0].rest.get("SkyLight").is_some());
}

#[test]
fn a_slab_state_round_trips_with_every_property_written() {
    let table = table();
    let block = table.block_by_name("minecraft:slab").unwrap();
    let state = table.state(block, &[2, 0]).unwrap();
    let c = state_to_nbt(state, &table);
    let props = c.get("Properties").and_then(Tag::as_compound).unwrap();
    assert_eq!(props.get("type"), Some(&Tag::String("double".into())));
    assert_eq!(props.get("waterlogged"), Some(&Tag::String("true".into())));
    assert_eq!(state_from_nbt(&c, &table), Ok(state));
}

#[test]
fn an_unknown_block_is_an_error_not_air() {
    let table = table();
    let tag = root(vec![section(0, vec![entry("modded:thing")], None)]);
    assert_eq!(
        Chunk::from_nbt(tag, &table),
        Err(ChunkError::UnknownBlock("modded:thing".into()))
    );
}

#[test]
fn set_block_makes_a_section_when_the_chunk_has_none() {
    let table = table();
    let air = StateId(0);
    let mut chunk = Chunk::from_nbt(root(vec![]), &table).unwrap();
    assert_eq!(chunk.set_block(3, -64, 4, StateId(9), air), Some(air));
    assert_eq!(chunk.sections.len(), 1);
    assert_eq!(chunk.sections[0].y, -4);
    assert_eq!(chunk.block(3, -64, 4), Some(StateId(9)));
    assert_eq!(chunk.block(3, -63, 4), Some(air));
}

#[test]
fn a_light_only_section_is_written_back_without_blocks() {
    let table = table();
    let light_only = Tag::Compound(compound(vec![
        ("Y", Tag::Byte(-5)),
        ("SkyLight", Tag::ByteArray(vec![0; 4])),
    ]));
    let mut chunk = Chunk::from_nbt(root(vec![light_only]), &table).unwrap();
    assert!(!chunk.sections[0].has_blocks);
    let out = chunk.to_nbt(&table);
    let Some(Tag::List(_, sections)) = out.get("sections") else {
        panic!()
    };
    assert!(
        sections[0]
            .as_compound()
            .unwrap()
            .get("block_states")
            .is_none()
    );
    // Placing a block there gives it some.
    chunk.set_block(0, -80, 0, StateId(2), StateId(0));
    assert!(chunk.sections[0].has_blocks);
}
