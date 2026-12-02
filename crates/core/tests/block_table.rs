use lcer_core::block::*;

fn prop(name: &str, values: &[&str]) -> PropertyData {
    PropertyData {
        name: name.into(),
        values: values.iter().map(|v| v.to_string()).collect(),
    }
}

/// air (one state), then a block with two properties (3 x 2 states, default 4), ids offset from ours.
fn table() -> BlockTable {
    let state = |java_id| StateData {
        java_id,
        light: 0,
        light_block: 0,
        flags: 0,
        face_full: 0,
        skips_same: 0,
        layer: Layer::Solid,
        phys: 0,
    };
    BlockTable::new(TableData {
        tints: vec![],
        physics: vec![],
        blocks: vec![
            BlockData {
                name: "minecraft:air".into(),
                properties: vec![],
                default: 0,
            },
            BlockData {
                name: "minecraft:thing".into(),
                properties: vec![prop("a", &["x", "y", "z"]), prop("b", &["t", "f"])],
                default: 4,
            },
        ],
        states: [10, 11, 12, 13, 14, 15, 16].map(state).to_vec(),
    })
    .unwrap()
}

#[test]
fn states_are_arithmetic_on_the_offset() {
    let t = table();
    let thing = t.block_by_name("minecraft:thing").unwrap();
    let default = t.default_state(thing);
    assert_eq!(default, StateId(5));
    assert_eq!((t.value(default, 0), t.value(default, 1)), (2, 0));
    assert_eq!(t.state(thing, &[2, 0]), Some(default));
    // The last property varies fastest.
    assert_eq!(t.state(thing, &[0, 1]), Some(StateId(2)));
    assert_eq!(t.with(default, 1, 1), Some(StateId(6)));
    assert_eq!(t.with(default, 0, 3), None);
    assert_eq!(
        t.block_of(StateId(0)),
        t.block_by_name("minecraft:air").unwrap()
    );
    assert_eq!(t.block_of(StateId(6)), thing);
}

#[test]
fn java_ids_map_at_the_edges() {
    let t = table();
    assert_eq!(t.java_id(StateId(3)), 13);
    assert_eq!(t.from_java_id(13), Some(StateId(3)));
    assert_eq!(t.from_java_id(9), None);
    assert_eq!(t.from_java_id(1000), None);
}

#[test]
fn a_table_with_the_wrong_state_count_is_refused() {
    let mut data = TableData::default();
    data.blocks.push(BlockData {
        name: "minecraft:x".into(),
        properties: vec![prop("a", &["1", "2"])],
        default: 0,
    });
    assert!(BlockTable::new(data).is_err());
}
