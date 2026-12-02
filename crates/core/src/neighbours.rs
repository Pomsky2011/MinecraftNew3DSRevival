//! How a block reacts to its neighbours (DESIGN.md §13, 2026-12-02): when a block next to it is placed
//! or broken, the game asks each of the six blocks round it to update its shape for that side
//! (`BlockState.updateShape`): stairs turn their corners, fences and panes connect, and so on. Block
//! families are written out here, one at a time, each checked against the game's own result on random
//! neighbourhoods (`tests/settle_vanilla.rs`).

use crate::block::{BlockTable, Face, StateId};
use crate::physics::Blocks;
use crate::placement::{clockwise, face_named, set};

/// A position in the world.
pub type Pos = (i32, i32, i32);

fn at(pos: Pos, face: Face) -> Pos {
    let (dx, dy, dz) = face.offset();
    (pos.0 + dx, pos.1 + dy, pos.2 + dz)
}

fn horizontal(face: Face) -> bool {
    !matches!(face, Face::Down | Face::Up)
}

fn counter_clockwise(face: Face) -> Face {
    clockwise(face).opposite()
}

/// The order the game applies the six neighbours' influence in (`Block.UPDATE_SHAPE_ORDER`).
pub const UPDATE_ORDER: [Face; 6] = [
    Face::West,
    Face::East,
    Face::North,
    Face::South,
    Face::Down,
    Face::Up,
];

fn facing(table: &BlockTable, state: StateId) -> Option<Face> {
    table.property(state, "facing").and_then(face_named)
}

fn is_stairs(table: &BlockTable, state: StateId) -> bool {
    table.name(table.block_of(state)).ends_with("_stairs")
}

/// Whether the stairs at `pos` may turn into a corner toward `dir`: not if the block there is
/// stairs facing the same way and on the same half.
fn can_take_shape(
    table: &BlockTable,
    state: StateId,
    pos: Pos,
    dir: Face,
    blocks: &dyn Blocks,
) -> bool {
    let Some(next) = blocks.state(at(pos, dir).0, at(pos, dir).1, at(pos, dir).2) else {
        return true;
    };
    !is_stairs(table, next)
        || facing(table, next) != facing(table, state)
        || table.property(next, "half") != table.property(state, "half")
}

/// The way the stairs next to `pos` in direction `dir` face, if they are stairs on `half`.
fn stairs_beside(
    table: &BlockTable,
    pos: Pos,
    dir: Face,
    half: Option<&str>,
    blocks: &dyn Blocks,
) -> Option<Face> {
    let p = at(pos, dir);
    let next = blocks
        .state(p.0, p.1, p.2)
        .filter(|s| is_stairs(table, *s))?;
    (table.property(next, "half") == half)
        .then(|| facing(table, next))
        .flatten()
}

fn across(a: Face, b: Face) -> bool {
    matches!(a, Face::North | Face::South) != matches!(b, Face::North | Face::South)
}

/// The shape stairs take from the stairs round them (`StairBlock.getStairsShape`): an outer corner if
/// the stairs ahead face across, an inner one if those behind do, unless the stairs beyond them would
/// make them the same.
fn stairs_shape(table: &BlockTable, state: StateId, pos: Pos, blocks: &dyn Blocks) -> &'static str {
    let Some(face) = facing(table, state) else {
        return "straight";
    };
    let half = table.property(state, "half");
    if let Some(other) = stairs_beside(table, pos, face, half, blocks)
        && across(other, face)
        && can_take_shape(table, state, pos, other.opposite(), blocks)
    {
        return if other == counter_clockwise(face) {
            "outer_left"
        } else {
            "outer_right"
        };
    }
    if let Some(other) = stairs_beside(table, pos, face.opposite(), half, blocks)
        && across(other, face)
        && can_take_shape(table, state, pos, other, blocks)
    {
        return if other == counter_clockwise(face) {
            "inner_left"
        } else {
            "inner_right"
        };
    }
    "straight"
}

/// `state` at `pos` after the neighbour in direction `dir` has changed (or been looked at): what
/// the game's `updateShape` gives, for the families written so far (the rest stay as they are).
pub fn update_shape(
    table: &BlockTable,
    state: StateId,
    pos: Pos,
    dir: Face,
    blocks: &dyn Blocks,
) -> StateId {
    if is_stairs(table, state) && horizontal(dir) {
        let shape = stairs_shape(table, state, pos, blocks);
        return set(table, state, "shape", shape).unwrap_or(state);
    }
    state
}

/// `state` at `pos` with all six neighbours' influence applied, in the game's order
/// (`Block.updateFromNeighbourShapes`).
pub fn settle(table: &BlockTable, state: StateId, pos: Pos, blocks: &dyn Blocks) -> StateId {
    UPDATE_ORDER
        .into_iter()
        .fold(state, |s, dir| update_shape(table, s, pos, dir, blocks))
}
