//! Drawing the first-person hand (`lcer_pose::hand`): the held item's model in its first-person
//! pose, or the player's right arm and sleeve from the skin, in the view's own space. Each quad is
//! lit by the two lights the game sets for the level, on its facing, and by the light where the
//! eyes are; the quads go back to front, as the hand is drawn over the world without depth. Buffers
//! are made each frame and the last few kept while the GPU may still be drawing them.

use std::collections::VecDeque;

use citro3d::attrib;
use citro3d::buffer;
use ctru::linear::LinearAllocator;
use lcer_assets::entitymodel::Layer;
use lcer_assets::modeldata::{FIXED_ONE, ModelData, SpriteRef};
use lcer_pose::hand::{Mat4, Shown, display};

use crate::data::Atlas;
use crate::viewer::Vertex;

/// What a part of the hand is textured with.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum HandTex {
    Blocks(usize),
    Items(usize),
    Skin,
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    v.map(|c| c / l)
}

/// The level's two lights on a facing (`minecraft_mix_light`): a floor of 0.4, the rest from the
/// lights at (0.2, 1, -0.7) and (-0.2, 1, 0.7).
fn shade(normal: [f32; 3]) -> f32 {
    let n = normalize(normal);
    let l0 = normalize([0.2, 1.0, -0.7]);
    let l1 = normalize([-0.2, 1.0, 0.7]);
    let dot = |l: [f32; 3]| (l[0] * n[0] + l[1] * n[1] + l[2] * n[2]).max(0.0);
    ((dot(l0) + dot(l1)) * 0.6 + 0.4).min(1.0)
}

/// One quad in the view: corners, texture coordinates on its page, colour.
struct Quad {
    tex: HandTex,
    corners: [Vertex; 4],
    depth: f32,
}

/// What the hand needs to be drawn.
pub struct Inputs<'a> {
    pub shown: &'a Shown,
    pub models: &'a ModelData,
    pub blocks: &'a Atlas,
    pub items: &'a Atlas,
    /// The player model's layer (wide or slim arms) and the skin page's size against its own.
    pub arm: Option<&'a Layer>,
    pub skin_scale: [f32; 2],
    /// The colour of each tint index of an item.
    pub tints: &'a dyn Fn(&str) -> Vec<[f32; 3]>,
    /// The light where the eyes are, as `block * 16 + sky`.
    pub light: f32,
}

/// The hand's triangles, by texture, back to front.
pub fn vertices(inputs: &Inputs) -> Vec<(HandTex, Vec<Vertex>)> {
    let mut quads = Vec::new();
    match &inputs.shown.item {
        Some(name) => item_quads(inputs, name, &mut quads),
        None => arm_quads(inputs, &mut quads),
    }
    quads.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    // Runs of one texture, in order, so the back-to-front order holds across textures.
    let mut out: Vec<(HandTex, Vec<Vertex>)> = Vec::new();
    for q in quads {
        let c = q.corners;
        let tri = [c[0], c[1], c[2], c[0], c[2], c[3]];
        match out.last_mut() {
            Some((tex, v)) if *tex == q.tex => v.extend(tri),
            _ => out.push((q.tex, tri.to_vec())),
        }
    }
    out
}

fn item_quads(inputs: &Inputs, name: &str, quads: &mut Vec<Quad>) {
    let Some(item) = inputs.models.items.iter().find(|i| i.id == name) else {
        return;
    };
    let Some(model) = item
        .models
        .first()
        .and_then(|(_, m)| inputs.models.models.get(*m as usize))
    else {
        return;
    };
    let pose = match &model.first_person {
        Some(t) => display(t.translation, t.rotation, t.scale),
        None => display([0.0; 3], [0.0; 3], [1.0; 3]),
    };
    let m = inputs.shown.transform.mul(&pose);
    let tints = (inputs.tints)(name);
    for quad in &model.quads {
        let (atlas, sprite, is_block) = match quad.sprite {
            SpriteRef::Blocks(i) => (inputs.blocks, usize::from(i), true),
            SpriteRef::Items(i) => (inputs.items, usize::from(i), false),
            SpriteRef::Missing => (inputs.blocks, 0, true),
        };
        let Some(s) = atlas.sprites.get(sprite) else {
            continue;
        };
        let (pw, ph) = atlas.sizes[s.page];
        let [sx, sy] = s.frames.first().map_or([0, 0], |f| f.1);
        let tint = usize::try_from(quad.tint)
            .ok()
            .and_then(|i| tints.get(i).copied())
            .unwrap_or([1.0; 3]);
        let normal = quad.facing().normal().map(|c| c as f32);
        let light = shade(m.direction(normal));
        let colour = [
            tint[0] * light,
            tint[1] * light,
            tint[2] * light,
            inputs.light,
        ];
        let corner = |i: usize| {
            let p = quad.positions[i].map(|c| f32::from(c) / FIXED_ONE);
            let [u, v] = quad.uvs[i].map(|c| f32::from(c) / FIXED_ONE);
            Vertex {
                position: m.point(p),
                uv: [
                    (sx as f32 + u * s.width as f32) / pw as f32,
                    1.0 - (sy as f32 + v * s.height as f32) / ph as f32,
                ],
                colour,
            }
        };
        let corners = [0, 1, 2, 3].map(corner);
        let depth = corners.iter().map(|c| c.position[2]).sum::<f32>();
        let tex = if is_block {
            HandTex::Blocks(s.page)
        } else {
            HandTex::Items(s.page)
        };
        quads.push(Quad {
            tex,
            corners,
            depth,
        });
    }
}

