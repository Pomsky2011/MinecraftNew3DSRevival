//! Block entities (chests, signs, beds, banners, heads…) as the game draws them (DESIGN.md §3.8).
//! What each block state's renderer submits is recorded by running the game's own renderers (the
//! mod's `BlockEntityRenders`, run by `lcer-build`): each model or part with the pose it's drawn
//! at, its texture and colour, the parts its `setupAnim` moved or hid, and where sign text goes.
//! This reads that record and bakes a draw into the vertices the game makes of it, walking the
//! model's parts as `ModelPart.render` walks them, with JOML's arithmetic (`crate::joml`).

use std::collections::HashMap;

use lcer_core::block::{BlockTable, StateId};
use serde::{Deserialize, Serialize};

use crate::entitymodel::Layer;
use crate::joml::{Mat3, Mat4, Quat, Vec3, normalize};

/// What the helper recorded.
#[derive(Debug, Default)]
pub struct Recording {
    /// Each block entity type's renderer and the layers it bakes.
    pub renderers: Vec<(String, Vec<String>)>,
    pub states: Vec<StateDraws>,
    /// `<what> <why>` for each state or renderer the game couldn't be asked about.
    pub failed: Vec<String>,
    pub dyes: Vec<Dye>,
}

/// A dye's colours (`DyeColor`): sign text's, and the tint of what is dyed with it (banner
/// patterns), ARGB.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dye {
    pub name: String,
    pub text: u32,
    pub texture: u32,
}

/// One block state's draws, in the order its renderer submits them.
#[derive(Debug)]
pub struct StateDraws {
    /// As its blockstate file names it: `minecraft:chest[facing=north,type=single,waterlogged=false]`.
    pub state: String,
    /// A sign's text box: how wide a line may be and how far apart lines are, in text pixels.
    pub sign_box: Option<[u16; 2]>,
    pub draws: Vec<Draw>,
}

#[derive(Debug)]
pub enum Draw {
    Model(ModelDraw),
    Text(TextDraw),
    /// Something that isn't a model or text (an item, a block, custom geometry), as the helper
    /// names it.
    Other(String),
}

/// A model, or one part of it with what's under it, drawn at a pose.
#[derive(Debug)]
pub struct ModelDraw {
    pub layer: String,
    /// The part drawn (`/neck`), or empty for the whole model.
    pub part: String,
    pub render_type: String,
    /// The render type's texture: an atlas, or a texture of its own (skulls).
    pub texture: String,
    /// The atlas and sprite the UVs are mapped into, if any.
    pub sprite: Option<(String, String)>,
    /// ARGB, `0xffffffff` untinted.
    pub colour: u32,
    pub pose: Pose,
    /// Parts of the model posed or shown otherwise than as baked.
    pub overrides: Vec<Override>,
    /// The game's own vertices for it, when the helper was asked for them (parity tests):
    /// position, u, v, normal.
    pub vertices: Vec<[f32; 8]>,
}

/// A line of sign text: where it starts in the text's own pixels, and the pose.
#[derive(Debug)]
pub struct TextDraw {
    pub x: f32,
    pub y: f32,
    pub colour: u32,
    pub light: u32,
    pub outline: u32,
    pub pose: Pose,
}

/// `PoseStack.Pose`: the matrix (with its JOML property flags), the normal matrix, and whether
/// normals come out of it unit length.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub matrix: Mat4,
    pub normal: Mat3,
    pub trusted: bool,
}

/// A part posed otherwise than as baked: position (pixels), rotation (radians), scale; shown;
/// drawn (its children still are when it isn't).
#[derive(Clone, Debug)]
pub struct Override {
    pub part: String,
    pub pose: [f32; 9],
    pub visible: bool,
    pub skip_draw: bool,
}

/// A vertex as the game makes it: position in the block (0 to 1 across it), the model's own UV
/// (over the whole texture, before any sprite's), and the normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub uv: [f32; 2],
    pub normal: Vec3,
}

fn float(token: &str) -> Result<f32, String> {
    u32::from_str_radix(token, 16)
        .map(f32::from_bits)
        .map_err(|_| format!("bad float bits {token:?}"))
}

fn hex(token: &str) -> Result<u32, String> {
    u32::from_str_radix(token, 16).map_err(|_| format!("bad hex {token:?}"))
}

