use std::collections::HashMap;

use lcer_assets::model::Direction;
use lcer_assets::modeldata::{BakedModel, Choice, ModelData, PackedQuad, SpriteRef};
use lcer_assets::statemodels::{FORMAT, Shape, StateModels};
use lcer_core::biome::{
    BiomeData, BiomeId, BiomeTable, GrassModifier, TableData as BiomeTableData,
};
use lcer_core::block::*;
use lcer_mesh::{Assets, Colormaps, World, mesh_section};

const LEAF_DEPTH: f32 = 0.0;
const OVERLAY_LIFT: f32 = 0.0;
const AIR: StateId = StateId(0);
const STONE: StateId = StateId(1);
const GLASS: StateId = StateId(2);
const GRASS: StateId = StateId(3);
const LEAVES: StateId = StateId(4);

fn blocks() -> BlockTable {
    let attrs = [
        // flags, face_full, skips_same, layer
        (flags::AIR, 0, 0, Layer::Solid),
        (flags::OCCLUDES, 63, 0, Layer::Solid),
        (0, 0, 63, Layer::Translucent),
        (flags::OCCLUDES, 63, 0, Layer::Cutout),
        // Leaves: solid layer, nothing hidden by them.
        (0, 0, 0, Layer::Solid),
    ];
    BlockTable::new(TableData {
        blocks: ["air", "stone", "glass", "grass", "oak_leaves"]
            .map(|n| BlockData {
                name: format!("minecraft:{n}"),
                properties: vec![],
                default: 0,
            })
            .to_vec(),
        states: attrs
            .iter()
            .enumerate()
            .map(|(i, &(flags, face_full, skips_same, layer))| StateData {
                java_id: i as u32,
                light: 0,
                light_block: 0,
                flags,
                face_full,
                skips_same,
                layer,
                phys: 0,
            })
            .collect(),
        tints: vec![TintData {
            state: 3,
            mask: 1,
            tint: Tint::Grass,
        }],
        physics: vec![],
    })
    .unwrap()
}

/// One model: a full cube of six quads, each culled by its own side, shaded, the top tinted.
fn cube_models() -> ModelData {
    let one = 4096i16;
    let quads = Direction::ALL
        .iter()
        .map(|&d| {
            // The corners don't matter to these tests except that they sit in the block.
            PackedQuad {
                positions: [[0, 0, 0], [one, 0, 0], [one, one, 0], [0, one, 0]],
                uvs: [[0, 0], [one, 0], [one, one], [0, one]],
                sprite: SpriteRef::Blocks(d as u16),
                tint: if d == Direction::Up { 0 } else { -1 },
                flags: d as u16 | (d as u16) << 3 | 1 << 6,
            }
        })
        .collect();
    ModelData {
        format: 1,
        models: vec![BakedModel {
            particle: SpriteRef::Missing,
            gui: None,
            first_person: None,
            gui_light_front: false,
            ambient_occlusion: true,
            quads,
        }],
        ..Default::default()
    }
}

fn states() -> StateModels {
    let cube = Shape {
        multipart: false,
        parts: vec![vec![Choice {
            model: 0,
            weight: 1,
        }]],
    };
    StateModels {
        format: FORMAT,
        states: vec![0, 1, 1, 1, 1],
        shapes: vec![Shape::default(), cube],
        particles: Vec::new(),
    }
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
            grass_color: Some(0x40_80_20),
            foliage_color: None,
            dry_foliage_color: None,
        }],
    })
    .unwrap()
}

struct Grid {
    blocks: HashMap<(i32, i32, i32), StateId>,
    lights: HashMap<(i32, i32, i32), (u8, u8)>,
}

impl Grid {
    fn new(placed: &[((i32, i32, i32), StateId)]) -> Self {
        Self {
            blocks: placed.iter().copied().collect(),
            lights: HashMap::new(),
        }
    }
}

