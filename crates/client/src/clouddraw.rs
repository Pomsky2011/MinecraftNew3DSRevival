//! Drawing the clouds (DESIGN.md §13, 2026-12-02): the faces `lcer-core::clouds` picks, built into
//! triangles when the camera crosses into another cell (or goes above or below the layer), and drawn
//! with the sky, behind the world. The faces carry only their brightness and how far they fade; the
//! cloud's colour is a constant of the texture stage, so the day changing it rebuilds nothing.

use citro3d::math::Matrix4;
use citro3d::render::effect::CullMode;
use citro3d::{attrib, buffer, texenv};
use ctru::linear::LinearAllocator;
use lcer_core::clouds::{CELL_HEIGHT, CELL_SIZE, CloudGrid, Face, Level, Place, Side};

use crate::viewer::Vertex;

/// A face's four corners in a cell, in the game's order (a cell is one unit to a side here).
fn corners(side: Side) -> [[f32; 3]; 4] {
    match side {
        Side::Down => [
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
        ],
        Side::Up => [
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
        ],
        Side::North => [
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ],
        Side::South => [
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        Side::West => [
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
        ],
        Side::East => [
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
        ],
    }
}

/// How bright a face is: the underside darkest, the top full.
fn shade(side: Side) -> f32 {
    match side {
        Side::Down => 0.7,
        Side::Up => 1.0,
        Side::North | Side::South => 0.8,
        Side::West | Side::East => 0.9,
    }
}

/// One draw takes at most this many vertices, a multiple of 6.
const PER_DRAW: usize = 30_000;

/// What the faces were built for, to know when to build them again.
#[derive(PartialEq, Clone, Copy)]
struct Built {
    cell: (i32, i32),
    level: Level,
    radius: i32,
}

pub struct CloudDraw {
    grid: CloudGrid,
    /// The faces in draws of at most `PER_DRAW` vertices (the wrapper's range is a `u16`).
    shapes: Vec<buffer::Info>,
    /// The shapes before, kept a rebuild longer in case the GPU is still drawing them.
    retired: Vec<buffer::Info>,
    vertices: usize,
    built: Option<Built>,
    tint: texenv::TexEnv,
}

impl CloudDraw {
    pub fn new(grid: CloudGrid) -> CloudDraw {
        // The face's brightness and fade times the cloud's colour and alpha.
        let tint = texenv::TexEnv::new()
            .src(
                texenv::Mode::BOTH,
                texenv::Source::PrimaryColor,
                Some(texenv::Source::Constant),
                None,
            )
            .func(texenv::Mode::BOTH, texenv::CombineFunc::Modulate);
        CloudDraw {
            grid,
            shapes: Vec::new(),
            retired: Vec::new(),
            vertices: 0,
            built: None,
            tint,
        }
    }

    /// Where the camera is in the grid, for the frame about to be drawn.
    pub fn locate(&self, x: f64, z: f64, game_time: i64, partial: f32) -> Place {
        self.grid.locate(x, z, game_time, partial)
    }

    /// Builds the faces again if the camera has moved to another cell or across the layer. Not
    /// within a frame (it makes a buffer). `height` is the layer's bottom less the camera's height,
    /// `cloud_end` how far the clouds reach before they have faded away.
    pub fn prepare(
        &mut self,
        attributes: &attrib::Info,
        place: Place,
        height: f32,
        radius: i32,
        cloud_end: f32,
    ) {
        let level = Level::of(height);
        let want = Built {
            cell: (place.cell_x, place.cell_z),
            level,
            radius,
        };
        if self.built == Some(want) {
            return;
        }
        self.built = Some(want);
        let faces = self.grid.faces(place.cell_x, place.cell_z, radius, level);
        // Nearest first: the stencil lets the first face to reach a pixel keep it (see `draw`).
        let mut vertices: Vec<Vertex> = Vec::with_capacity(faces.len() * 6);
        for face in &faces {
            self.face(&mut vertices, face, place, cloud_end);
        }
        self.vertices = vertices.len();
        let mut shapes = Vec::new();
        for part in vertices.chunks(PER_DRAW) {
            let mut linear = Vec::with_capacity_in(part.len(), LinearAllocator);
            linear.extend_from_slice(part);
            let mut info = buffer::Info::new();
            if info
                .add(
                    buffer::Buffer::new_in_linear(linear),
                    attributes.permutation(),
                )
                .is_ok()
            {
                shapes.push(info);
            }
        }
        self.retired = std::mem::replace(&mut self.shapes, shapes);
    }

    fn face(&self, out: &mut Vec<Vertex>, face: &Face, place: Place, cloud_end: f32) {
        let shade = shade(face.side);
        // An inside face is drawn turned about (the game's `3 - corner`).
        let order: [usize; 4] = if face.inside {
            [3, 2, 1, 0]
        } else {
            [0, 1, 2, 3]
        };
        let corner = |i: usize| {
            let c = corners(face.side)[order[i]];
            let position = [
                (c[0] + face.x as f32) * CELL_SIZE,
                c[1] * CELL_HEIGHT,
                (c[2] + face.z as f32) * CELL_SIZE,
            ];
            // How far across the ground it is from the camera, for the fade to nothing at the
            // cloud's reach (the game's counts the height too, which with a layer far above the
            // ground and a short reach would fade every cloud away).
            let distance = ((position[0] - place.offset_x).powi(2)
                + (position[2] - place.offset_z).powi(2))
            .sqrt();
            let fade = 1.0 - (distance / cloud_end).clamp(0.0, 1.0);
            Vertex {
                position,
                uv: [0.0, 0.0],
                colour: [shade, shade, shade, fade],
            }
        };
        for i in [0, 1, 2, 0, 2, 3] {
            out.push(corner(i));
        }
    }

    /// The clouds for one eye, after the sky and before the world (no depth). `colour` is the
    /// cloud colour attribute (ARGB), and the layer sits `height` above the camera.
    #[allow(clippy::too_many_arguments)]
    pub fn draw<'f>(
        &'f self,
        frame: &mut citro3d::render::Frame<'f>,
        transform: citro3d::uniform::Index,
        eye: &Matrix4,
        turn: impl Fn(&mut Matrix4),
        place: Place,
        height: f32,
        colour: i32,
    ) {
        if self.shapes.is_empty() {
            return;
        }
        let alpha = ((colour as u32) >> 24) as f32 / 255.0;
        if alpha <= 0.0 {
            return;
        }
        let channel = |shift: u32| ((colour as u32) >> shift & 0xFF) as f32 / 255.0;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let constant =
            byte(alpha) << 24 | byte(channel(0)) << 16 | byte(channel(8)) << 8 | byte(channel(16));
        frame.set_cull_face(CullMode::None);
        // SAFETY: plain state calls within the frame.
        unsafe {
            citro3d_sys::C3D_AlphaTest(false, ctru_sys::GPU_GREATER, 0);
            citro3d_sys::C3D_AlphaBlend(
                ctru_sys::GPU_BLEND_ADD,
                ctru_sys::GPU_BLEND_ADD,
                ctru_sys::GPU_SRC_ALPHA,
                ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
                ctru_sys::GPU_ONE,
                ctru_sys::GPU_ZERO,
            );
        }
        frame.set_texenvs(&[self.tint.clone().color(constant)]);
        // Each pixel takes the nearest cloud face only, as the game's depth test makes it (looking
        // through several clouds would stack their alpha): the faces come nearest first, and the
        // first to draw a pixel marks it in the stencil so the rest are refused there.
        // SAFETY: plain state calls within the frame.
        unsafe {
            citro3d_sys::C3D_StencilTest(true, ctru_sys::GPU_EQUAL, 0, 0xFF, 0xFF);
            citro3d_sys::C3D_StencilOp(
                ctru_sys::GPU_STENCIL_KEEP,
                ctru_sys::GPU_STENCIL_KEEP,
                ctru_sys::GPU_STENCIL_INCR,
            );
        }
        let mut m = Matrix4::identity();
        // The layer's place about the camera (the cells are built from their own corner), then the
        // camera's turn.
        m.translate(-place.offset_x, height, -place.offset_z);
        turn(&mut m);
        frame.bind_vertex_uniform(transform, eye * m);
        for shape in &self.shapes {
            frame
                .draw_arrays(buffer::Primitive::Triangles, shape, None)
                .unwrap();
        }
        // SAFETY: a plain state call within the frame.
        unsafe { citro3d_sys::C3D_StencilTest(false, ctru_sys::GPU_ALWAYS, 0, 0xFF, 0x00) };
    }
}