fn boolean(token: &str) -> Result<bool, String> {
    match token {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("bad boolean {token:?}")),
    }
}

/// A path token: `-` is the root, empty.
fn path(token: &str) -> String {
    if token == "-" {
        String::new()
    } else {
        token.to_owned()
    }
}

impl Pose {
    /// The 27 tokens the helper writes: 16 matrix floats, flags, 9 normal floats, trusted.
    fn parse(tokens: &[&str]) -> Result<Pose, String> {
        if tokens.len() != 27 {
            return Err(format!("a pose has 27 fields, not {}", tokens.len()));
        }
        let mut matrix = Mat4::identity();
        for (i, token) in tokens[..16].iter().enumerate() {
            matrix.m[i / 4][i % 4] = float(token)?;
        }
        matrix.properties = hex(tokens[16])? as u8;
        let mut normal = Mat3 { m: [[0.0; 3]; 3] };
        for (i, token) in tokens[17..26].iter().enumerate() {
            normal.m[i / 3][i % 3] = float(token)?;
        }
        Ok(Pose {
            matrix,
            normal,
            trusted: boolean(tokens[26])?,
        })
    }

    /// `PoseStack.translate`.
    fn translate(&mut self, by: Vec3) {
        self.matrix = self.matrix.translate(by);
    }

    /// `PoseStack.mulPose(quaternion)`.
    fn rotate(&mut self, q: &Quat) {
        self.matrix = self.matrix.rotate(q);
        self.normal = self.normal.rotate(q);
    }

    /// `PoseStack.scale`: the normals keep their length under a uniform scale (flipped by its
    /// signs), and stop being trusted under any other.
    fn scale(&mut self, [x, y, z]: Vec3) {
        self.matrix = self.matrix.scale([x, y, z]);
        if x.abs() == y.abs() && y.abs() == z.abs() {
            if x < 0.0 || y < 0.0 || z < 0.0 {
                self.normal = self.normal.scale([signum(x), signum(y), signum(z)]);
            }
        } else {
            self.normal = self.normal.scale([1.0 / x, 1.0 / y, 1.0 / z]);
            self.trusted = false;
        }
    }
}

/// `Math.signum(float)`: zero and NaN as they are.
fn signum(v: f32) -> f32 {
    if v == 0.0 || v.is_nan() {
        v
    } else {
        1.0f32.copysign(v)
    }
}

