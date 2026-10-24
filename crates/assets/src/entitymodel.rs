//! Entity models as the 3DS app loads them (DESIGN.md §3.8): every layer the game defines, each a
//! tree of parts with their poses and their cubes' faces as the game draws them. The geometry
//! comes from running the game's own code (`mod/`'s `EntityGeometry`, run by `n3dsr-build`); so does
//! which layers, textures and render types each entity draws, asked of its own renderer. This reads
//! what that writes and stores it in `postcard`.

use serde::{Deserialize, Serialize};

/// Bumped when the shape changes.
pub const FORMAT: u32 = 4;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct EntityModels {
    pub format: u32,
    pub layers: Vec<Layer>,
    /// How each entity draws, by state.
    pub states: Vec<EntityState>,
    /// The keyframe animations, each for one layer.
    pub animations: Vec<Animation>,
}

/// A keyframe animation (`AnimationDefinition`): channels of keyframes on named parts (bones),
/// added to their poses as the game's `KeyframeAnimation` adds them.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Animation {
    /// Ours (`warden.emerge`): the game's names don't survive remapping.
    pub label: String,
    /// The layer's index in `layers`.
    pub layer: u32,
    pub length: f32,
    pub looping: bool,
    pub channels: Vec<Channel>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Channel {
    /// A part's name, found as `ModelPart.createPartLookup` finds it.
    pub bone: String,
    pub target: Target,
    pub keyframes: Vec<Keyframe>,
}

/// What a channel adds to: position (pixels, y already flipped), rotation (radians) or scale (less
/// one).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Target {
    Position,
    Rotation,
    Scale,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Interpolation {
    Linear,
    CatmullRom,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Keyframe {
    /// Seconds.
    pub time: f32,
    /// The value arriving at this keyframe, and the one leaving it.
    pub pre: [f32; 3],
    pub post: [f32; 3],
    /// How the stretch ending at this keyframe is interpolated.
    pub interpolation: Interpolation,
}

/// A part's pose, as `ModelPart` holds it: position (pixels), rotation (radians), scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartPose {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
}

impl Layer {
    /// Every part's baked pose, in `parts` order.
    pub fn rest_poses(&self) -> Vec<PartPose> {
        self.parts
            .iter()
            .map(|p| PartPose {
                position: p.position,
                rotation: p.rotation,
                scale: p.scale,
            })
            .collect()
    }

    /// A part by name as `ModelPart.createPartLookup` finds it: `root` the root; otherwise the
    /// first match taking each part's children in order, all of them before any grandchildren.
    pub fn lookup(&self, name: &str) -> Option<usize> {
        if name == "root" {
            return Some(0);
        }
        fn search(layer: &Layer, part: usize, name: &str) -> Option<usize> {
            let children: Vec<usize> = (0..layer.parts.len())
                .filter(|&c| layer.parts[c].parent == Some(part as u16))
                .collect();
            children
                .iter()
                .copied()
                .find(|&c| layer.parts[c].path.rsplit('/').next() == Some(name))
                .or_else(|| children.iter().find_map(|&c| search(layer, c, name)))
        }
        search(self, 0, name)
    }
}

impl Animation {
    /// Adds the animation at `millis` milliseconds in, `scale` strong, to `poses` (the layer's
    /// parts', in order), as `KeyframeAnimation.apply(long, float)` does. Parts it names that the
    /// layer lacks are skipped (the game refuses such an animation when it bakes it).
    pub fn apply(&self, layer: &Layer, millis: i64, scale: f32, poses: &mut [PartPose]) {
        let mut seconds = millis as f32 / 1000.0;
        if self.looping {
            seconds %= self.length;
        }
        for channel in &self.channels {
            let Some(part) = layer.lookup(&channel.bone) else {
                continue;
            };
            let value = channel.sample(seconds, scale);
            let pose = &mut poses[part];
            let target = match channel.target {
                Target::Position => &mut pose.position,
                Target::Rotation => &mut pose.rotation,
                Target::Scale => &mut pose.scale,
            };
            for k in 0..3 {
                target[k] += value[k];
            }
        }
    }
}

