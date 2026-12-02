//! Which block a player is pointing at (DESIGN.md §13, 2026-12-02): a ray from the eye along the
//! view, through the blocks it crosses in order, clipped against each block's outline (and its
//! interaction shape, which can say which face is hit), as the game's `BlockGetter.clip` does it.
//! Checked against the game's own on thousands of rays (`tests/raycast_vanilla.rs`).

use crate::block::{Face, StateId};
use crate::shapes::{Box6, ShapeTable};

/// What a ray hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The block.
    pub block: (i32, i32, i32),
    /// The face of it that was hit.
    pub face: Face,
    /// Where, in world coordinates.
    pub location: [f64; 3],
    /// Whether the ray began inside the block's shape.
    pub inside: bool,
}

fn normal(face: Face) -> [f64; 3] {
    match face {
        Face::Down => [0.0, -1.0, 0.0],
        Face::Up => [0.0, 1.0, 0.0],
        Face::North => [0.0, 0.0, -1.0],
        Face::South => [0.0, 0.0, 1.0],
        Face::West => [-1.0, 0.0, 0.0],
        Face::East => [1.0, 0.0, 0.0],
    }
}

fn opposite(face: Face) -> Face {
    match face {
        Face::Down => Face::Up,
        Face::Up => Face::Down,
        Face::North => Face::South,
        Face::South => Face::North,
        Face::West => Face::East,
        Face::East => Face::West,
    }
}

/// `Direction.getApproximateNearest`: the face whose normal the vector points most along (north if
/// it points along none), in single precision as the game's.
fn nearest(v: [f64; 3]) -> Face {
    let v = v.map(|c| c as f32);
    let mut best = Face::North;
    let mut best_dot = f32::from_bits(1);
    for face in [
        Face::Down,
        Face::Up,
        Face::North,
        Face::South,
        Face::West,
        Face::East,
    ] {
        let n = normal(face).map(|c| c as f32);
        let dot = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
        if dot > best_dot {
            best_dot = dot;
            best = face;
        }
    }
    best
}

/// A clip result before it has its block's place put on: the face, the place, whether inside.
struct Clip {
    face: Face,
    location: [f64; 3],
    inside: bool,
}

/// `AABB.clipPoint`: whether the ray reaches the plane `plane` of an axis within the box's other two
/// ranges and nearer than `best`, and where along the ray.
#[allow(clippy::too_many_arguments)]
fn clip_plane(
    best: &mut f64,
    face: &mut Option<Face>,
    (d, e, f): (f64, f64, f64),
    plane: f64,
    (low_a, high_a): (f64, f64),
    (low_b, high_b): (f64, f64),
    hit: Face,
    (l, m, n): (f64, f64, f64),
) {
    let t = (plane - l) / d;
    let a = m + t * e;
    let b = n + t * f;
    if 0.0 < t
        && t < *best
        && low_a - 1.0E-7 < a
        && a < high_a + 1.0E-7
        && low_b - 1.0E-7 < b
        && b < high_b + 1.0E-7
    {
        *best = t;
        *face = Some(hit);
    }
}

/// `AABB.getDirection`: the faces of one box (already in world coordinates) the ray could enter by.
fn clip_box(b: &Box6, from: [f64; 3], delta: [f64; 3], best: &mut f64, face: &mut Option<Face>) {
    let [min_x, min_y, min_z, max_x, max_y, max_z] = *b;
    let [j, k, l] = delta;
    if j > 1.0E-7 {
        clip_plane(
            best,
            face,
            (j, k, l),
            min_x,
            (min_y, max_y),
            (min_z, max_z),
            Face::West,
            (from[0], from[1], from[2]),
        );
    } else if j < -1.0E-7 {
        clip_plane(
            best,
            face,
            (j, k, l),
            max_x,
            (min_y, max_y),
            (min_z, max_z),
            Face::East,
            (from[0], from[1], from[2]),
        );
    }
    if k > 1.0E-7 {
        clip_plane(
            best,
            face,
            (k, l, j),
            min_y,
            (min_z, max_z),
            (min_x, max_x),
            Face::Down,
            (from[1], from[2], from[0]),
        );
    } else if k < -1.0E-7 {
        clip_plane(
            best,
            face,
            (k, l, j),
            max_y,
            (min_z, max_z),
            (min_x, max_x),
            Face::Up,
            (from[1], from[2], from[0]),
        );
    }
    if l > 1.0E-7 {
        clip_plane(
            best,
            face,
            (l, j, k),
            min_z,
            (min_x, max_x),
            (min_y, max_y),
            Face::North,
            (from[2], from[0], from[1]),
        );
    } else if l < -1.0E-7 {
        clip_plane(
            best,
            face,
            (l, j, k),
            max_z,
            (min_x, max_x),
            (min_y, max_y),
            Face::South,
            (from[2], from[0], from[1]),
        );
    }
}