impl World for Grid {
    fn state(&self, x: i32, y: i32, z: i32) -> StateId {
        self.blocks.get(&(x, y, z)).copied().unwrap_or(AIR)
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.lights.get(&(x, y, z)).copied().unwrap_or((15, 0))
    }
    fn biome(&self, _: i32, _: i32, _: i32) -> BiomeId {
        BiomeId(0)
    }
}

fn mesh(world: &Grid) -> lcer_mesh::SectionMesh {
    let (blocks, models, states, biomes) = (blocks(), cube_models(), states(), biomes());
    let maps = Colormaps::new(vec![0; 196608], vec![0; 196608], vec![0; 196608]).unwrap();
    let assets = Assets {
        blocks: &blocks,
        models: &models,
        states: &states,
        biomes: &biomes,
        colormaps: &maps,
        blend_radius: 1,
        leaf_depth: LEAF_DEPTH,
        overlay_lift: OVERLAY_LIFT,
        block_entities: None,
        fluid_sprites: None,
    };
    mesh_section(world, &assets, 0, 0, 0)
}

#[test]
fn a_lone_block_has_six_faces_and_air_none() {
    let m = mesh(&Grid::new(&[((3, 3, 3), STONE)]));
    assert_eq!(m.solid.len(), 6);
    assert!(m.cutout.is_empty() && m.translucent.is_empty());
    assert!(mesh(&Grid::new(&[])).is_empty());
}

#[test]
fn touching_blocks_hide_the_faces_between() {
    let m = mesh(&Grid::new(&[((3, 3, 3), STONE), ((4, 3, 3), STONE)]));
    assert_eq!(m.solid.len(), 10);
    // Along a full row of four: 4 x 4 sides + 2 ends = 18.
    let row: Vec<_> = (0..4).map(|i| ((i, 5, 5), STONE)).collect();
    assert_eq!(mesh(&Grid::new(&row)).solid.len(), 18);
}

#[test]
fn glass_neither_hides_stone_nor_itself_but_stone_hides_glass() {
    // Stone beside glass: stone keeps its face (glass doesn't occlude); glass loses its (stone does).
    let m = mesh(&Grid::new(&[((3, 3, 3), STONE), ((4, 3, 3), GLASS)]));
    assert_eq!((m.solid.len(), m.translucent.len()), (6, 5));
    // Glass against glass: both lose the shared face.
    let m = mesh(&Grid::new(&[((3, 3, 3), GLASS), ((4, 3, 3), GLASS)]));
    assert_eq!(m.translucent.len(), 10);
}

#[test]
fn shading_follows_the_direction_and_the_top_takes_the_biome_tint() {
    let m = mesh(&Grid::new(&[((3, 3, 3), GRASS)]));
    assert_eq!(m.cutout.len(), 6);
    let by_sprite = |s: u16| {
        m.cutout
            .iter()
            .find(|q| q.sprite == SpriteRef::Blocks(s))
            .unwrap()
    };
    // Up: tinted 0x408020, shade 1.0. Down: untinted white at 0.5. North: 0.8. East: 0.6.
    assert_eq!(by_sprite(Direction::Up as u16).colour, [0x40, 0x80, 0x20]);
    assert_eq!(by_sprite(Direction::Down as u16).colour, [128, 128, 128]);
    assert_eq!(by_sprite(Direction::North as u16).colour, [204, 204, 204]);
    assert_eq!(by_sprite(Direction::East as u16).colour, [153, 153, 153]);
}

#[test]
fn a_face_is_lit_by_the_block_in_front_of_it() {
    let mut world = Grid::new(&[((3, 3, 3), STONE)]);
    world.lights.insert((3, 4, 3), (9, 4));
    world.lights.insert((3, 2, 3), (2, 11));
    let m = mesh(&world);
    let by_sprite = |s: u16| {
        m.solid
            .iter()
            .find(|q| q.sprite == SpriteRef::Blocks(s))
            .unwrap()
    };
    assert_eq!(
        (
            by_sprite(Direction::Up as u16).sky,
            by_sprite(Direction::Up as u16).block
        ),
        (9, 4)
    );
    assert_eq!(
        (
            by_sprite(Direction::Down as u16).sky,
            by_sprite(Direction::Down as u16).block
        ),
        (2, 11)
    );
}