impl Channel {
    /// The channel's value `seconds` in, times `scale` (`KeyframeAnimation.Entry.apply`).
    pub fn sample(&self, seconds: f32, scale: f32) -> [f32; 3] {
        let frames = &self.keyframes;
        // The first keyframe at or after this time (`Mth.binarySearch`), then the one before it.
        let after = frames.partition_point(|k| seconds > k.time);
        let i = after.saturating_sub(1);
        let j = (i + 1).min(frames.len() - 1);
        let progress = if j != i {
            ((seconds - frames[i].time) / (frames[j].time - frames[i].time)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        match frames[j].interpolation {
            Interpolation::Linear => {
                let (from, to) = (frames[i].post, frames[j].pre);
                // JOML's lerp: fma(to - from, t, from), unfused as the game runs it.
                [0, 1, 2].map(|k| ((to[k] - from[k]) * progress + from[k]) * scale)
            }
            Interpolation::CatmullRom => {
                let p0 = frames[i.saturating_sub(1)].post;
                let (p1, p2) = (frames[i].post, frames[j].post);
                let p3 = frames[(j + 1).min(frames.len() - 1)].post;
                [0, 1, 2].map(|k| catmull_rom(progress, p0[k], p1[k], p2[k], p3[k]) * scale)
            }
        }
    }
}

/// `Mth.catmullrom`, in its order of operations.
fn catmull_rom(t: f32, p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t)
}

/// An entity as its renderer draws it in one state (`adult`, `baby`): what it submitted, in order.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct EntityState {
    /// `minecraft:cow`.
    pub entity: String,
    pub state: String,
    pub draws: Vec<Draw>,
    /// What else it draws that isn't a model: `block …`, `item`, `custom <render type> …`, `text`.
    pub others: Vec<String>,
}

/// A model, or one part of it, drawn with a render type, texture and colour.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Draw {
    /// The layer's index in `layers`.
    pub layer: u32,
    /// The part drawn, with everything under it: its index in the layer (0, the root, for the
    /// whole model).
    pub part: u16,
    /// The game's render type (`entity_cutout_no_cull`, `entity_translucent`, `eyes`…), which
    /// says how it's blended and culled.
    pub render_type: String,
    /// `minecraft:textures/entity/cow/temperate_cow.png`; `None` when the render type has none.
    pub texture: Option<String>,
    /// ARGB, `0xFFFFFFFF` untinted.
    pub colour: u32,
    /// Where the texture is when it isn't a standalone texture: a sprite in one of the atlases (the
    /// shulker's, in `shulker_boxes`). Set by the build, which knows both.
    pub atlas: Option<AtlasSprite>,
}

/// A sprite in an atlas: the atlas's name (`shulker_boxes`) and the sprite's index in its index.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AtlasSprite {
    pub atlas: String,
    pub sprite: u32,
}

/// A model layer (`minecraft:cow#main`): its parts, the root first, each after its parent.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Layer {
    pub id: String,
    pub parts: Vec<Part>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Part {
    /// `/body/head`; empty for the root.
    pub path: String,
    /// The parent's index in the layer; `None` for the root.
    pub parent: Option<u16>,
    /// The baked pose: position in model pixels, rotation in radians (applied Z, then Y, then X),
    /// scale.
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
    pub visible: bool,
    pub faces: Vec<Face>,
}

/// A cube face: its normal, and its corners (position in model pixels, then u and v over the
/// texture's size) in the game's order.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Face {
    pub normal: [f32; 3],
    pub vertices: [[f32; 5]; 4],
}

