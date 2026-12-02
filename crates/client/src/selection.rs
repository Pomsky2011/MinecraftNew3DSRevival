//! Marking the block aimed at (DESIGN.md §13, 2026-12-02): either a thin dark outline round its
//! shape, as the game has it, or its shape tinted white (`outline = dark` or `white` in
//! `controls.txt`). Rebuilt every frame from the shape's boxes, as thin ribbons that face the
//! camera for the outline and as the boxes' faces for the tint, a hair larger than the block.

use std::collections::VecDeque;

use citro3d::{attrib, buffer};
use ctru::linear::LinearAllocator;
use lcer_core::shapes::Box6;

use crate::controls::Outline;
use crate::viewer::{FULL_LIGHT, Vertex};

/// How far the boxes are grown, so the marks aren't lost in the block's own faces.
const GROW: f64 = 0.002;

fn vertex(position: [f32; 3], colour: [f32; 4]) -> Vertex {
    Vertex {
        position,
        uv: [0.0, 0.0],
        colour,
    }
}

/// The twelve edges of a box, as pairs of corners.
fn edges(b: &[f64; 6]) -> Vec<([f64; 3], [f64; 3])> {
    let corner = |i: usize| {
        [
            if i & 1 == 0 { b[0] } else { b[3] },
            if i & 2 == 0 { b[1] } else { b[4] },
            if i & 4 == 0 { b[2] } else { b[5] },
        ]
    };
    let mut out = Vec::new();
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                out.push((corner(i), corner(i | bit)));
            }
        }
    }
    out
}

/// The outline as ribbons: each edge a flat strip across the line of sight, as wide on the screen
/// whatever the distance. `boxes` are in the same coordinates as the camera `eye`.
pub fn outline_vertices(boxes: &[Box6], eye: [f64; 3]) -> Vec<Vertex> {
    let mut out = Vec::new();
    let colour = [0.0, 0.0, 0.0, 0.4];
    for b in boxes {
        let grown = [
            b[0] - GROW,
            b[1] - GROW,
            b[2] - GROW,
            b[3] + GROW,
            b[4] + GROW,
            b[5] + GROW,
        ];
        for (a, c) in edges(&grown) {
            let along = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let mid = [
                (a[0] + c[0]) / 2.0 - eye[0],
                (a[1] + c[1]) / 2.0 - eye[1],
                (a[2] + c[2]) / 2.0 - eye[2],
            ];
            let distance = (mid[0] * mid[0] + mid[1] * mid[1] + mid[2] * mid[2]).sqrt();
            // Across both the edge and the line of sight.
            let mut side = [
                along[1] * mid[2] - along[2] * mid[1],
                along[2] * mid[0] - along[0] * mid[2],
                along[0] * mid[1] - along[1] * mid[0],
            ];
            let length = (side[0] * side[0] + side[1] * side[1] + side[2] * side[2]).sqrt();
            if length < 1e-9 {
                continue;
            }
            // About 2.5 pixels on the 3DS's top screen at the game's field of view.
            let half = (0.0064 * distance).max(0.002) / length;
            side = side.map(|v| v * half);
            let p = |q: [f64; 3], s: f64| {
                [
                    (q[0] + side[0] * s) as f32,
                    (q[1] + side[1] * s) as f32,
                    (q[2] + side[2] * s) as f32,
                ]
            };
            let (a1, a2, c1, c2) = (p(a, 1.0), p(a, -1.0), p(c, 1.0), p(c, -1.0));
            for position in [a1, a2, c2, a1, c2, c1] {
                out.push(vertex(position, colour));
            }
        }
    }
    out
}

/// The shape tinted: each box's six faces.
pub fn tint_vertices(boxes: &[Box6]) -> Vec<Vertex> {
    let mut out = Vec::new();
    let colour = [1.0, 1.0, 1.0, 0.3];
    for b in boxes {
        let (lo, hi) = (
            [b[0] - GROW, b[1] - GROW, b[2] - GROW].map(|v| v as f32),
            [b[3] + GROW, b[4] + GROW, b[5] + GROW].map(|v| v as f32),
        );
        let corner = |i: usize| {
            [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ]
        };
        // Each face as four corners (indexes into the eight).
        for quad in [
            [0, 2, 6, 4],
            [1, 5, 7, 3],
            [0, 4, 5, 1],
            [2, 3, 7, 6],
            [0, 1, 3, 2],
            [4, 6, 7, 5],
        ] {
            for i in [0, 1, 2, 0, 2, 3] {
                out.push(vertex(corner(quad[i]), colour));
            }
        }
    }
    out
}

/// The vertices of the mark for `style`.
pub fn vertices(style: Outline, boxes: &[Box6], eye: [f64; 3]) -> Vec<Vertex> {
    match style {
        Outline::Dark => outline_vertices(boxes, eye),
        Outline::White => tint_vertices(boxes),
    }
}

/// The mark on the GPU: a buffer made each frame, the last few kept in case the GPU is still
/// drawing them.
#[derive(Default)]
pub struct Mark {
    ring: VecDeque<buffer::Info>,
    /// Whether the newest buffer has anything to draw.
    shown: bool,
}

impl Mark {
    /// Makes this frame's buffer; not within a frame.
    pub fn prepare(&mut self, vertices: &[Vertex], attributes: &attrib::Info) {
        self.shown = false;
        if vertices.is_empty() {
            return;
        }
        let mut linear = Vec::with_capacity_in(vertices.len(), LinearAllocator);
        linear.extend_from_slice(vertices);
        let mut info = buffer::Info::new();
        if info
            .add(
                buffer::Buffer::new_in_linear(linear),
                attributes.permutation(),
            )
            .is_ok()
        {
            self.ring.push_back(info);
            self.shown = true;
            while self.ring.len() > 3 {
                self.ring.pop_front();
            }
        }
    }

    /// The buffer to draw this frame, if there is one.
    pub fn current(&self) -> Option<&buffer::Info> {
        self.shown.then(|| self.ring.back()).flatten()
    }
}

/// The light code of full brightness (the mark isn't lit).
pub const LIT: f32 = FULL_LIGHT;
