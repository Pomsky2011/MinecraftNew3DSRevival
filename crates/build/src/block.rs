//! Reads the block state helper's text (`BlockStates.java`) into the table `core` loads.

use std::collections::HashMap;

use lcer_core::block::{
    BlockData, Layer, Physics, PropertyData, StateData, TableData, Tint, TintData,
};

/// One record a line: `block <name> <states> <default id>`, `prop <name> <value>...`, and
/// `state <id> <value index>... | <light> <occludes> <air> <fluid> <random tick> <replaceable> <light block> <shape light>`.
pub fn parse(text: &str) -> Result<TableData, String> {
    let mut table = TableData::default();
    // The current block's Java id for its default state, and the states read for it.
    let mut default_id = 0u32;
    let mut first_state = 0usize;
    let mut declared = 0usize;
    let mut tints: Vec<(u32, u8, Tint)> = Vec::new();
    // Each distinct `phys` line once, by its text.
    let mut physics_of: HashMap<&str, u32> = HashMap::new();
    for (n, line) in text.lines().enumerate() {
        let at = |e: String| format!("line {}: {e}", n + 1);
        let mut words = line.split(' ');
        match words.next() {
            Some("block") => {
                close(&mut table, default_id, first_state, declared).map_err(&at)?;
                let name = words
                    .next()
                    .ok_or_else(|| at("block without a name".into()))?;
                declared = number(words.next()).map_err(&at)? as usize;
                default_id = number(words.next()).map_err(&at)?;
                first_state = table.states.len();
                table.blocks.push(BlockData {
                    name: name.into(),
                    properties: vec![],
                    default: 0,
                });
            }
            Some("prop") => {
                let name = words
                    .next()
                    .ok_or_else(|| at("property without a name".into()))?;
                let values = words.map(String::from).collect();
                let block = table
                    .blocks
                    .last_mut()
                    .ok_or_else(|| at("property before a block".into()))?;
                block.properties.push(PropertyData {
                    name: name.into(),
                    values,
                });
            }
            Some("state") => {
                let (head, tail) = line[6..]
                    .split_once(" | ")
                    .ok_or_else(|| at("state without attributes".into()))?;
                let mut head = head.split(' ');
                let java_id = number(head.next()).map_err(&at)?;
                let block = table
                    .blocks
                    .last()
                    .ok_or_else(|| at("state before a block".into()))?;
                // The layout core relies on: the offset in the block is these values, mixed radix,
                // the last property fastest.
                let mut offset = 0usize;
                for property in &block.properties {
                    let value = number(head.next()).map_err(&at)? as usize;
                    if value >= property.values.len() {
                        return Err(at(format!("{} has no value {value}", property.name)));
                    }
                    offset = offset * property.values.len() + value;
                }
                if offset != table.states.len() - first_state {
                    return Err(at(format!("state {java_id} is out of the expected order")));
                }
                let (numbers, layer) = tail
                    .rsplit_once(' ')
                    .ok_or_else(|| at("no render layer".into()))?;
                let layer = match layer {
                    "SOLID" => Layer::Solid,
                    "CUTOUT" => Layer::Cutout,
                    "TRANSLUCENT" => Layer::Translucent,
                    "TRIPWIRE" => Layer::Tripwire,
                    other => return Err(at(format!("render layer {other:?}"))),
                };
                let a: Vec<u32> = numbers
                    .split(' ')
                    .map(|w| number(Some(w)))
                    .collect::<Result<_, _>>()
                    .map_err(&at)?;
                // A table from before the helper said which states are solid (`isSolid`) gets the
                // nearest guess: a full block, or one with a full face.
                let (a, solid) = match a.len() {
                    11 => (&a[..10], a[10]),
                    // The occludes and full faces attributes.
                    10 => (&a[..], u32::from(a[1] != 0 || a[8] != 0)),
                    _ => return Err(at("expected ten or eleven attributes".into())),
                };
                let [
                    light,
                    occludes,
                    air,
                    fluid,
                    random,
                    replaceable,
                    light_block,
                    shape_light,
                    face_full,
                    skips_same,
                ] = a[..]
                else {
                    unreachable!()
                };
                use lcer_core::block::flags::*;
                let flags = [
                    (occludes, OCCLUDES),
                    (air, AIR),
                    (fluid, HAS_FLUID),
                    (random, RANDOM_TICKS),
                    (replaceable, REPLACEABLE),
                    (shape_light, SHAPE_LIGHT),
                    (solid, SOLID),
                ]
                .iter()
                .filter(|(on, _)| *on != 0)
                .fold(0, |f, (_, bit)| f | bit);
                table.states.push(StateData {
                    java_id,
                    light: light as u8,
                    light_block: light_block as u8,
                    face_full: face_full as u8,
                    skips_same: skips_same as u8,
                    layer,
                    phys: 0,
                    flags,
                });
            }
            Some("phys") => {
                // `phys <friction bits> <speed bits> <jump bits> <offset> <climbable> <boxes> <hex bits>...`
                let state = table
                    .states
                    .last_mut()
                    .ok_or_else(|| at("phys before a state".into()))?;
                let rest = &line[5..];
                let index = match physics_of.get(rest) {
                    Some(&index) => index,
                    None => {
                        let physics = parse_physics(rest).map_err(&at)?;
                        table.physics.push(physics);
                        let index = table.physics.len() as u32 - 1;
                        physics_of.insert(rest, index);
                        index
                    }
                };
                state.phys = index;
            }
            Some("tint") => {
                let java_id = number(words.next()).map_err(&at)?;
                let mask = number(words.next()).map_err(&at)?;
                let tint = match (words.next(), words.next()) {
                    (Some("grass"), None) => Tint::Grass,
                    (Some("foliage"), None) => Tint::Foliage,
                    (Some("dry_foliage"), None) => Tint::DryFoliage,
                    (Some("water"), None) => Tint::Water,
                    (Some("fixed"), rgb) => Tint::Fixed(number(rgb).map_err(&at)?),
                    _ => return Err(at(format!("unknown tint in {line:?}"))),
                };
                if mask > 15 {
                    return Err(at(format!("tint mask {mask}")));
                }
                tints.push((java_id, mask as u8, tint));
            }
            _ => return Err(at(format!("unknown record {line:?}"))),
        }
    }
    close(&mut table, default_id, first_state, declared)?;
    // Tints name states by Java's id; ours are dense.
    let dense: std::collections::HashMap<u32, u32> = table
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (s.java_id, i as u32))
        .collect();
    for (java_id, mask, tint) in tints {
        let state = *dense
            .get(&java_id)
            .ok_or_else(|| format!("a tint on state {java_id}, which isn't one"))?;
        table.tints.push(TintData { state, mask, tint });
    }
    table.tints.sort_by_key(|t| t.state);
    Ok(table)
}