impl EntityModels {
    /// What `EntityGeometry` writes: `layer`, `part`, `face` and `vertex` lines, floats as raw
    /// bits in hex.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self {
            format: FORMAT,
            layers: Vec::new(),
            states: Vec::new(),
            animations: Vec::new(),
        };
        let mut vertices: Vec<[f32; 5]> = Vec::new();
        let mut normal: Option<[f32; 3]> = None;
        for (number, line) in text.lines().enumerate() {
            let fail = |what: &str| format!("line {}: {what}: {line}", number + 1);
            let mut fields = line.split(' ');
            let kind = fields.next().unwrap_or_default();
            let rest: Vec<&str> = fields.collect();
            // A face ends at the next record that isn't one of its vertices.
            if kind != "vertex"
                && let Some(n) = normal.take()
            {
                close_face(&mut out, n, &mut vertices).map_err(|e| fail(&e))?;
            }
            match kind {
                "layer" => {
                    let [id] = rest[..] else {
                        return Err(fail("a layer takes an id"));
                    };
                    out.layers.push(Layer {
                        id: id.to_owned(),
                        parts: Vec::new(),
                    });
                }
                "part" => {
                    let [path, ref numbers @ .., visible] = rest[..] else {
                        return Err(fail("a part takes a path, 9 numbers and visibility"));
                    };
                    let numbers = floats::<9>(numbers).map_err(|e| fail(&e))?;
                    let layer = out
                        .layers
                        .last_mut()
                        .ok_or_else(|| fail("a part before any layer"))?;
                    let path = if path == "-" { "" } else { path };
                    let parent = match path.rsplit_once('/') {
                        None if path.is_empty() => None,
                        Some((parent, _)) => Some(
                            layer
                                .parts
                                .iter()
                                .position(|p| p.path == parent)
                                .ok_or_else(|| fail("a part before its parent"))?
                                as u16,
                        ),
                        None => return Err(fail("a path that isn't /-separated")),
                    };
                    layer.parts.push(Part {
                        path: path.to_owned(),
                        parent,
                        position: [numbers[0], numbers[1], numbers[2]],
                        rotation: [numbers[3], numbers[4], numbers[5]],
                        scale: [numbers[6], numbers[7], numbers[8]],
                        visible: visible == "true",
                        faces: Vec::new(),
                    });
                }
                "face" => normal = Some(floats::<3>(&rest).map_err(|e| fail(&e))?),
                "vertex" => {
                    if normal.is_none() {
                        return Err(fail("a vertex outside a face"));
                    }
                    vertices.push(floats::<5>(&rest).map_err(|e| fail(&e))?);
                }
                _ => return Err(fail("an unknown record")),
            }
        }
        if let Some(n) = normal.take() {
            close_face(&mut out, n, &mut vertices)?;
        }
        Ok(out)
    }

    /// What `EntityRenders` writes, onto the layers already read: `state` lines and their `model`
    /// draws. Returns notes on what it couldn't take (draws of no known layer, items, blocks and
    /// text, renderers the game couldn't be asked).
    pub fn add_states(&mut self, text: &str) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let fail = |what: &str| format!("line {}: {what}: {line}", number + 1);
            let fields: Vec<&str> = line.split(' ').collect();
            match fields[0] {
                "renderer" => {}
                "failed" => notes.push(line.to_owned()),
                "state" => {
                    let [_, entity, state] = fields[..] else {
                        return Err(fail("a state takes an entity and a name"));
                    };
                    self.states.push(EntityState {
                        entity: entity.to_owned(),
                        state: state.to_owned(),
                        draws: Vec::new(),
                        others: Vec::new(),
                    });
                }
                "model" | "other" => {
                    let state = self
                        .states
                        .last_mut()
                        .ok_or_else(|| fail("a draw before any state"))?;
                    let what = format!("{} {}", state.entity, state.state);
                    if fields[0] == "other" {
                        state.others.push(fields[1..].join(" "));
                        continue;
                    }
                    let [_, layer, part, render_type, texture, colour] = fields[..] else {
                        return Err(fail(
                            "a model draw takes a layer, part, render type, texture and colour",
                        ));
                    };
                    let Some(layer_index) = self.layers.iter().position(|l| l.id == layer) else {
                        notes.push(format!("{what} draws a model of no known layer"));
                        continue;
                    };
                    let path = if part == "-" { "" } else { part };
                    let part = self.layers[layer_index]
                        .parts
                        .iter()
                        .position(|p| p.path == path)
                        .ok_or_else(|| fail("a part its layer hasn't"))?;
                    state.draws.push(Draw {
                        layer: layer_index as u32,
                        part: part as u16,
                        render_type: render_type.to_owned(),
                        texture: (texture != "-").then(|| texture.to_owned()),
                        colour: u32::from_str_radix(colour, 16)
                            .map_err(|e| fail(&e.to_string()))?,
                        atlas: None,
                    });
                }
                _ => return Err(fail("an unknown record")),
            }
        }
        Ok(notes)
    }

    /// What `EntityAnimations` writes: `animation`, `channel` and `keyframe` lines, floats as raw
    /// bits in hex.
    pub fn add_animations(&mut self, text: &str) -> Result<(), String> {
        for (number, line) in text.lines().enumerate() {
            let fail = |what: &str| format!("line {}: {what}: {line}", number + 1);
            let fields: Vec<&str> = line.split(' ').collect();
            match fields[..] {
                ["animation", label, layer, length, looping] => {
                    let layer = self
                        .layers
                        .iter()
                        .position(|l| l.id == layer)
                        .ok_or_else(|| fail("an animation of no known layer"))?;
                    self.animations.push(Animation {
                        label: label.to_owned(),
                        layer: layer as u32,
                        length: floats::<1>(&[length]).map_err(|e| fail(&e))?[0],
                        looping: looping == "true",
                        channels: Vec::new(),
                    });
                }
                ["channel", bone, target] => {
                    let target = match target {
                        "position" => Target::Position,
                        "rotation" => Target::Rotation,
                        "scale" => Target::Scale,
                        _ => return Err(fail("an unknown target")),
                    };
                    self.animations
                        .last_mut()
                        .ok_or_else(|| fail("a channel outside an animation"))?
                        .channels
                        .push(Channel {
                            bone: bone.to_owned(),
                            target,
                            keyframes: Vec::new(),
                        });
                }
                ["keyframe", ref numbers @ .., interpolation] if numbers.len() == 7 => {
                    let n = floats::<7>(numbers).map_err(|e| fail(&e))?;
                    let interpolation = match interpolation {
                        "linear" => Interpolation::Linear,
                        "catmullrom" => Interpolation::CatmullRom,
                        _ => return Err(fail("an unknown interpolation")),
                    };
                    self.animations
                        .last_mut()
                        .and_then(|a| a.channels.last_mut())
                        .ok_or_else(|| fail("a keyframe outside a channel"))?
                        .keyframes
                        .push(Keyframe {
                            time: n[0],
                            pre: [n[1], n[2], n[3]],
                            post: [n[4], n[5], n[6]],
                            interpolation,
                        });
                }
                _ => return Err(fail("an unknown record")),
            }
        }
        if let Some(empty) = self
            .animations
            .iter()
            .flat_map(|a| a.channels.iter().map(move |c| (a, c)))
            .find(|(_, c)| c.keyframes.is_empty())
        {
            return Err(format!(
                "{} {}: a channel with no keyframes",
                empty.0.label, empty.1.bone
            ));
        }
        Ok(())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("entity models serialise")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let models: Self = postcard::from_bytes(bytes).map_err(|e| e.to_string())?;
        if models.format != FORMAT {
            return Err(format!(
                "entity_models.bin is format {}, this reads {FORMAT}",
                models.format
            ));
        }
        Ok(models)
    }
}

