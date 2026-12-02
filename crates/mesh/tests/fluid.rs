//! Water and lava meshed over a tiny table: which faces there are, how high the corners stand, and
//! which sprite and colour each gets.

use std::collections::HashMap;

use lcer_assets::modeldata::{ModelData, SpriteRef};
use lcer_assets::statemodels::{FORMAT, Shape, StateModels};
use lcer_core::biome::{
    BiomeData, BiomeId, BiomeTable, GrassModifier, TableData as BiomeTableData,
};
use lcer_core::block::*;
use lcer_mesh::{Assets, Colormaps, FluidSprites, Quad, SectionMesh, World, mesh_section};

const AIR: StateId = StateId(0);
const STONE: StateId = StateId(1);
const GLASS: StateId = StateId(2);
/// Water at `level` is state `WATER + level`, lava `LAVA + level`.
const WATER: u16 = 3;
const LAVA: u16 = 19;

const STILL: SpriteRef = SpriteRef::Blocks(100);
const FLOW: SpriteRef = SpriteRef::Blocks(101);
const OVERLAY: SpriteRef = SpriteRef::Blocks(102);
const LAVA_STILL: SpriteRef = SpriteRef::Blocks(103);

fn water(level: u16) -> StateId {
    StateId(WATER + level)
}

fn lava(level: u16) -> StateId {
    StateId(LAVA + level)
}

fn blocks() -> BlockTable {
    let state = |flags, face_full, skips_same, layer| StateData {
        java_id: 0,
        light: 0,
        light_block: 0,
        flags,
        face_full,
        skips_same,
        layer,
        phys: 0,
    };
    let mut states = vec![
        state(flags::AIR, 0, 0, Layer::Solid),
        state(flags::OCCLUDES | flags::SOLID, 63, 0, Layer::Solid),
        state(flags::SOLID, 0, 63, Layer::Translucent),
    ];
    states.extend((0..16).map(|_| state(flags::HAS_FLUID, 0, 0, Layer::Translucent)));
    states.extend((0..16).map(|_| state(flags::HAS_FLUID, 0, 0, Layer::Solid)));
    for (i, s) in states.iter_mut().enumerate() {
        s.java_id = i as u32;
    }
    let plain = |name: &str| BlockData {
        name: format!("minecraft:{name}"),
        properties: vec![],
        default: 0,
    };
    let fluid = |name: &str| BlockData {
        properties: vec![PropertyData {
            name: "level".into(),
            values: (0..16).map(|i| i.to_string()).collect(),
        }],
        ..plain(name)
    };
    BlockTable::new(TableData {
        blocks: vec![
            plain("air"),
            plain("stone"),
            plain("glass"),
            fluid("water"),
            fluid("lava"),
        ],
        states,
        tints: vec![],
        physics: vec![],
    })
    .unwrap()
}

fn biomes() -> BiomeTable {
    BiomeTable::new(BiomeTableData {
        biomes: vec![BiomeData {
            name: "minecraft:plains".into(),
            temperature: 0.8,
            downfall: 0.4,
            frozen: false,
            grass_modifier: GrassModifier::None,
            water_color: 0x3f76e4,
            grass_color: None,
            foliage_color: None,
            dry_foliage_color: None,
        }],
    })
    .unwrap()
}

struct Grid(HashMap<(i32, i32, i32), StateId>);

impl Grid {
    fn new(placed: &[((i32, i32, i32), StateId)]) -> Self {
        Self(placed.iter().copied().collect())
    }
}

impl World for Grid {
    fn state(&self, x: i32, y: i32, z: i32) -> StateId {
        self.0.get(&(x, y, z)).copied().unwrap_or(AIR)
    }
    fn light(&self, _: i32, _: i32, _: i32) -> (u8, u8) {
        (15, 0)
    }
    fn biome(&self, _: i32, _: i32, _: i32) -> BiomeId {
        BiomeId(0)
    }
}

fn mesh(world: &Grid) -> SectionMesh {
    let (blocks, biomes) = (blocks(), biomes());
    let models = ModelData::default();
    let states = StateModels {
        format: FORMAT,
        states: vec![0; blocks.state_count()],
        shapes: vec![Shape::default()],
        particles: Vec::new(),
    };
    let maps = Colormaps::new(vec![0; 196608], vec![0; 196608], vec![0; 196608]).unwrap();
    let assets = Assets {
        blocks: &blocks,
        models: &models,
        states: &states,
        biomes: &biomes,
        colormaps: &maps,
        blend_radius: 1,
        leaf_depth: 0.0,
        overlay_lift: 0.0,
        block_entities: None,
        fluid_sprites: Some(FluidSprites {
            water_still: STILL,
            water_flow: FLOW,
            water_overlay: OVERLAY,
            lava_still: LAVA_STILL,
            lava_flow: SpriteRef::Blocks(104),
        }),
    };
    mesh_section(world, &assets, 0, 0, 0)
}