/// The right arm and its sleeve, posed as the game poses them for the hand: at rest, tilted out
/// by 0.1 radians.
fn arm_quads(inputs: &Inputs, quads: &mut Vec<Quad>) {
    let Some(layer) = inputs.arm else {
        return;
    };
    let Some(arm) = layer.parts.iter().position(|p| p.path == "/right_arm") else {
        return;
    };
    let part_matrix = |i: usize, z_rot: f32| {
        let p = &layer.parts[i];
        let [x, y, z] = p.position;
        let [rx, ry, rz] = p.rotation;
        Mat4::translate(x / 16.0, y / 16.0, z / 16.0)
            .mul(&Mat4::rotate(2, (rz + z_rot).to_degrees()))
            .mul(&Mat4::rotate(1, ry.to_degrees()))
            .mul(&Mat4::rotate(0, rx.to_degrees()))
            .mul(&Mat4::scale(p.scale[0], p.scale[1], p.scale[2]))
    };
    let arm_m = inputs.shown.transform.mul(&part_matrix(arm, 0.1));
    let mut parts = vec![(arm, arm_m)];
    for (i, p) in layer.parts.iter().enumerate() {
        if p.parent == Some(arm as u16) && p.path == "/right_arm/right_sleeve" {
            parts.push((i, arm_m.mul(&part_matrix(i, 0.0))));
        }
    }
    let [su, sv] = inputs.skin_scale;
    for (i, m) in parts {
        for face in &layer.parts[i].faces {
            let light = shade(m.direction(face.normal));
            let colour = [light, light, light, inputs.light];
            let corner = |v: &[f32; 5]| Vertex {
                position: m.point([v[0] / 16.0, v[1] / 16.0, v[2] / 16.0]),
                uv: [v[3] * su, 1.0 - v[4] * sv],
                colour,
            };
            let corners = [0, 1, 2, 3].map(|k| corner(&face.vertices[k]));
            let depth = corners.iter().map(|c| c.position[2]).sum::<f32>();
            quads.push(Quad {
                tex: HandTex::Skin,
                corners,
                depth,
            });
        }
    }
}

/// This frame's buffers, in drawing order, and the last few frames' still held.
#[derive(Default)]
pub struct HandDraw {
    ring: VecDeque<Vec<(HandTex, buffer::Info)>>,
    /// A square far out in the hand's view, covering it, drawn into the depth buffer only: the
    /// world's depths behind the hand are reset to far, so the hand's own faces are ordered by
    /// depth (a flat item's many thin edges can't be ordered by sorting alone).
    reset: Option<buffer::Info>,
}

impl HandDraw {
    /// Makes this frame's buffers; not within a frame.
    pub fn prepare(&mut self, runs: Vec<(HandTex, Vec<Vertex>)>, attributes: &attrib::Info) {
        if self.reset.is_none() {
            // 40 blocks out, just over the 70 degree view there (a tenth more each way, for the
            // bob and the eyes' offset), keeping the corners near the view (a 200-block square
            // was suspected of being dropped by the GPU; unconfirmed, as the alpha test was also
            // throwing the square away then).
            let half_h = 40.0 * 35.0f32.to_radians().tan() * 1.1;
            let half_w = half_h * 400.0 / 240.0;
            let corner = |x: f32, y: f32| Vertex {
                position: [x, y, -40.0],
                uv: [0.0, 0.0],
                colour: [0.0, 0.0, 0.0, 0.0],
            };
            let (a, b, c, d) = (
                corner(-half_w, -half_h),
                corner(half_w, -half_h),
                corner(half_w, half_h),
                corner(-half_w, half_h),
            );
            let mut linear = Vec::with_capacity_in(6, LinearAllocator);
            linear.extend_from_slice(&[a, b, c, a, c, d]);
            let mut info = buffer::Info::new();
            if info
                .add(
                    buffer::Buffer::new_in_linear(linear),
                    attributes.permutation(),
                )
                .is_ok()
            {
                self.reset = Some(info);
            }
        }
        let mut frame = Vec::new();
        for (tex, vertices) in runs {
            let mut linear = Vec::with_capacity_in(vertices.len(), LinearAllocator);
            linear.extend_from_slice(&vertices);
            let mut info = buffer::Info::new();
            if info
                .add(
                    buffer::Buffer::new_in_linear(linear),
                    attributes.permutation(),
                )
                .is_ok()
            {
                frame.push((tex, info));
            }
        }
        self.ring.push_back(frame);
        while self.ring.len() > 3 {
            self.ring.pop_front();
        }
    }

    /// The square that resets the depth behind the hand (made with the first buffers).
    pub fn reset(&self) -> Option<&buffer::Info> {
        self.reset.as_ref()
    }

    pub fn current(&self) -> &[(HandTex, buffer::Info)] {
        self.ring.back().map_or(&[], Vec::as_slice)
    }
}