fn close_face(
    out: &mut EntityModels,
    normal: [f32; 3],
    vertices: &mut Vec<[f32; 5]>,
) -> Result<(), String> {
    let corners: [[f32; 5]; 4] = vertices
        .as_slice()
        .try_into()
        .map_err(|_| format!("a face with {} vertices, not 4", vertices.len()))?;
    vertices.clear();
    let part = out
        .layers
        .last_mut()
        .and_then(|l| l.parts.last_mut())
        .ok_or("a face outside a part")?;
    part.faces.push(Face {
        normal,
        vertices: corners,
    });
    Ok(())
}

/// `N` floats from their raw bits in hex.
fn floats<const N: usize>(fields: &[&str]) -> Result<[f32; N], String> {
    if fields.len() != N {
        return Err(format!("{} numbers, not {N}", fields.len()));
    }
    let mut out = [0.0; N];
    for (slot, field) in out.iter_mut().zip(fields) {
        let bits = u32::from_str_radix(field, 16).map_err(|e| format!("{field}: {e}"))?;
        *slot = f32::from_bits(bits);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_helper_s_records() {
        let text = "layer a:cow#main\n\
            part - 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n\
            part /head 0 40800000 c1000000 0 0 0 3f800000 3f800000 3f800000 true\n\
            face 0 bf800000 0\n\
            vertex 40800000 c0800000 0 3e600000 0\n\
            vertex c0800000 c0800000 0 3dc00000 0\n\
            vertex c0800000 c0800000 c0c00000 3dc00000 3dc00000\n\
            vertex 40800000 c0800000 c0c00000 3e600000 3dc00000\n\
            part /head/horn 0 0 0 0 0 0 3f800000 3f800000 3f800000 false\n";
        let models = EntityModels::parse(text).unwrap();
        let layer = &models.layers[0];
        assert_eq!(layer.id, "a:cow#main");
        assert_eq!(layer.parts.len(), 3);
        assert_eq!(layer.parts[1].position, [0.0, 4.0, -8.0]);
        assert_eq!(layer.parts[1].faces[0].normal, [0.0, -1.0, 0.0]);
        assert_eq!(
            layer.parts[1].faces[0].vertices[2],
            [-4.0, -4.0, -6.0, 0.09375, 0.09375]
        );
        assert_eq!(layer.parts[2].parent, Some(1));
        assert!(!layer.parts[2].visible);
        assert_eq!(
            EntityModels::from_bytes(&models.to_bytes()).unwrap(),
            models
        );
    }

    #[test]
    fn reads_the_renderers_draws() {
        let mut models = EntityModels::parse(
            "layer a:cow#main\npart - 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n\
             part /head 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n",
        )
        .unwrap();
        let notes = models
            .add_states(
                "renderer a:cow a:cow#main\nstate a:cow adult\n\
                 model a:cow#main - entity_cutout_no_cull a:textures/entity/cow.png ffffffff\n\
                 model a:cow#main /head eyes - ffe6e6e6\nmodel ? - entity_solid - ffffffff\n\
                 other item\nfailed a:item adult java.lang.NullPointerException\n",
            )
            .unwrap();
        let state = &models.states[0];
        assert_eq!(
            (state.entity.as_str(), state.state.as_str()),
            ("a:cow", "adult")
        );
        assert_eq!(state.draws.len(), 2);
        assert_eq!(
            state.draws[0].texture.as_deref(),
            Some("a:textures/entity/cow.png")
        );
        assert_eq!(
            (
                state.draws[1].part,
                state.draws[1].texture.as_ref(),
                state.draws[1].colour
            ),
            (1, None, 0xFFE6E6E6)
        );
        assert_eq!(state.others, ["item"]);
        assert_eq!(notes.len(), 2, "{notes:?}");
    }

    #[test]
    fn plays_keyframes_as_the_game_does() {
        let mut models = EntityModels::parse(
            "layer a:frog#main\npart - 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n\
             part /body 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n\
             part /body/head 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n",
        )
        .unwrap();
        // 1 s long, looping: head rotation x from 0 to 2 (linear) by 0.5 s, then held.
        models
            .add_animations(
                "animation a.nod a:frog#main 3f800000 true\nchannel head rotation\n\
                 keyframe 0 0 0 0 0 0 0 linear\nkeyframe 3f000000 40000000 0 0 40000000 0 0 linear\n",
            )
            .unwrap();
        let layer = &models.layers[0];
        assert_eq!(layer.lookup("head"), Some(2));
        let at = |millis| {
            let mut poses = layer.rest_poses();
            models.animations[0].apply(layer, millis, 1.0, &mut poses);
            poses[2].rotation[0]
        };
        assert_eq!(at(0), 0.0);
        assert_eq!(at(250), 1.0);
        assert_eq!(at(500), 2.0);
        assert_eq!(at(900), 2.0);
        // Looping: 1.25 s is 0.25 s.
        assert_eq!(at(1250), 1.0);
    }

    #[test]
    fn a_three_cornered_face_is_refused() {
        let text = "layer a:b#c\npart - 0 0 0 0 0 0 0 0 0 true\nface 0 0 0\n\
            vertex 0 0 0 0 0\nvertex 0 0 0 0 0\nvertex 0 0 0 0 0\n";
        assert!(
            EntityModels::parse(text)
                .unwrap_err()
                .contains("3 vertices")
        );
    }
}
