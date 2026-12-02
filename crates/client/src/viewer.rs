//! The model viewer: picks a block (one of its states, and a weighted choice or Java's own draw)
//! or an item from `models.bin` and turns its quads into vertices, a batch per run on one page.

use std::collections::HashMap;

use lcer_assets::entitymodel::{Draw, EntityModels};
use lcer_assets::model::{Condition, Direction};
use lcer_assets::modeldata::{
    BlockStateData, Choice, FIXED_ONE, ModelData, SpriteRef, variant_matches,
};
use lcer_core::random::{JavaRandom, position_seed};
use lcer_pose::model::Model;
use lcer_pose::state::State;
use lcer_pose::{PartPose, keyframe};

use crate::data::{self, Atlas, TextureSize};

/// A face lit fully by both sky and block light, as the light code `block * 16 + sky`.
pub const FULL_LIGHT: f32 = 255.0;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    /// Red, green, blue, and the light as `block * 16 + sky` (the viewer's are full, 255).
    pub colour: [f32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Blocks,
    Items,
    Entities,
    /// The sound test: nothing to draw.
    Sounds,
    /// A world from the SD card (`world.rs`), flown through.
    World,
}

/// What a batch draws from: the blocks or items atlas, another atlas (an index into
/// `Shown::atlases`; the batch's `page` is its page), or a standalone texture (an index into
/// `Shown::textures`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    Blocks,
    Items,
    Atlas(u16),
    Texture(u16),
}

/// A run of the selection's quads on one page of one atlas.
pub struct Batch {
    pub sheet: Sheet,
    pub page: usize,
    pub vertices: Vec<Vertex>,
}

/// What's shown, for the bottom screen.
pub struct Shown {
    pub name: String,
    pub detail: String,
    pub quads: usize,
    /// The first quad's atlas, page, sprite and where its frame sits on the page.
    pub first: Option<String>,
    /// The standalone textures `Sheet::Texture` batches draw from, as the game names them.
    pub textures: Vec<String>,
    /// The atlases `Sheet::Atlas` batches draw from, by name.
    pub atlases: Vec<String>,
}

/// A fixed plains-like green for tinted faces, until biomes give real tints.
const TINT: [f32; 3] = [
    0x91 as f32 / 255.0,
    0xBD as f32 / 255.0,
    0x59 as f32 / 255.0,
];

/// Java's directional face shading, for faces with `shade`.
fn shading(facing: Direction) -> f32 {
    match facing {
        Direction::Down => 0.5,
        Direction::Up => 1.0,
        Direction::North | Direction::South => 0.8,
        Direction::West | Direction::East => 0.6,
    }
}

pub fn count(data: &ModelData, entities: &EntityModels, mode: Mode) -> usize {
    match mode {
        Mode::Blocks => data.blockstates.len(),
        Mode::Items => data.items.len(),
        Mode::Entities => entities.states.len(),
        Mode::Sounds | Mode::World => 0,
    }
}

/// Where the viewer stands in a block's states and weighted choices.
#[derive(Clone, Copy, Default)]
pub struct Pick {
    pub state: usize,
    /// Every matched variant or part shows its choice at this index (wrapping)…
    pub choice: usize,
    /// …unless this is set: then each is drawn as Java draws it for a block here.
    pub at: Option<[i32; 3]>,
}

/// A value no multipart condition names, for "anything else".
const OTHER: &str = "(other)";

