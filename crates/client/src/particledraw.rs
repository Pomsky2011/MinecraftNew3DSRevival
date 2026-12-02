//! Drawing the bits of broken blocks (`core::particles`): each a square facing the camera, a
//! quarter of its block's particle texture, lit by the light where it is, in the world's own
//! program with the cutout state. The buffers are made each frame, by atlas page, and the last
//! few kept while the GPU may still be drawing them.

use std::collections::{BTreeMap, VecDeque};

use citro3d::attrib;
use citro3d::buffer;
use ctru::linear::LinearAllocator;
use lcer_assets::modeldata::SpriteRef;
use lcer_core::light::Light;
use lcer_core::particles::Particle;
use lcer_core::physics::Blocks;

use crate::data::Atlas;
use crate::viewer::Vertex;
use crate::world::{Assets, ChunkBlocks};

/// What the camera is like this frame.
pub struct View {
    /// The world less the view's origin, which the world's vertices are made relative to.
    pub origin: [i32; 2],
    /// Its right and up, as unit vectors.
    pub right: [f32; 3],
    pub up: [f32; 3],
    /// How far through the tick the frame is drawn.
    pub partial: f32,
}

/// The light code (`block * 16 + sky`) for a particle at (`x`, `y`, `z`): the light there, with the
/// block's own glow; if that is nothing at all, its block's (`TerrainParticle.getLightColor`).
fn light_code(
    blocks: &ChunkBlocks,
    light: &Light,
    assets: &Assets,
    at: (i32, i32, i32),
    home: (i32, i32, i32),
) -> f32 {
    let at_place = |(x, y, z): (i32, i32, i32)| {
        let sky = light.sky(x, y, z)?;
        let block = light.block(x, y, z)?;
        let glow = blocks
            .state(x, y, z)
            .map_or(0, |s| assets.table().light_emission(s));
        Some((sky, block.max(glow)))
    };
    let (sky, block) = match at_place(at) {
        Some((0, 0)) | None => at_place(home).unwrap_or((0, 0)),
        Some(found) => found,
    };
    f32::from(block) * 16.0 + f32::from(sky)
}

/// The six vertices of every particle, by atlas page.
pub fn vertices(
    particles: &[Particle],
    view: &View,
    assets: &Assets,
    atlas: &Atlas,
    blocks: &ChunkBlocks,
    light: &Light,
) -> BTreeMap<usize, Vec<Vertex>> {
    let mut out: BTreeMap<usize, Vec<Vertex>> = BTreeMap::new();
    for p in particles {
        let sprite = match assets.states().particle(p.state) {
            SpriteRef::Blocks(i) => usize::from(i),
            SpriteRef::Missing => 0,
            SpriteRef::Items(_) => continue,
        };
        let Some(placement) = atlas.sprites.get(sprite) else {
            continue;
        };
        let (page_w, page_h) = atlas.sizes[placement.page];
        let [sx, sy] = placement.frames.first().map_or([0, 0], |f| f.1);
        let page_u = |f: f32| (sx as f32 + f * placement.width as f32) / page_w as f32;
        let page_v = |f: f32| 1.0 - (sy as f32 + f * placement.height as f32) / page_h as f32;
        let [u0, u1, v0, v1] = p.uvs();
        let lerp = |a: f64, b: f64| a + (b - a) * f64::from(view.partial);
        let world = [
            lerp(p.previous.x, p.position.x),
            lerp(p.previous.y, p.position.y),
            lerp(p.previous.z, p.position.z),
        ];
        let centre = [
            (world[0] - f64::from(view.origin[0])) as f32,
            world[1] as f32,
            (world[2] - f64::from(view.origin[1])) as f32,
        ];
        let at = (
            world[0].floor() as i32,
            world[1].floor() as i32,
            world[2].floor() as i32,
        );
        let code = light_code(blocks, light, assets, at, p.block);
        let [r, g, b] = p.colour;
        let corner = |cx: f32, cy: f32, u: f32, v: f32| Vertex {
            position: [0, 1, 2]
                .map(|i| centre[i] + (view.right[i] * cx + view.up[i] * cy) * p.size),
            uv: [page_u(u), page_v(v)],
            colour: [r, g, b, code],
        };
        // The game's corners and their texture corners, as two triangles.
        let a = corner(1.0, -1.0, u1, v1);
        let b2 = corner(1.0, 1.0, u1, v0);
        let c = corner(-1.0, 1.0, u0, v0);
        let d = corner(-1.0, -1.0, u0, v1);
        out.entry(placement.page)
            .or_default()
            .extend([a, b2, c, a, c, d]);
    }
    out
}

/// This frame's buffers, by page, and the last few frames' still held.
#[derive(Default)]
pub struct ParticleDraw {
    ring: VecDeque<Vec<(usize, buffer::Info)>>,
}

impl ParticleDraw {
    /// Makes this frame's buffers; not within a frame.
    pub fn prepare(&mut self, pages: BTreeMap<usize, Vec<Vertex>>, attributes: &attrib::Info) {
        let mut frame = Vec::new();
        for (page, vertices) in pages {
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
                frame.push((page, info));
            }
        }
        self.ring.push_back(frame);
        while self.ring.len() > 3 {
            self.ring.pop_front();
        }
    }

    /// This frame's buffers and their pages.
    pub fn current(&self) -> &[(usize, buffer::Info)] {
        self.ring.back().map_or(&[], Vec::as_slice)
    }
}