/// Finishes the block before: its state count, and its default as an offset.
/// The words of a `phys` line after its name.
fn parse_physics(rest: &str) -> Result<Physics, String> {
    let mut words = rest.split(' ');
    let float = |word: Option<&str>| number(word).map(f32::from_bits);
    let friction = float(words.next())?;
    let speed_factor = float(words.next())?;
    let jump_factor = float(words.next())?;
    let offset = number(words.next())? != 0;
    let climbable = number(words.next())? != 0;
    let count = number(words.next())? as usize;
    let mut coordinates = Vec::with_capacity(count * 6);
    for word in words {
        let bits = u64::from_str_radix(word, 16).map_err(|_| format!("{word:?} isn't hex"))?;
        coordinates.push(f64::from_bits(bits));
    }
    if coordinates.len() != count * 6 {
        return Err(format!(
            "{count} boxes need {} numbers, {} given",
            count * 6,
            coordinates.len()
        ));
    }
    let boxes = coordinates.as_chunks::<6>().0.to_vec();
    Ok(Physics {
        friction,
        speed_factor,
        jump_factor,
        offset,
        climbable,
        boxes,
    })
}

fn close(
    table: &mut TableData,
    default_id: u32,
    first: usize,
    declared: usize,
) -> Result<(), String> {
    let Some(block) = table.blocks.last_mut() else {
        return Ok(());
    };
    let read = table.states.len() - first;
    if read != declared {
        return Err(format!(
            "{}: {declared} states declared, {read} listed",
            block.name
        ));
    }
    block.default = table.states[first..]
        .iter()
        .position(|s| s.java_id == default_id)
        .ok_or_else(|| {
            format!(
                "{}: default state {default_id} isn't one of its states",
                block.name
            )
        })? as u32;
    Ok(())
}