impl Recording {
    pub fn parse(text: &str) -> Result<Recording, String> {
        let mut out = Recording::default();
        for (n, line) in text.lines().enumerate() {
            let fail = |e: String| format!("line {}: {e}", n + 1);
            let tokens: Vec<&str> = line.split(' ').collect();
            match tokens[0] {
                "renderer" => out.renderers.push((
                    tokens
                        .get(1)
                        .ok_or_else(|| fail("no type".into()))?
                        .to_string(),
                    tokens[2..]
                        .iter()
                        .filter(|t| !t.is_empty())
                        .map(|t| t.to_string())
                        .collect(),
                )),
                "failed" => out.failed.push(line["failed ".len()..].to_owned()),
                "state" => out.states.push(StateDraws {
                    state: tokens
                        .get(1)
                        .ok_or_else(|| fail("no state".into()))?
                        .to_string(),
                    sign_box: None,
                    draws: Vec::new(),
                }),
                "dye" => {
                    if tokens.len() != 4 {
                        return Err(fail(format!("a dye line has {} fields", tokens.len())));
                    }
                    out.dyes.push(Dye {
                        name: tokens[1].to_owned(),
                        text: hex(tokens[2]).map_err(fail)?,
                        texture: hex(tokens[3]).map_err(fail)?,
                    });
                }
                kind => {
                    let state = out
                        .states
                        .last_mut()
                        .ok_or_else(|| fail(format!("{kind} before any state")))?;
                    match kind {
                        "sign" => {
                            let size = |t: Option<&&str>| {
                                t.and_then(|t| t.parse().ok()).ok_or_else(|| {
                                    fail("a sign line needs a width and a height".into())
                                })
                            };
                            state.sign_box = Some([size(tokens.get(1))?, size(tokens.get(2))?]);
                        }
                        "model" => {
                            if tokens.len() != 35 {
                                return Err(fail(format!(
                                    "a model line has {} fields",
                                    tokens.len()
                                )));
                            }
                            let sprite = match (tokens[5], tokens[6]) {
                                ("-", "-") => None,
                                (atlas, sprite) => Some((atlas.to_owned(), sprite.to_owned())),
                            };
                            state.draws.push(Draw::Model(ModelDraw {
                                layer: tokens[1].to_owned(),
                                part: path(tokens[2]),
                                render_type: tokens[3].to_owned(),
                                texture: tokens[4].to_owned(),
                                sprite,
                                colour: hex(tokens[7]).map_err(fail)?,
                                pose: Pose::parse(&tokens[8..]).map_err(fail)?,
                                overrides: Vec::new(),
                                vertices: Vec::new(),
                            }));
                        }
                        "pose" => {
                            let Some(Draw::Model(draw)) = state.draws.last_mut() else {
                                return Err(fail("a pose not after a model".into()));
                            };
                            if tokens.len() != 14 {
                                return Err(fail(format!(
                                    "a pose line has {} fields",
                                    tokens.len()
                                )));
                            }
                            let mut pose = [0.0; 9];
                            for (slot, token) in pose.iter_mut().zip(&tokens[3..12]) {
                                *slot = float(token).map_err(fail)?;
                            }
                            draw.overrides.push(Override {
                                part: path(tokens[2]),
                                pose,
                                visible: boolean(tokens[12]).map_err(fail)?,
                                skip_draw: boolean(tokens[13]).map_err(fail)?,
                            });
                        }
                        "v" => {
                            let Some(Draw::Model(draw)) = state.draws.last_mut() else {
                                return Err(fail("a vertex not after a model".into()));
                            };
                            if tokens.len() != 9 {
                                return Err(fail(format!("a vertex has {} fields", tokens.len())));
                            }
                            let mut v = [0.0; 8];
                            for (slot, token) in v.iter_mut().zip(&tokens[1..]) {
                                *slot = float(token).map_err(fail)?;
                            }
                            draw.vertices.push(v);
                        }
                        "text" => {
                            if tokens.len() != 33 {
                                return Err(fail(format!(
                                    "a text line has {} fields",
                                    tokens.len()
                                )));
                            }
                            state.draws.push(Draw::Text(TextDraw {
                                x: float(tokens[1]).map_err(fail)?,
                                y: float(tokens[2]).map_err(fail)?,
                                colour: hex(tokens[3]).map_err(fail)?,
                                light: hex(tokens[4]).map_err(fail)?,
                                outline: hex(tokens[5]).map_err(fail)?,
                                pose: Pose::parse(&tokens[6..]).map_err(fail)?,
                            }));
                        }
                        "other" => state
                            .draws
                            .push(Draw::Other(line["other ".len()..].to_owned())),
                        _ => return Err(fail(format!("unknown record {kind:?}"))),
                    }
                }
            }
        }
        Ok(out)
    }
}

impl ModelDraw {
    /// The vertices the game makes of this draw, four a face in its order, from the model's
    /// layer as baked: the part drawn and everything under it, each moved by its pose (or its
    /// override) as `ModelPart.render` moves it.
    pub fn bake(&self, layer: &Layer) -> Result<Vec<Vertex>, String> {
        let start = layer
            .parts
            .iter()
            .position(|p| p.path == self.part)
            .ok_or_else(|| format!("{} has no part {:?}", layer.id, self.part))?;
        let mut out = Vec::new();
        self.render(layer, start, self.pose, &mut out);
        Ok(out)
    }

