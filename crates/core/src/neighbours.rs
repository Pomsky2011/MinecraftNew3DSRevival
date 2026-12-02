//! How a block reacts to its neighbours (DESIGN.md §13, 2026-12-02): when a block next to it is placed
//! or broken, the game asks each of the six blocks round it to update its shape for that side
//! (`BlockState.updateShape`): stairs turn their corners, fences and panes connect, and so on. Block
//! families are written out here, one at a time, each checked against the game's own result on random
//! neighbourhoods (`tests/settle_vanilla.rs`).

use crate::block::{BlockTable, Face, StateId};
use crate::physics::Blocks;
use crate::placement::{clockwise, face_name, face_named, set};
use crate::shapes::ShapeTable;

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

fn name_of(table: &BlockTable, state: StateId) -> &str {
    table.name(table.block_of(state))
}

fn is_fence(table: &BlockTable, state: StateId) -> bool {
    name_of(table, state).ends_with("_fence")
}

fn is_gate(table: &BlockTable, state: StateId) -> bool {
    name_of(table, state).ends_with("_fence_gate")
}

fn is_wall(table: &BlockTable, state: StateId) -> bool {
    name_of(table, state).ends_with("_wall")
}

/// Panes and bars (the game's `IronBarsBlock`).
fn is_pane(table: &BlockTable, state: StateId) -> bool {
    let name = name_of(table, state);
    name.ends_with("glass_pane") || name.ends_with("_bars")
}

/// Blocks that never count as solid for a connection even if they have a full face
/// (`Block.isExceptionForConnection`).
fn connection_exception(table: &BlockTable, state: StateId) -> bool {
    let name = name_of(table, state);
    name.ends_with("_leaves")
        || name.ends_with("shulker_box")
        || matches!(
            name,
            "minecraft:barrier"
                | "minecraft:carved_pumpkin"
                | "minecraft:jack_o_lantern"
                | "minecraft:melon"
                | "minecraft:pumpkin"
        )
}

/// Whether the gate is open along `dir`, the way it joins a fence or wall from there
/// (`FenceGateBlock.connectsToDirection`).
fn gate_connects(table: &BlockTable, gate: StateId, dir: Face) -> bool {
    facing(table, gate).is_some_and(|f| !across(f, clockwise(dir)))
}

/// Whether a fence joins the block `other` that lies in direction `dir` from it
/// (`FenceBlock.connectsTo`); wooden fences and the nether brick one don't join each other.
fn fence_connects(
    table: &BlockTable,
    shapes: &ShapeTable,
    fence: StateId,
    other: StateId,
    dir: Face,
) -> bool {
    let back = dir.opposite();
    let same = is_fence(table, other)
        && (name_of(table, other) == "minecraft:nether_brick_fence")
            == (name_of(table, fence) == "minecraft:nether_brick_fence");
    let gate = is_gate(table, other) && gate_connects(table, other, back);
    (!connection_exception(table, other) && shapes.sturdy(other, back)) || same || gate
}

/// Whether panes and bars join the block `other` in direction `dir` (`IronBarsBlock.attachsTo`).
fn pane_connects(table: &BlockTable, shapes: &ShapeTable, other: StateId, dir: Face) -> bool {
    (!connection_exception(table, other) && shapes.sturdy(other, dir.opposite()))
        || is_pane(table, other)
        || is_wall(table, other)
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
    shapes: &ShapeTable,
    state: StateId,
    pos: Pos,
    dir: Face,
    blocks: &dyn Blocks,
) -> StateId {
    if !horizontal(dir) {
        return state;
    }
    if is_stairs(table, state) {
        let shape = stairs_shape(table, state, pos, blocks);
        return set(table, state, "shape", shape).unwrap_or(state);
    }
    if is_gate(table, state) {
        // A gate sinks into a wall on either side of it (across the way it faces).
        let Some(f) = facing(table, state) else {
            return state;
        };
        if across(f, clockwise(f)) && !across(clockwise(f), dir) {
            let wall = |d: Face| {
                let p = at(pos, d);
                blocks
                    .state(p.0, p.1, p.2)
                    .is_some_and(|s| is_wall(table, s))
            };
            let in_wall = wall(dir) || wall(dir.opposite());
            return set(
                table,
                state,
                "in_wall",
                if in_wall { "true" } else { "false" },
            )
            .unwrap_or(state);
        }
        return state;
    }
    let fence = is_fence(table, state);
    if fence || is_pane(table, state) {
        let p = at(pos, dir);
        let Some(other) = blocks.state(p.0, p.1, p.2) else {
            return state;
        };
        let joins = if fence {
            fence_connects(table, shapes, state, other, dir)
        } else {
            pane_connects(table, shapes, other, dir)
        };
        return set(
            table,
            state,
            face_name(dir),
            if joins { "true" } else { "false" },
        )
        .unwrap_or(state);
    }
    state
}

/// `state` at `pos` with all six neighbours' influence applied, in the game's order
/// (`Block.updateFromNeighbourShapes`).
pub fn settle(
    table: &BlockTable,
    shapes: &ShapeTable,
    state: StateId,
    pos: Pos,
    blocks: &dyn Blocks,
) -> StateId {
    UPDATE_ORDER.into_iter().fold(state, |s, dir| {
        update_shape(table, shapes, s, pos, dir, blocks)
    })
}
