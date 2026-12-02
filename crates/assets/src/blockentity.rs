//! Block entities (chests, signs, beds, banners, heads…) as the game draws them (DESIGN.md §3.8).
//! What each block state's renderer submits is recorded by running the game's own renderers (the
//! mod's `BlockEntityRenders`, run by `lcer-build`): each model or part with the pose it's drawn
//! at, its texture and colour, the parts its `setupAnim` moved or hid, and where sign text goes.
//! This reads that record and bakes a draw into the vertices the game makes of it, walking the
//! model's parts as `ModelPart.render` walks them, with JOML's arithmetic (`crate::joml`).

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
}

/// One block state's draws, in the order its renderer submits them.
#[derive(Debug)]
pub struct StateDraws {
    /// As its blockstate file names it: `minecraft:chest[facing=north,type=single,waterlogged=false]`.
    pub state: String,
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
                    draws: Vec::new(),
                }),
                kind => {
                    let state = out
                        .states
                        .last_mut()
                        .ok_or_else(|| fail(format!("{kind} before any state")))?;
                    match kind {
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