    fn render(&self, layer: &Layer, index: usize, mut pose: Pose, out: &mut Vec<Vertex>) {
        let part = &layer.parts[index];
        let over = self.overrides.iter().find(|o| o.part == part.path);
        let (at, visible, skip_draw) = match over {
            Some(o) => (o.pose, o.visible, o.skip_draw),
            None => {
                let ([x, y, z], [rx, ry, rz], [sx, sy, sz]) =
                    (part.position, part.rotation, part.scale);
                ([x, y, z, rx, ry, rz, sx, sy, sz], part.visible, false)
            }
        };
        if !visible {
            return;
        }
        // translateAndRotate.
        pose.translate([at[0] / 16.0, at[1] / 16.0, at[2] / 16.0]);
        if at[3] != 0.0 || at[4] != 0.0 || at[5] != 0.0 {
            pose.rotate(&Quat::rotation_zyx(at[5], at[4], at[3]));
        }
        if at[6] != 1.0 || at[7] != 1.0 || at[8] != 1.0 {
            pose.scale([at[6], at[7], at[8]]);
        }
        if !skip_draw {
            for face in &part.faces {
                let n = pose.normal.transform(face.normal);
                let normal = if pose.trusted { n } else { normalize(n) };
                for v in &face.vertices {
                    out.push(Vertex {
                        position: pose.matrix.transform_position([
                            v[0] / 16.0,
                            v[1] / 16.0,
                            v[2] / 16.0,
                        ]),
                        uv: [v[3], v[4]],
                        normal,
                    });
                }
            }
        }
        for (child, p) in layer.parts.iter().enumerate().skip(index + 1) {
            if p.parent == Some(index as u16) {
                self.render(layer, child, pose, out);
            }
        }
    }
}

/// Bumped when the table's shape changes.
pub const FORMAT: u32 = 2;

/// What the app reads, `block_entities.bin`: every block state's block entity baked into quads at
/// rest, with where sign text goes. States are in the block table's order
/// (`lcer_core::block::StateId`); many share a shape.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub format: u32,
    /// Per state, its shape's index plus one; 0 has no block entity drawn.
    pub states: Vec<u32>,
    pub shapes: Vec<Shape>,
    /// The atlases sprites come from, by lcer-build's name for them (`chests`).
    pub sheets: Vec<String>,
    /// Textures of their own (`minecraft:entity/skeleton/skeleton`).
    pub textures: Vec<String>,
    /// Every dye's colours, in the game's order (`DyeColor` ids).
    pub dyes: Vec<Dye>,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub quads: Vec<TableQuad>,
    /// Each line of sign text, front then back.
    pub texts: Vec<TextSlot>,
    /// A sign's text box: line width and line height in text pixels.
    pub sign_box: Option<[u16; 2]>,
}

/// A face of a block entity in its block (0 to 1 across), its UVs over its sprite or texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub normal: [f32; 3],
    pub texture: TextureRef,
    /// ARGB, `0xffffffff` untinted.
    pub colour: u32,
    pub cut: Cut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextureRef {
    /// A sprite of `Table::sheets[sheet]`, by its index in that atlas.
    Sprite { sheet: u8, sprite: u16 },
    /// `Table::textures[i]`.
    Own(u16),
}

/// How the game's render type treats alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cut {
    Solid,
    Cutout,
    Translucent,
}

/// A line of sign text: its start in the text's pixels, colours, and the pose's matrix
/// (`m[col][row]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSlot {
    pub x: f32,
    pub y: f32,
    pub colour: u32,
    pub light: u32,
    pub outline: u32,
    pub matrix: [[f32; 4]; 4],
}

/// The state `name` (`minecraft:chest[facing=north,type=single]`) in `blocks`.
pub fn state_by_name(blocks: &BlockTable, name: &str) -> Option<StateId> {
    let (id, rest) = name.split_once('[').unwrap_or((name, "]"));
    let block = blocks.block_by_name(id)?;
    let given: Vec<(&str, &str)> = rest
        .strip_suffix(']')?
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once('='))
        .collect::<Option<_>>()?;
    let properties = blocks.properties(block);
    if given.len() != properties.len() {
        return None;
    }
    let values: Vec<usize> = properties
        .iter()
        .map(|p| {
            let (_, value) = given.iter().find(|(k, _)| *k == p.name)?;
            p.values.iter().position(|v| v == value)
        })
        .collect::<Option<_>>()?;
    blocks.state(block, &values)
}