#[test]
fn positions_are_in_blocks_from_the_sections_corner() {
    let m = mesh(&Grid::new(&[((5, 6, 7), STONE)]));
    let xs: Vec<f32> = m
        .solid
        .iter()
        .flat_map(|q| q.positions.iter().map(|p| p[0]))
        .collect();
    assert!(xs.iter().all(|&x| (5.0..=6.0).contains(&x)));
    assert!(
        m.solid
            .iter()
            .flat_map(|q| q.positions)
            .all(|p| (7.0..=8.0).contains(&p[2]))
    );
}

#[test]
fn leaves_beside_leaves_lose_the_faces_between_but_not_beside_other_blocks() {
    let m = mesh(&Grid::new(&[((3, 3, 3), LEAVES), ((4, 3, 3), LEAVES)]));
    assert_eq!(m.solid.len(), 10);
    // Beside glass (which hides nothing of them) a leaf keeps its face.
    let m = mesh(&Grid::new(&[((3, 3, 3), LEAVES), ((4, 3, 3), GLASS)]));
    assert_eq!(m.solid.len(), 6);
}

#[test]
fn the_leaf_depth_trick_adds_a_darker_copy_inside_each_exposed_face_but_the_bottom() {
    let (blocks, models, states, biomes) = (blocks(), cube_models(), states(), biomes());
    let maps = Colormaps::new(vec![0; 196608], vec![0; 196608], vec![0; 196608]).unwrap();
    let assets = Assets {
        blocks: &blocks,
        models: &models,
        states: &states,
        biomes: &biomes,
        colormaps: &maps,
        blend_radius: 1,
        leaf_depth: 0.4,
        overlay_lift: OVERLAY_LIFT,
        block_entities: None,
        fluid_sprites: None,
    };
    let world = Grid::new(&[((3, 3, 3), LEAVES)]);
    let m = mesh_section(&world, &assets, 0, 0, 0);
    // Six faces and five copies (none for the bottom).
    assert_eq!(m.solid.len(), 11);
    let max_x = |q: &lcer_mesh::Quad| q.positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    // The east face is at x = 4; its copy 0.4 inside, darker.
    let east: Vec<_> = m
        .solid
        .iter()
        .filter(|q| q.sprite == SpriteRef::Blocks(Direction::East as u16))
        .collect();
    assert_eq!(east.len(), 2);
    assert!(
        east.iter()
            .any(|q| (max_x(q) - 3.6).abs() < 1e-4 && q.colour[0] < 160)
    );
    assert!(east.iter().any(|q| (max_x(q) - 4.0).abs() < 1e-4));
    // Leaves beside other leaves still lose the faces between, and their copies.
    let two = Grid::new(&[((3, 3, 3), LEAVES), ((4, 3, 3), LEAVES)]);
    assert_eq!(mesh_section(&two, &assets, 0, 0, 0).solid.len(), 10 + 8);
}