/// The values a multipart block's conditions name for each property, in order of mention, with
/// one more first for the rest: the other boolean when only one is named, else `OTHER`. Until
/// `core` lists real states, some combinations of these can't happen.
fn domains(block: &BlockStateData) -> Vec<(String, Vec<String>)> {
    fn gather(condition: &Condition, out: &mut Vec<(String, Vec<String>)>) {
        match condition {
            Condition::Properties(tests) => {
                for (property, terms) in tests {
                    let at = match out.iter().position(|(p, _)| p == property) {
                        Some(at) => at,
                        None => {
                            out.push((property.clone(), Vec::new()));
                            out.len() - 1
                        }
                    };
                    for (value, _) in terms {
                        if !out[at].1.contains(value) {
                            out[at].1.push(value.clone());
                        }
                    }
                }
            }
            Condition::And(terms) | Condition::Or(terms) => {
                terms.iter().for_each(|c| gather(c, out));
            }
        }
    }
    let mut out = Vec::new();
    for condition in block.multipart.iter().filter_map(|(when, _)| when.as_ref()) {
        gather(condition, &mut out);
    }
    for (_, values) in &mut out {
        let rest = match values.as_slice() {
            [only] if only == "true" => Some("false"),
            [only] if only == "false" => Some("true"),
            [a, b] if (a == "true" && b == "false") || (a == "false" && b == "true") => None,
            _ => Some(OTHER),
        };
        if let Some(rest) = rest {
            values.insert(0, rest.to_owned());
        }
    }
    out
}

/// How many states the viewer steps through: a variant block's keys, or every combination of a
/// multipart block's values.
fn state_count(block: &BlockStateData) -> usize {
    if !block.variants.is_empty() {
        block.variants.len()
    } else {
        domains(block)
            .iter()
            .fold(1usize, |n, (_, values)| n.saturating_mul(values.len()))
    }
}

/// State `index`'s properties.
fn state_at(block: &BlockStateData, index: usize) -> Vec<(String, String)> {
    if let Some((key, _)) = block.variants.get(index) {
        return key
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
    }
    let mut left = index;
    let mut out = Vec::new();
    for (property, values) in domains(block) {
        out.push((property, values[left % values.len()].clone()));
        left /= values.len();
    }
    out
}