impl Table {
    /// Bakes every state's model draws at rest. `sprite(sheet, sprite)` finds a sprite's index in
    /// lcer-build's atlas of that name. Returns the table and notes on what was left out.
    pub fn build(
        recording: &Recording,
        layers: &HashMap<&str, &Layer>,
        blocks: &BlockTable,
        sprite: &dyn Fn(&str, &str) -> Option<u16>,
    ) -> (Table, Vec<String>) {
        let mut table = Table {
            format: FORMAT,
            states: vec![0; blocks.state_count()],
            dyes: recording.dyes.clone(),
            ..Table::default()
        };
        let mut notes = Vec::new();
        let mut seen: HashMap<Vec<u8>, u32> = HashMap::new();
        for state in &recording.states {
            let Some(id) = state_by_name(blocks, &state.state) else {
                notes.push(format!("{}: no such state in the block table", state.state));
                continue;
            };
            let mut shape = Shape {
                sign_box: state.sign_box,
                ..Shape::default()
            };
            for draw in &state.draws {
                match draw {
                    Draw::Model(draw) => {
                        if let Err(e) = table.add(&mut shape, draw, layers, sprite) {
                            notes.push(format!("{}: {e}", state.state));
                        }
                    }
                    Draw::Text(text) => shape.texts.push(TextSlot {
                        x: text.x,
                        y: text.y,
                        colour: text.colour,
                        light: text.light,
                        outline: text.outline,
                        matrix: text.pose.matrix.m,
                    }),
                    Draw::Other(what) => notes.push(format!("{}: not drawn: {what}", state.state)),
                }
            }
            if shape.quads.is_empty() && shape.texts.is_empty() {
                continue;
            }
            let key = postcard::to_stdvec(&shape).expect("a shape serialises");
            let next = table.shapes.len() as u32;
            let index = *seen.entry(key).or_insert(next);
            if index == next {
                table.shapes.push(shape);
            }
            table.states[id.0 as usize] = index + 1;
        }
        (table, notes)
    }

    fn add(
        &mut self,
        shape: &mut Shape,
        draw: &ModelDraw,
        layers: &HashMap<&str, &Layer>,
        sprite: &dyn Fn(&str, &str) -> Option<u16>,
    ) -> Result<(), String> {
        let layer = layers
            .get(draw.layer.as_str())
            .ok_or_else(|| format!("no layer {}", draw.layer))?;
        let (cut, both_sides) = match draw.render_type.as_str() {
            "entity_solid" => (Cut::Solid, false),
            "entity_cutout" => (Cut::Cutout, false),
            "entity_cutout_no_cull" | "entity_cutout_no_cull_z_offset" => (Cut::Cutout, true),
            "entity_no_outline" | "entity_translucent" => (Cut::Translucent, false),
            other => return Err(format!("render type {other} not drawn")),
        };
        let texture = match &draw.sprite {
            Some((atlas, name)) => {
                let sheet = atlas.strip_prefix("minecraft:").unwrap_or(atlas);
                let index = sprite(sheet, name)
                    .ok_or_else(|| format!("no sprite {name} in the {sheet} atlas"))?;
                TextureRef::Sprite {
                    sheet: index_of(&mut self.sheets, sheet) as u8,
                    sprite: index,
                }
            }
            None => {
                let own = draw
                    .texture
                    .strip_suffix(".png")
                    .map(|t| t.replacen("textures/", "", 1))
                    .ok_or_else(|| format!("texture {} isn't a png", draw.texture))?;
                TextureRef::Own(index_of(&mut self.textures, &own) as u16)
            }
        };
        let vertices = draw.bake(layer)?;
        for face in vertices.as_chunks::<4>().0 {
            let quad = TableQuad {
                positions: std::array::from_fn(|i| face[i].position),
                uvs: std::array::from_fn(|i| face[i].uv),
                normal: face[0].normal,
                texture,
                colour: draw.colour,
                cut,
            };
            if both_sides {
                shape.quads.push(TableQuad {
                    positions: std::array::from_fn(|i| quad.positions[3 - i]),
                    uvs: std::array::from_fn(|i| quad.uvs[3 - i]),
                    normal: quad.normal.map(|c| -c),
                    ..quad.clone()
                });
            }
            shape.quads.push(quad);
        }
        Ok(())
    }

    /// The shape the state with this index draws, if any.
    pub fn shape(&self, state: u16) -> Option<&Shape> {
        let index = *self.states.get(usize::from(state))?;
        self.shapes.get(index.checked_sub(1)? as usize)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Table, String> {
        let table: Table = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
        if table.format != FORMAT {
            return Err(format!(
                "block_entities.bin is format {}, this build reads {FORMAT}: run lcer-build again",
                table.format
            ));
        }
        Ok(table)
    }
}

/// `name`'s index in `list`, added if it isn't there.
fn index_of(list: &mut Vec<String>, name: &str) -> usize {
    list.iter().position(|n| n == name).unwrap_or_else(|| {
        list.push(name.to_owned());
        list.len() - 1
    })
}