/// The flat quads in the upper half of their block (a surface and its back, not the bottom).
fn tops(quads: &[Quad]) -> Vec<&Quad> {
    quads
        .iter()
        .filter(|q| q.positions[0][1].fract() > 0.5)
        .filter(|q| q.sprite == STILL || q.sprite == FLOW)
        .filter(|q| {
            let y = q.positions[0][1];
            q.positions.iter().all(|p| (p[1] - y).abs() < 1e-6)
        })
        .collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn a_lone_source_has_a_top_seen_both_ways_a_bottom_and_two_quads_a_side() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0))]));
    // Top and its back (2), bottom (1), four sides seen from both sides (8).
    assert_eq!(m.translucent.len(), 11);
    assert!(m.solid.is_empty());
}

#[test]
fn a_lone_source_slopes_to_its_empty_sides_as_the_games_average_has_it() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0))]));
    let top = tops(&m.translucent);
    assert_eq!(top.len(), 2);
    // Each corner: the source's 8/9 weighted ten, and two empty neighbours at 0 weighted one.
    let expected = 3.0 + (8.0 / 9.0 * 10.0) / 12.0 - 0.001;
    assert!(
        top[0].positions.iter().all(|p| close(p[1], expected)),
        "{:?}, expected {expected}",
        top[0].positions
    );
}

#[test]
fn a_source_with_water_all_round_stands_level_at_eight_ninths_less_a_hair() {
    let pool: Vec<_> = (2..=4)
        .flat_map(|x| (2..=4).map(move |z| ((x, 3, z), water(0))))
        .collect();
    let m = mesh(&Grid::new(&pool));
    let middle = tops(&m.translucent)
        .into_iter()
        .find(|q| {
            q.positions
                .iter()
                .all(|p| (3.0..=4.0).contains(&p[0]) && (3.0..=4.0).contains(&p[2]))
        })
        .unwrap();
    let expected = 3.0 + 8.0 / 9.0 - 0.001;
    assert!(
        middle.positions.iter().all(|p| close(p[1], expected)),
        "{:?}, expected {expected}",
        middle.positions
    );
}

#[test]
fn stone_under_water_hides_its_bottom() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0)), ((3, 2, 3), STONE)]));
    assert_eq!(m.translucent.len(), 10);
}

#[test]
fn water_beside_water_hides_the_faces_between() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0)), ((4, 3, 3), water(0))]));
    // Each: top 2, bottom 1, three sides x 2.
    assert_eq!(m.translucent.len(), 18);
}

#[test]
fn water_over_water_is_a_whole_block_with_no_face_between() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0)), ((3, 4, 3), water(0))]));
    // Lower: bottom 1 and four sides x 2; upper: top 2 and four sides x 2.
    assert_eq!(m.translucent.len(), 9 + 10);
    // The lower block's sides reach the top of the block.
    let tallest = m
        .translucent
        .iter()
        .flat_map(|q| q.positions)
        .filter(|p| p[1] > 3.9 && p[1] < 4.1 && p[0] > 2.0)
        .count();
    assert!(tallest > 0);
}

#[test]
fn flowing_water_slopes_and_turns_the_flow_texture() {
    // A shallow flow with a source beside it: it runs away from the source.
    let m = mesh(&Grid::new(&[((3, 3, 3), water(7)), ((4, 3, 3), water(0))]));
    let flow = m
        .translucent
        .iter()
        .filter(|q| q.sprite == FLOW)
        .any(|q| q.positions.iter().all(|p| p[0] < 4.0 && p[1] < 3.2));
    assert!(flow, "a flow sprite quad at the flow's own height");
    // The still sprite's corners are 0 and 1; a turned one isn't.
    let top = m
        .translucent
        .iter()
        .find(|q| q.sprite == FLOW && q.positions.iter().all(|p| p[1] < 3.2 && p[0] < 4.0))
        .unwrap();
    assert!(top.uvs.iter().any(|uv| uv[0] != 0 && uv[0] != 4096));
}

#[test]
fn water_is_tinted_by_the_biome_and_shaded_by_its_direction() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0))]));
    let top = tops(&m.translucent)[0];
    assert_eq!(top.colour, [0x3f, 0x76, 0xe4]);
    let north = m
        .translucent
        .iter()
        .find(|q| q.positions.iter().all(|p| close(p[2], 3.001)))
        .unwrap();
    // 0.8 for the north side.
    assert_eq!(
        north.colour,
        [0x3f_u8, 0x76, 0xe4].map(|c| (f32::from(c) * 0.8).round() as u8)
    );
}

#[test]
fn water_beside_glass_gets_the_flat_overlay_in_place_of_a_side() {
    let m = mesh(&Grid::new(&[((3, 3, 3), water(0)), ((4, 3, 3), GLASS)]));
    let overlays: Vec<_> = m
        .translucent
        .iter()
        .filter(|q| q.sprite == OVERLAY)
        .collect();
    assert_eq!(overlays.len(), 1);
    assert!(overlays[0].positions.iter().all(|p| close(p[0], 3.999)));
}

#[test]
fn lava_is_drawn_in_the_solid_pass_untinted() {
    let m = mesh(&Grid::new(&[((3, 3, 3), lava(0))]));
    assert!(m.translucent.is_empty());
    let top = m.solid.iter().find(|q| q.sprite == LAVA_STILL).unwrap();
    assert_eq!(top.colour, [255, 255, 255]);
}