/// `VoxelShape.clip`: a ray against a block's shape (`shape` within the block at `block`).
fn clip_shape(
    shape: &[Box6],
    block: (i32, i32, i32),
    from: [f64; 3],
    to: [f64; 3],
) -> Option<Clip> {
    if shape.is_empty() {
        return None;
    }
    let delta = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    if delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2] < 1.0E-7 {
        return None;
    }
    // A ray that begins inside the shape hits where it begins (a thousandth along, to be clear of
    // the surface), from the side it came from.
    let start = [0, 1, 2].map(|i| from[i] + delta[i] * 0.001);
    let local = [
        start[0] - f64::from(block.0),
        start[1] - f64::from(block.1),
        start[2] - f64::from(block.2),
    ];
    if shape
        .iter()
        .any(|b| (0..3).all(|i| b[i] <= local[i] && local[i] < b[i + 3]))
    {
        return Some(Clip {
            face: opposite(nearest(delta)),
            location: start,
            inside: true,
        });
    }
    let (ox, oy, oz) = (f64::from(block.0), f64::from(block.1), f64::from(block.2));
    let mut best = 1.0;
    let mut face = None;
    for b in shape {
        let world = [
            b[0] + ox,
            b[1] + oy,
            b[2] + oz,
            b[3] + ox,
            b[4] + oy,
            b[5] + oz,
        ];
        clip_box(&world, from, delta, &mut best, &mut face);
    }
    face.map(|face| Clip {
        face,
        location: [0, 1, 2].map(|i| from[i] + best * delta[i]),
        inside: false,
    })
}

/// `Mth.sign`.
fn sign(v: f64) -> i32 {
    if v == 0.0 {
        0
    } else if v > 0.0 {
        1
    } else {
        -1
    }
}

/// `Mth.frac`.
fn frac(v: f64) -> f64 {
    v - v.floor()
}