#[test]
fn a_quad_lying_on_an_earlier_one_of_its_model_is_an_overlay() {
    // One model: a base quad and, on the same plane, an overlay; both culled by their side.
    let one = 4096i16;
    let quad = |sprite: u16, tint: i8| PackedQuad {
        positions: [[0, 0, 0], [one, 0, 0], [one, one, 0], [0, one, 0]],
        uvs: [[0, 0], [one, 0], [one, one], [0, one]],
        sprite: SpriteRef::Blocks(sprite),
        tint,
        flags: Direction::North as u16 | (Direction::North as u16) << 3 | 1 << 6,
    };
    let models = ModelData {
        format: 1,
        models: vec![BakedModel {
            particle: SpriteRef::Missing,
            gui: None,
            first_person: None,
            gui_light_front: false,
            ambient_occlusion: true,
            quads: vec![quad(1, -1), quad(2, 0)],
        }],
        ..Default::default()
    };
    let cube = Shape {
        multipart: false,
        parts: vec![vec![Choice {
            model: 0,
            weight: 1,
        }]],
    };
    let states = StateModels {
        format: FORMAT,
        states: vec![0, 1, 1, 1, 1],
        shapes: vec![Shape::default(), cube],
        particles: Vec::new(),
    };
    let (blocks, biomes) = (blocks(), biomes());
    let maps = Colormaps::new(vec![0; 196608], vec![0; 196608], vec![0; 196608]).unwrap();
    let assets = Assets {
        blocks: &blocks,
        models: &models,
        states: &states,
        biomes: &biomes,
        colormaps: &maps,
        blend_radius: 1,
        leaf_depth: 0.0,
        overlay_lift: 0.01,
        block_entities: None,
        fluid_sprites: None,
    };
    let m = mesh_section(&Grid::new(&[((3, 3, 3), STONE)]), &assets, 0, 0, 0);
    assert_eq!(m.solid.len(), 2);
    let overlay = |sprite: u16| {
        m.solid
            .iter()
            .find(|q| q.sprite == SpriteRef::Blocks(sprite))
            .unwrap()
            .overlay
    };
    assert!(!overlay(1));
    assert!(overlay(2));
    // The overlay is lifted off the base's plane along the face's normal (north is -z).
    let z = |sprite: u16| {
        m.solid
            .iter()
            .find(|q| q.sprite == SpriteRef::Blocks(sprite))
            .unwrap()
            .positions[0][2]
    };
    assert!((z(1) - 3.0).abs() < 1e-6);
    assert!((z(2) - 2.99).abs() < 1e-5);
}

#[test]
fn a_block_entity_is_meshed_at_its_block_lit_by_its_own_light() {
    use lcer_assets::blockentity::{Cut, Shape as EntityShape, Table, TableQuad, TextureRef};
    // Glass (state 2) given a block entity of one upward face, halfway up.
    let quad = TableQuad {
        positions: [
            [0.0, 0.5, 0.0],
            [0.0, 0.5, 1.0],
            [1.0, 0.5, 1.0],
            [1.0, 0.5, 0.0],
        ],
        uvs: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
        normal: [0.0, 1.0, 0.0],
        texture: TextureRef::Own(0),
        colour: 0xFF80_4020,
        cut: Cut::Cutout,
    };
    let table = Table {
        states: vec![0, 0, 1, 0, 0],
        shapes: vec![EntityShape {
            quads: vec![quad],
            texts: Vec::new(),
            sign_box: None,
        }],
        ..Table::default()
    };
    let (blocks, models, states, biomes) = (blocks(), cube_models(), states(), biomes());
    let maps = Colormaps::new(vec![0; 196608], vec![0; 196608], vec![0; 196608]).unwrap();
    let assets = Assets {
        blocks: &blocks,
        models: &models,
        states: &states,
        biomes: &biomes,
        colormaps: &maps,
        blend_radius: 1,
        leaf_depth: LEAF_DEPTH,
        overlay_lift: OVERLAY_LIFT,
        block_entities: Some(&table),
        fluid_sprites: None,
    };
    let mut world = Grid::new(&[((3, 4, 5), GLASS)]);
    world.lights.insert((3, 4, 5), (7, 2));
    let m = mesh_section(&world, &assets, 0, 0, 0);
    assert_eq!(m.entities.len(), 1);
    let e = m.entities[0];
    assert_eq!(e.positions[0], [3.0, 4.5, 5.0]);
    assert_eq!((e.sky, e.block, e.cut), (7, 2, Cut::Cutout));
    // Facing up: both of the level's lights fall on it, full brightness; the tint as it is.
    assert_eq!(e.colour, [0x80, 0x40, 0x20, 0xFF]);
    // The glass's own faces are still there.
    assert_eq!(m.translucent.len(), 6);
}
