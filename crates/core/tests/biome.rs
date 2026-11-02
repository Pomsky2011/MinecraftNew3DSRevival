use n3dsr_core::biome::*;
use n3dsr_core::nbt::{Compound, Tag};

fn table() -> BiomeTable {
    let biome = |name: &str| BiomeData {
        name: format!("minecraft:{name}"),
        temperature: 0.8,
        downfall: 0.4,
        frozen: false,
        grass_modifier: GrassModifier::None,
        water_color: 0x3f76e4,
        grass_color: None,
        foliage_color: None,
        dry_foliage_color: None,
    };
    BiomeTable::new(TableData {
        biomes: ["plains", "swamp", "desert", "taiga", "river"]
            .map(biome)
            .to_vec(),
    })
    .unwrap()
}

fn section(names: &[&str], data: Option<Vec<i64>>) -> Compound {
    let mut biomes = vec![(
        "palette".to_string(),
        Tag::List(
            8,
            names
                .iter()
                .map(|n| Tag::String(format!("minecraft:{n}")))
                .collect(),
        ),
    )];
    if let Some(d) = data {
        biomes.push(("data".into(), Tag::LongArray(d)));
    }
    Compound(vec![("biomes".into(), Tag::Compound(Compound(biomes)))])
}

#[test]
fn one_name_fills_the_section() {
    let t = table();
    let grid = decode_section(&section(&["swamp"], None), &t).unwrap();
    assert!(
        grid.iter()
            .all(|&b| b == t.by_name("minecraft:swamp").unwrap())
    );
}

#[test]
fn packed_indices_are_read_by_the_games_layout() {
    let t = table();
    // Three names: 2 bits each, 32 to a long, 2 longs. Entry 0 = index 1 (swamp), entry 1 =
    // index 2 (desert), entry 33 = index 2.
    let data = vec![0b10_01, 0b10 << 2];
    let grid = decode_section(&section(&["plains", "swamp", "desert"], Some(data)), &t).unwrap();
    assert_eq!(grid[0], t.by_name("minecraft:swamp").unwrap());
    assert_eq!(grid[1], t.by_name("minecraft:desert").unwrap());
    assert_eq!(grid[33], t.by_name("minecraft:desert").unwrap());
    assert_eq!(grid[2], t.by_name("minecraft:plains").unwrap());
    // Five names need 3 bits: 21 to a long, 4 longs.
    let five = ["plains", "swamp", "desert", "taiga", "river"];
    assert!(decode_section(&section(&five, Some(vec![0; 4])), &t).is_ok());
    assert!(decode_section(&section(&five, Some(vec![0; 3])), &t).is_err());
}

#[test]
fn bad_biomes_are_refused() {
    let t = table();
    assert!(decode_section(&section(&["plains", "nether_wastes"], Some(vec![0, 0])), &t).is_err());
    assert!(decode_section(&section(&["plains", "swamp"], None), &t).is_err());
    // Index 3 in a palette of 3 (2 bits can hold it).
    assert!(
        decode_section(
            &section(&["plains", "swamp", "desert"], Some(vec![0b11, 0])),
            &t
        )
        .is_err()
    );
    assert!(decode_section(&Compound::default(), &t).is_err());
}

#[test]
fn quarter_coordinates_index_the_grid() {
    assert_eq!(quart_index(0, 0, 0), 0);
    assert_eq!(quart_index(15, 0, 0), 3);
    assert_eq!(quart_index(0, 0, 15), 12);
    assert_eq!(quart_index(0, 15, 0), 48);
    assert_eq!(quart_index(5, 6, 9), 1 << 4 | 2 << 2 | 1);
}