/// The first thing the ray from `from` to `to` hits, if anything: of the blocks of `state_at` (none
/// for a place that isn't loaded, which has nothing to hit) with the shapes of `shapes`.
pub fn clip(
    from: [f64; 3],
    to: [f64; 3],
    state_at: impl Fn(i32, i32, i32) -> Option<StateId>,
    shapes: &ShapeTable,
) -> Option<Hit> {
    let test = |x: i32, y: i32, z: i32| -> Option<Hit> {
        let state = state_at(x, y, z)?;
        let outline = shapes.outline(state, x, z);
        let clip = clip_shape(&outline, (x, y, z), from, to)?;
        // An interaction shape nearer than the outline's hit says which face it is.
        let mut face = clip.face;
        if let Some(over) = clip_shape(shapes.interaction(state), (x, y, z), from, to) {
            let dist = |p: [f64; 3]| (0..3).map(|i| (p[i] - from[i]).powi(2)).sum::<f64>();
            if dist(over.location) < dist(clip.location) {
                face = over.face;
            }
        }
        Some(Hit {
            block: (x, y, z),
            face,
            location: clip.location,
            inside: clip.inside,
        })
    };

    if from == to {
        return None;
    }
    // The ray a hair longer each way, so a hit exactly at an end isn't lost to rounding.
    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
    let end = [0, 1, 2].map(|i| lerp(-1.0E-7, to[i], from[i]));
    let start = [0, 1, 2].map(|i| lerp(-1.0E-7, from[i], to[i]));
    let mut cell = start.map(|c| c.floor() as i32);
    if let Some(hit) = test(cell[0], cell[1], cell[2]) {
        return Some(hit);
    }
    let delta = [0, 1, 2].map(|i| end[i] - start[i]);
    let step = delta.map(sign);
    let per = [0, 1, 2].map(|i| {
        if step[i] == 0 {
            f64::MAX
        } else {
            f64::from(step[i]) / delta[i]
        }
    });
    let mut next = [0, 1, 2].map(|i| {
        per[i]
            * if step[i] > 0 {
                1.0 - frac(start[i])
            } else {
                frac(start[i])
            }
    });
    while next[0] <= 1.0 || next[1] <= 1.0 || next[2] <= 1.0 {
        let axis = if next[0] < next[1] {
            if next[0] < next[2] { 0 } else { 2 }
        } else if next[1] < next[2] {
            1
        } else {
            2
        };
        cell[axis] += step[axis];
        next[axis] += per[axis];
        if let Some(hit) = test(cell[0], cell[1], cell[2]) {
            return Some(hit);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{ShapeBuilder, StateShape};

    /// A table of two states: 0 air (no shape), 1 a full block, 2 a bottom slab.
    fn table() -> ShapeTable {
        let mut b = ShapeBuilder::new(3);
        let full = b.shape(vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
        let slab = b.shape(vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]);
        for (state, outline) in [(1, full), (2, slab)] {
            b.set(
                StateId(state),
                StateShape {
                    outline,
                    interaction: 0,
                    offset: [0.0; 3],
                    moves: false,
                    sturdy: 0,
                    wall_post: false,
                    replaceable: false,
                },
            );
        }
        b.finish()
    }

    fn world(x: i32, y: i32, z: i32) -> Option<StateId> {
        Some(StateId(match (x, y, z) {
            (3, 0, 0) => 1,
            (5, 0, 0) => 2,
            _ => 0,
        }))
    }

    #[test]
    fn a_ray_along_x_hits_the_west_face_of_a_block() {
        let hit = clip([0.5, 0.5, 0.5], [6.5, 0.5, 0.5], world, &table()).unwrap();
        assert_eq!(hit.block, (3, 0, 0));
        assert_eq!(hit.face, Face::West);
        assert_eq!(hit.location, [3.0, 0.5, 0.5]);
        assert!(!hit.inside);
    }

    #[test]
    fn a_ray_over_a_slab_passes_above_it_and_one_into_it_hits_it() {
        let t = table();
        // At height 0.75 it clears the slab (and the block at 3 is out of its way in z).
        assert!(clip([4.2, 0.75, 0.5], [9.0, 0.75, 0.5], world, &t).is_none());
        let hit = clip([4.2, 0.25, 0.5], [9.0, 0.25, 0.5], world, &t).unwrap();
        assert_eq!((hit.block, hit.face), ((5, 0, 0), Face::West));
    }

    #[test]
    fn a_ray_down_onto_a_slab_hits_its_top_half_way_up() {
        let hit = clip([5.5, 3.0, 0.5], [5.5, -2.0, 0.5], world, &table()).unwrap();
        assert_eq!((hit.block, hit.face), ((5, 0, 0), Face::Up));
        assert_eq!(hit.location, [5.5, 0.5, 0.5]);
    }

    #[test]
    fn a_ray_that_begins_inside_a_block_hits_where_it_is() {
        let hit = clip([3.5, 0.5, 0.5], [3.5, 5.0, 0.5], world, &table()).unwrap();
        assert!(hit.inside);
        assert_eq!(hit.block, (3, 0, 0));
        // It came from below going up, so the face is the underside.
        assert_eq!(hit.face, Face::Down);
    }

    #[test]
    fn a_ray_that_goes_nowhere_or_hits_nothing_gives_none() {
        let t = table();
        assert!(clip([0.5; 3], [0.5; 3], world, &t).is_none());
        assert!(clip([0.5, 0.5, 0.5], [0.5, 9.0, 0.5], world, &t).is_none());
    }

    #[test]
    fn the_nearest_of_several_blocks_wins() {
        let hit = clip([9.5, 0.25, 0.5], [0.5, 0.25, 0.5], world, &table()).unwrap();
        assert_eq!((hit.block, hit.face), ((5, 0, 0), Face::East));
    }
}