/// The models a selection shows, and its description: a block's state (`pick`), each matched
/// variant or part at its chosen or drawn choice; an item's first model.
fn models(data: &ModelData, mode: Mode, index: usize, pick: Pick) -> (Shown, Vec<u32>) {
    let block = match mode {
        Mode::Blocks | Mode::Entities | Mode::Sounds | Mode::World => &data.blockstates[index],
        Mode::Items => {
            let item = &data.items[index];
            let shown = Shown {
                name: item.id.clone(),
                detail: item
                    .models
                    .first()
                    .map_or("(no model)".into(), |(m, _)| m.clone()),
                quads: 0,
                first: None,
                textures: Vec::new(),
                atlases: Vec::new(),
            };
            return (
                shown,
                item.models.first().map(|(_, i)| *i).into_iter().collect(),
            );
        }
    };
    let states = state_count(block).max(1);
    let properties = state_at(block, pick.state % states);
    let value = |name: &str| {
        properties
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };

    // What the state takes: its variant's choices, or each matching part's.
    let taken: Vec<&[Choice]> = match block
        .variants
        .iter()
        .find(|(key, _)| variant_matches(key, &value))
    {
        Some((_, choices)) => vec![choices.as_slice()],
        None => block
            .multipart
            .iter()
            .filter(|(when, _)| when.as_ref().is_none_or(|c| c.matches(&value)))
            .map(|(_, choices)| choices.as_slice())
            .collect(),
    };
    let models: Vec<u32> = match pick.at {
        Some([x, y, z]) => {
            let mut random = JavaRandom::new(0);
            random.set_seed(position_seed(x, y, z));
            block.models(&value, &mut random)
        }
        None => taken
            .iter()
            .map(|choices| choices[pick.choice % choices.len()].model)
            .collect(),
    };
    // Each taken list's shown choice, as index/count.
    let choices: Vec<String> = taken
        .iter()
        .zip(&models)
        .map(|(choices, model)| {
            let at = choices.iter().position(|c| c.model == *model).unwrap_or(0);
            format!("{}/{}", at + 1, choices.len())
        })
        .collect();

    let state = if properties.is_empty() {
        "(no properties)".to_owned()
    } else {
        properties
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let how = match pick.at {
        Some([x, y, z]) => format!("Java's pick at {x},{y},{z}"),
        None => "choice (B)".to_owned(),
    };
    let shown = Shown {
        name: block.id.clone(),
        detail: format!(
            "state {}/{states}: {state}\n{} part(s); {how}: {}",
            pick.state % states + 1,
            taken.len(),
            if choices.is_empty() {
                "-".to_owned()
            } else {
                choices.join(" ")
            }
        ),
        quads: 0,
        first: None,
        textures: Vec::new(),
        atlases: Vec::new(),
    };
    (shown, models)
}

/// The selection's batches at `ticks` into its animations.
pub fn build(
    data: &ModelData,
    blocks: &Atlas,
    items: &Atlas,
    mode: Mode,
    index: usize,
    pick: Pick,
    ticks: u32,
) -> (Shown, Vec<Batch>) {
    let (mut shown, model_indices) = models(data, mode, index, pick);
    let mut batches: Vec<Batch> = Vec::new();
    for model in model_indices {
        for quad in &data.models[model as usize].quads {
            shown.quads += 1;
            let (sheet, atlas, sprite): (Sheet, &Atlas, usize) = match quad.sprite {
                SpriteRef::Blocks(i) => (Sheet::Blocks, blocks, i as usize),
                SpriteRef::Items(i) => (Sheet::Items, items, i as usize),
                // The missing texture is each atlas's first sprite.
                SpriteRef::Missing => (Sheet::Blocks, blocks, 0),
            };
            let placement = &atlas.sprites[sprite];
            let (page_w, page_h) = atlas.sizes[placement.page];
            let [x, y] = placement.frame_at(ticks);
            if shown.first.is_none() {
                let atlas_name = if sheet == Sheet::Blocks {
                    "blocks"
                } else {
                    "items"
                };
                shown.first = Some(format!(
                    "{atlas_name}-{} #{sprite} {}\nat {x},{y} {}x{}",
                    placement.page, placement.id, placement.width, placement.height
                ));
            }
            let shade = if quad.shade() {
                shading(quad.facing())
            } else {
                1.0
            };
            let colour = if quad.tint >= 0 {
                TINT.map(|c| c * shade)
            } else {
                [shade; 3]
            };
            let corner = |i: usize| {
                let p = quad.positions[i].map(|c| c as f32 / FIXED_ONE - 0.5);
                let [u, v] = quad.uvs[i].map(|c| c as f32 / FIXED_ONE);
                // Sprite-local (v down) to the page's texture coordinates (v up).
                let pu = (x as f32 + u * placement.width as f32) / page_w as f32;
                let pv = 1.0 - (y as f32 + v * placement.height as f32) / page_h as f32;
                Vertex {
                    position: p,
                    uv: [pu, pv],
                    colour: [colour[0], colour[1], colour[2], FULL_LIGHT],
                }
            };
            // A new batch at each change of page, so quads draw in the model's order: an overlay
            // after the face it covers, as Java draws them.
            let batch = match batches.last_mut() {
                Some(last) if last.sheet == sheet && last.page == placement.page => last,
                _ => {
                    batches.push(Batch {
                        sheet,
                        page: placement.page,
                        vertices: Vec::new(),
                    });
                    batches.last_mut().unwrap()
                }
            };
            for i in [0, 1, 2, 0, 2, 3] {
                batch.vertices.push(corner(i));
            }
        }
    }
    (shown, batches)
}

/// Every atlas page, for the page view.
pub fn pages(blocks: &Atlas, items: &Atlas) -> Vec<(Sheet, usize)> {
    let blocks = (0..blocks.pages.len()).map(|p| (Sheet::Blocks, p));
    blocks
        .chain((0..items.pages.len()).map(|p| (Sheet::Items, p)))
        .collect()
}

/// One atlas page whole, as a flat 2×1 rectangle facing the camera (top of the image at the top).
pub fn page((sheet, page): (Sheet, usize)) -> (Shown, Vec<Batch>) {
    let name = if sheet == Sheet::Blocks {
        "blocks"
    } else {
        "items"
    };
    let corner = |x: f32, y: f32| Vertex {
        position: [x * 2.0 - 1.0, 0.5 - y, 0.0],
        uv: [x, 1.0 - y],
        colour: [1.0, 1.0, 1.0, FULL_LIGHT],
    };
    let [mut a, b, c, d] = [
        corner(0.0, 0.0),
        corner(0.0, 1.0),
        corner(1.0, 1.0),
        corner(1.0, 0.0),
    ];
    // The top-left corner red, from the geometry alone: tells a turned texture from a turned view.
    a.colour = [1.0, 0.0, 0.0, FULL_LIGHT];
    let shown = Shown {
        name: format!("page view: {name}-{page}"),
        detail: "red corner = geometry's top left".into(),
        quads: 1,
        first: None,
        textures: Vec::new(),
        atlases: Vec::new(),
    };
    (
        shown,
        vec![Batch {
            sheet,
            page,
            vertices: vec![a, b, c, a, c, d],
        }],
    )
}

/// A 4×4 matrix, column vectors, as the game's PoseStack composes them.
#[derive(Clone, Copy)]
struct Pose([[f32; 4]; 4]);

impl Pose {
    const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);

    fn mul(&self, other: &Self) -> Self {
        let mut out = [[0.0; 4]; 4];
        for (r, row) in out.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = (0..4).map(|k| self.0[r][k] * other.0[k][c]).sum();
            }
        }
        Self(out)
    }

    fn translate(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::IDENTITY;
        m.0[0][3] = x;
        m.0[1][3] = y;
        m.0[2][3] = z;
        m
    }

    fn scale(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::IDENTITY;
        m.0[0][0] = x;
        m.0[1][1] = y;
        m.0[2][2] = z;
        m
    }

    /// Rotation about Z, then Y, then X as the point sees it: Rz·Ry·Rx (JOML's `rotationZYX`).
    fn rotate_zyx(z: f32, y: f32, x: f32) -> Self {
        let (sz, cz) = z.sin_cos();
        let (sy, cy) = y.sin_cos();
        let (sx, cx) = x.sin_cos();
        let rz = Self([
            [cz, -sz, 0.0, 0.0],
            [sz, cz, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let ry = Self([
            [cy, 0.0, sy, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [-sy, 0.0, cy, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let rx = Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, cx, -sx, 0.0],
            [0.0, sx, cx, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        rz.mul(&ry).mul(&rx)
    }

    fn point(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let m = &self.0;
        [0, 1, 2].map(|r| m[r][0] * x + m[r][1] * y + m[r][2] * z + m[r][3])
    }

    fn direction(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let m = &self.0;
        [0, 1, 2].map(|r| m[r][0] * x + m[r][1] * y + m[r][2] * z)
    }
}

/// A part's pose as `ModelPart.translateAndRotate` applies it: position (in pixels), rotation, scale.
fn part_pose(part: &PartPose) -> Pose {
    let [x, y, z] = part.position;
    let [rx, ry, rz] = part.rotation;
    let [sx, sy, sz] = part.scale;
    Pose::translate(x / 16.0, y / 16.0, z / 16.0)
        .mul(&Pose::rotate_zyx(rz, ry, rx))
        .mul(&Pose::scale(sx, sy, sz))
}

/// Light from a face's turned normal, as blocks are shaded: top full, bottom half, sides between.
fn normal_shade([x, y, z]: [f32; 3]) -> f32 {
    let (ax, ay, az) = (x.abs(), y.abs(), z.abs());
    if ay >= ax && ay >= az {
        if y > 0.0 { 1.0 } else { 0.5 }
    } else if az >= ax {
        0.8
    } else {
        0.6
    }
}

/// An entity state's draws, each model's parts posed down the tree and the whole fitted to the
/// view: a living entity's renderer turns it to face us and flips it upright (`scale(-1, -1, 1)`,
/// then `translate(0, -1.501, 0)`), models being made upside down.
/// Draws `texture`, `size` in pixels, as the cape on every player state, as `CapeLayer` does. The
/// export's states have no cape: it's the account's, known only once it's fetched.
pub fn add_cape(
    models: &mut EntityModels,
    sizes: &mut HashMap<String, TextureSize>,
    texture: &str,
    (width, height): (u32, u32),
) -> Result<(), String> {
    let Some(layer) = models
        .layers
        .iter()
        .position(|l| l.id == "minecraft:player#cape")
    else {
        return Err("no cape layer".to_owned());
    };
    let (key, _) = data::texture_key(texture).ok_or("cape: not a texture path")?;
    sizes.insert(key, TextureSize { width, height });
    for state in &mut models.states {
        if state.entity == "minecraft:player" {
            state.draws.push(Draw {
                layer: layer as u32,
                part: 0,
                render_type: "entity_solid".to_owned(),
                texture: Some(texture.to_owned()),
                colour: 0xFFFFFFFF,
                atlas: None,
            });
        }
    }
    Ok(())
}

/// The animations an entity state's layers have, by index in `models.animations`.
pub fn animations_for(models: &EntityModels, index: usize) -> Vec<usize> {
    let layers: Vec<u32> = models.states[index].draws.iter().map(|d| d.layer).collect();
    (0..models.animations.len())
        .filter(|&a| {
            models.animations[a]
                .layers
                .iter()
                .any(|l| layers.contains(l))
        })
        .collect()
}

pub fn build_entity(
    models: &EntityModels,
    sizes: &HashMap<String, TextureSize>,
    atlases: &HashMap<String, Atlas>,
    index: usize,
    playing: Option<(usize, i64)>,
    looking: &State,
) -> (Shown, Vec<Batch>) {
    let state = &models.states[index];
    let mut shown = Shown {
        name: state.entity.clone(),
        detail: String::new(),
        quads: 0,
        first: None,
        textures: Vec::new(),
        atlases: Vec::new(),
    };
    let entity = Pose::rotate_zyx(0.0, std::f32::consts::PI, 0.0)
        .mul(&Pose::scale(-1.0, -1.0, 1.0))
        .mul(&Pose::translate(0.0, -1.501, 0.0));
    let mut detail = vec![state.state.clone()];
    if let Some((animation, _)) = playing {
        detail.push(format!("playing {}", models.animations[animation].label));
    }
    let mut batches: Vec<Batch> = Vec::new();
    for draw in &state.draws {
        let layer = &models.layers[draw.layer as usize];
        detail.push(format!(
            "{} {}",
            layer.id.trim_start_matches("minecraft:"),
            draw.render_type
        ));
        let Some(texture) = &draw.texture else {
            continue;
        };
        // Where the texture is, and how its 0–1 UVs land on the page: an offset and a scale.
        let slot_of = |list: &mut Vec<String>, name: &str| match list.iter().position(|t| t == name)
        {
            Some(slot) => slot as u16,
            None => {
                list.push(name.to_owned());
                (list.len() - 1) as u16
            }
        };
        let target = match &draw.atlas {
            Some(sprite) => atlases.get(&sprite.atlas).and_then(|atlas| {
                let placement = atlas.sprites.get(sprite.sprite as usize)?;
                let (w, h) = atlas.sizes[placement.page];
                let [x, y] = placement.frame_at(0);
                let sheet = Sheet::Atlas(slot_of(&mut shown.atlases, &sprite.atlas));
                Some((
                    sheet,
                    placement.page,
                    [x as f32 / w as f32, y as f32 / h as f32],
                    [
                        placement.width as f32 / w as f32,
                        placement.height as f32 / h as f32,
                    ],
                ))
            }),
            None => data::texture_key(texture)
                .and_then(|(key, _)| sizes.get(&key).copied())
                .map(|size| {
                    // Pages are padded to powers of two (from 8) around the texture.
                    let page = |n: u32| n.max(8).next_power_of_two() as f32;
                    let sheet = Sheet::Texture(slot_of(&mut shown.textures, texture));
                    (
                        sheet,
                        0,
                        [0.0, 0.0],
                        [
                            size.width as f32 / page(size.width),
                            size.height as f32 / page(size.height),
                        ],
                    )
                }),
        };
        let Some((sheet, page, [off_u, off_v], [scale_u, scale_v])) = target else {
            detail.push(format!("  no texture {texture}"));
            continue;
        };
        let [a, r, g, b] = draw.colour.to_be_bytes().map(|c| c as f32 / 255.0);
        let _ = a;

        // The parts' poses: as the model's own code poses them for the walk and look (or as
        // baked, for a family not done yet), plus the animation playing on this layer, if any.
        let mut rest = match Model::for_layer(models, draw.layer as usize) {
            Some(model) => model.pose(models, looking),
            None => lcer_pose::rest(layer),
        };
        if let Some((animation, millis)) = playing {
            let animation = &models.animations[animation];
            if animation.layers.contains(&draw.layer) {
                keyframe::apply(animation, layer, millis, 1.0, &mut rest);
            }
        }
        // The drawn part and everything under it, each posed by its ancestors' poses.
        let mut poses: Vec<Option<Pose>> = vec![None; layer.parts.len()];
        let start = draw.part as usize;
        for (i, part) in layer.parts.iter().enumerate() {
            let parent = if i == start {
                Some(entity)
            } else {
                part.parent.and_then(|p| poses[p as usize])
            };
            let (Some(parent), true) = (parent, rest[i].visible) else {
                continue;
            };
            if i < start {
                continue;
            }
            let pose = parent.mul(&part_pose(&rest[i]));
            poses[i] = Some(pose);
            // Its own cubes skipped, the parts under it still drawn (an armadillo in its shell).
            if rest[i].skip_draw {
                continue;
            }
            let batch = match batches.last_mut() {
                Some(last) if last.sheet == sheet && last.page == page => last,
                _ => {
                    batches.push(Batch {
                        sheet,
                        page,
                        vertices: Vec::new(),
                    });
                    batches.last_mut().unwrap()
                }
            };
            for face in &part.faces {
                shown.quads += 1;
                let shade = normal_shade(pose.direction(face.normal));
                let colour = [r * shade, g * shade, b * shade];
                let corner = |v: &[f32; 5]| Vertex {
                    position: pose.point([v[0] / 16.0, v[1] / 16.0, v[2] / 16.0]),
                    uv: [off_u + v[3] * scale_u, 1.0 - (off_v + v[4] * scale_v)],
                    colour: [colour[0], colour[1], colour[2], FULL_LIGHT],
                };
                for i in [0, 1, 2, 0, 2, 3] {
                    batch.vertices.push(corner(&face.vertices[i]));
                }
            }
        }
    }
    if state.draws.is_empty() {
        detail.push("no entity model".to_owned());
    }
    for other in &state.others {
        detail.push(format!("also draws {other}"));
    }
    fit(&mut batches);
    shown.detail = detail.join("\n");
    (shown, batches)
}

/// Centres the vertices on the origin and scales them so the largest side is 1.2 (a block is 1).
fn fit(batches: &mut [Batch]) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in batches.iter().flat_map(|b| &b.vertices) {
        for k in 0..3 {
            lo[k] = lo[k].min(v.position[k]);
            hi[k] = hi[k].max(v.position[k]);
        }
    }
    if lo[0] > hi[0] {
        return;
    }
    let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let side = (0..3)
        .map(|k| hi[k] - lo[k])
        .fold(0.0f32, f32::max)
        .max(1e-3);
    let scale = 1.2 / side;
    for v in batches.iter_mut().flat_map(|b| &mut b.vertices) {
        v.position = [0, 1, 2].map(|k| (v.position[k] - centre[k]) * scale);
    }
}