fn number(word: Option<&str>) -> Result<u32, String> {
    let word = word.ok_or("a number is missing")?;
    word.parse().map_err(|_| format!("{word:?} isn't a number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "block minecraft:air 1 0\nstate 0 | 0 0 1 0 0 1 0 0 0 0 SOLID\n\
        block minecraft:slab 4 3\nprop type top bottom double\nprop waterlogged true false\n\
        state 1 0 0 | 0 1 0 0 0 0 15 0 63 0 SOLID\nstate 2 0 1 | 0 1 0 0 0 0 15 0 63 0 SOLID\nstate 3 1 0 | 0 1 0 0 0 0 15 0 63 0 SOLID\nstate 4 1 1 | 0 1 0 1 0 0 1 0 0 63 TRANSLUCENT\ntint 4 3 water\ntint 1 15 fixed 6396257\n";

    #[test]
    fn reads_blocks_properties_defaults_and_flags() {
        let table = parse(SAMPLE).unwrap();
        assert_eq!(table.blocks.len(), 2);
        assert_eq!(table.blocks[1].properties[1].values, ["true", "false"]);
        assert_eq!(table.blocks[1].default, 2);
        assert_eq!(table.states[0].flags, 2 | 16);
        assert_eq!(
            table.states[4].flags,
            1 | 4 | lcer_core::block::flags::SOLID
        );
    }

    #[test]
    fn reads_a_physics_line_per_state_keeping_each_distinct_one_once() {
        let text = "block minecraft:air 1 0\nstate 0 | 0 0 1 0 0 1 0 0 0 0 SOLID\n\
            phys 1058642330 1065353216 1065353216 0 0 0\n\
            block minecraft:stone 2 1\nprop a x y\n\
            state 1 0 | 0 1 0 0 0 0 15 0 63 0 SOLID\n\
            phys 1058642330 1065353216 1065353216 0 0 1 0 0 0 3ff0000000000000 3ff0000000000000 3ff0000000000000\n\
            state 2 1 | 0 1 0 0 0 0 15 0 63 0 SOLID\n\
            phys 1058642330 1065353216 1065353216 0 0 1 0 0 0 3ff0000000000000 3ff0000000000000 3ff0000000000000\n";
        let table = parse(text).unwrap();
        // Air's empty shape and stone's full one, the second stone state sharing the first's.
        assert_eq!(table.physics.len(), 2);
        assert_eq!(
            table.states.iter().map(|s| s.phys).collect::<Vec<_>>(),
            [0, 1, 1]
        );
        assert!(table.physics[0].boxes.is_empty());
        assert_eq!(table.physics[1].boxes, [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
        assert_eq!(table.physics[1].friction, 0.6);
        assert!(parse("phys 0 0 0 0 0 0\n").is_err());
        assert!(
            parse(&text.replace(
                "0 0 1 0 0 0 3ff0000000000000 3ff0000000000000 3ff",
                "0 0 2 0 0 0 3ff0000000000000 3ff0000000000000 3ff"
            ))
            .is_err()
        );
    }

    #[test]
    fn refuses_states_out_of_order() {
        let swapped = SAMPLE
            .replace("state 2 0 1", "state 2 1 0")
            .replace("state 3 1 0", "state 3 0 1");
        assert!(
            parse(&swapped)
                .unwrap_err()
                .contains("out of the expected order")
        );
    }

    /// The game's own table (`./gradlew blockStates` in mod/; Mojang-derived, so gitignored): passes
    /// with a note when it's absent.
    #[test]
    fn reads_the_games_own_table() {
        check_games_table(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../mod/build/block-states/blocks.txt"
        ));
    }

    /// The same facts of what `lcer-build` itself got from the helper, which runs on another Java
    /// against Fabric's intermediary names (where reflection by name breaks).
    #[test]
    fn reads_the_builds_own_table() {
        check_games_table(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/1.21.11/blocks.txt"
        ));
    }

    fn check_games_table(path: &str) {
        let Ok(text) = std::fs::read_to_string(path) else {
            eprintln!("note: {path} is absent");
            return;
        };
        let table = lcer_core::block::BlockTable::new(parse(&text).unwrap()).unwrap();
        assert_eq!((table.block_count(), table.state_count()), (1166, 29671));
        let stairs = table.block_by_name("minecraft:oak_stairs").unwrap();
        assert_eq!(table.properties(stairs).len(), 4);
        let default = table.default_state(stairs);
        // Java's ids are dense and in registry order, so ours coincide with them for this release.
        assert_eq!(table.from_java_id(table.java_id(default)), Some(default));
        // The fluid each state is worked out to hold agrees with the helper's flag on all of them.
        for i in 0..table.state_count() {
            let state = lcer_core::block::StateId(i as u16);
            assert_eq!(
                table.fluid(state).is_some(),
                table.has_flag(state, lcer_core::block::flags::HAS_FLUID),
                "state {i} of {}",
                table.name(table.block_of(state))
            );
        }
        {
            use lcer_core::block::{Fluid, FluidKind};
            let water = table.block_by_name("minecraft:water").unwrap();
            let first = table.default_state(water).0 as usize - table.default_offset(water);
            let at = |level: usize| table.fluid(lcer_core::block::StateId((first + level) as u16));
            let water_of = |amount, falling| {
                Some(Fluid {
                    kind: FluidKind::Water,
                    amount,
                    falling,
                })
            };
            assert_eq!(at(0), water_of(8, false));
            assert_eq!(at(1), water_of(7, false));
            assert_eq!(at(7), water_of(1, false));
            assert_eq!(at(8), water_of(8, true));
            assert_eq!(at(15), water_of(8, true));
        }
        // What the mesher relies on.
        use lcer_core::block::{Face, Tint};
        let state = |name: &str| table.default_state(table.block_by_name(name).unwrap());
        assert!(
            Face::ALL
                .iter()
                .all(|&f| table.face_full(state("minecraft:stone"), f))
        );
        assert!(!table.face_full(state("minecraft:glass"), Face::Up));
        assert!(table.skips_same(state("minecraft:glass"), Face::Up));
        assert!(!table.skips_same(state("minecraft:stone"), Face::Up));
        assert!(
            Face::ALL
                .iter()
                .any(|&f| !table.face_full(state("minecraft:oak_stairs"), f))
        );
        assert_eq!(
            table.tint(state("minecraft:grass_block"), 0),
            Some(Tint::Grass)
        );
        assert_eq!(
            table.tint(state("minecraft:oak_leaves"), 0),
            Some(Tint::Foliage)
        );
        assert_eq!(table.tint(state("minecraft:water"), 0), Some(Tint::Water));
        assert_eq!(table.tint(state("minecraft:stone"), 0), None);
        // What movement asks, as the game caches it.
        let full = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        assert_eq!(table.physics(state("minecraft:stone")).boxes, full);
        assert_eq!(table.physics(state("minecraft:grass_block")).boxes, full);
        assert!(table.physics(state("minecraft:air")).boxes.is_empty());
        assert_eq!(
            table.physics(state("minecraft:stone_slab")).boxes,
            [[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]
        );
        assert_eq!(table.physics(state("minecraft:grass_block")).friction, 0.6);
        assert_eq!(table.physics(state("minecraft:ice")).friction, 0.98);
        assert_eq!(
            table.physics(state("minecraft:soul_sand")).speed_factor,
            0.4
        );
        assert_eq!(
            table.physics(state("minecraft:honey_block")).jump_factor,
            0.5
        );
        // A fence is a block wide at the player's feet and a block and a half tall.
        assert!(
            table
                .physics(state("minecraft:oak_fence"))
                .boxes
                .iter()
                .any(|b| b[4] == 1.5)
        );
        assert_eq!(
            table.layer(state("minecraft:stone")),
            lcer_core::block::Layer::Solid
        );
        assert_eq!(
            table.layer(state("minecraft:glass")),
            lcer_core::block::Layer::Translucent
        );
        assert_eq!(
            table.layer(state("minecraft:short_grass")),
            lcer_core::block::Layer::Cutout
        );
        let air = table.block_by_name("minecraft:air").unwrap();
        assert!(table.has_flag(table.default_state(air), lcer_core::block::flags::AIR));
    }
}
