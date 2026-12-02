//! Chests joining into double chests (DESIGN.md §13, 2026-12-02). A chest's `type` says whether it is
//! alone or which half of a pair it is: the left half has its partner clockwise of the way it
//! faces, the right half counter-clockwise. Placing one beside a lone chest facing the same way
//! joins them; sneaking onto a lone chest's side takes its facing to join it; a lone chest joins a
//! half that points at it, and a half whose partner goes is alone again. Plain and trapped chests
//! join only their own kind; copper chests join any copper chest, waxed or not, the pair taking the
//! least oxidised kind. Checked against the game's own placements (`tests/chest_vanilla.rs`) and
//! neighbour updates (`tests/settle_vanilla.rs`).

use crate::block::{BlockId, BlockTable, Face, StateId};
use crate::physics::Blocks;
use crate::placement::{Context, clockwise, face_name, face_named, set};

/// A position in the world.
pub type Pos = (i32, i32, i32);

fn counter_clockwise(face: Face) -> Face {
    clockwise(face).opposite()
}

fn at(pos: Pos, face: Face) -> Pos {
    let (dx, dy, dz) = face.offset();
    (pos.0 + dx, pos.1 + dy, pos.2 + dz)
}

fn name(table: &BlockTable, state: StateId) -> &str {
    table.name(table.block_of(state))
}

fn is_copper(table: &BlockTable, state: StateId) -> bool {
    name(table, state).ends_with("copper_chest")
}

/// Whether `state` is a chest that pairs: one with a `type` of single, left or right.
pub fn is_chest(table: &BlockTable, state: StateId) -> bool {
    let n = name(table, state);
    (n == "minecraft:chest" || n == "minecraft:trapped_chest" || n.ends_with("copper_chest"))
        && table.property(state, "type").is_some()
}

/// Whether the chest `state` can pair with `other`: its own kind, or for copper any copper chest.
fn can_join(table: &BlockTable, state: StateId, other: StateId) -> bool {
    if !is_chest(table, other) {
        return false;
    }
    if is_copper(table, state) {
        is_copper(table, other)
    } else {
        table.block_of(state) == table.block_of(other)
    }
}

fn kind(table: &BlockTable, state: StateId) -> &str {
    table.property(state, "type").unwrap_or("single")
}

fn facing(table: &BlockTable, state: StateId) -> Option<Face> {
    table.property(state, "facing").and_then(face_named)
}

/// Which way the chest's partner is (or would be): clockwise of its facing for a left half,
/// counter-clockwise otherwise.
fn partner_side(table: &BlockTable, state: StateId) -> Option<Face> {
    let f = facing(table, state)?;
    Some(if kind(table, state) == "left" {
        clockwise(f)
    } else {
        counter_clockwise(f)
    })
}

fn other_half(kind: &str) -> &'static str {
    match kind {
        "left" => "right",
        "right" => "left",
        _ => "single",
    }
}

/// The facing of the lone chest at `pos + dir` that `state` could join, if there is one.
fn lone_partner(
    table: &BlockTable,
    state: StateId,
    pos: Pos,
    dir: Face,
    blocks: &dyn Blocks,
) -> Option<Face> {
    let p = at(pos, dir);
    let other = blocks.state(p.0, p.1, p.2)?;
    (can_join(table, state, other) && kind(table, other) == "single")
        .then(|| facing(table, other))
        .flatten()
}

/// The chest `placed` (as the item's rule placed it: facing away from the player, alone) as the
/// game places it at `pos`: joined to a lone chest beside it.
pub fn place(
    table: &BlockTable,
    placed: StateId,
    ctx: &Context,
    pos: Pos,
    blocks: &dyn Blocks,
) -> StateId {
    if !is_chest(table, placed) {
        return placed;
    }
    let Some(mut facing_now) = facing(table, placed) else {
        return placed;
    };
    let mut half = "single";
    let clicked = ctx.face;
    let side = |f: Face| !matches!(f, Face::Up | Face::Down);
    let axis = |f: Face| matches!(f, Face::East | Face::West);
    // Sneaking onto a lone chest's side: take its facing, if that isn't toward or away from us.
    if side(clicked)
        && ctx.sneaking
        && let Some(theirs) = lone_partner(table, placed, pos, clicked.opposite(), blocks)
        && axis(theirs) != axis(clicked)
    {
        facing_now = theirs;
        half = if counter_clockwise(theirs) == clicked.opposite() {
            "right"
        } else {
            "left"
        };
    }
    if half == "single" && !ctx.sneaking {
        let wants = |dir| lone_partner(table, placed, pos, dir, blocks) == Some(facing_now);
        if wants(clockwise(facing_now)) {
            half = "left";
        } else if wants(counter_clockwise(facing_now)) {
            half = "right";
        }
    }
    let state = set(table, placed, "facing", face_name(facing_now))
        .and_then(|s| set(table, s, "type", half))
        .unwrap_or(placed);
    least_oxidised(table, state, pos, blocks)
}

/// How far along a copper chest is, and whether it is waxed.
fn weathering(table: &BlockTable, state: StateId) -> (u8, bool) {
    let n = name(table, state).trim_start_matches("minecraft:");
    let (waxed, rest) = match n.strip_prefix("waxed_") {
        Some(rest) => (true, rest),
        None => (false, n),
    };
    let stage = match rest.split('_').next() {
        Some("exposed") => 1,
        Some("weathered") => 2,
        Some("oxidized") => 3,
        _ => 0,
    };
    (stage, waxed)
}

/// The block `state` would be without wax.
fn unwaxed(table: &BlockTable, state: StateId) -> BlockId {
    let n = name(table, state);
    let plain = n.replacen("waxed_", "", 1);
    table.block_by_name(&plain).unwrap_or(table.block_of(state))
}

/// `state`'s property values on `block` (`Block.withPropertiesOf`): those it shares, the rest the
/// block's defaults.
fn with_properties_of(table: &BlockTable, block: BlockId, state: StateId) -> StateId {
    let mut out = table.default_state(block);
    for p in table.properties(block) {
        if let Some(value) = table.property(state, &p.name) {
            out = set(table, out, &p.name, value).unwrap_or(out);
        }
    }
    out
}

/// A copper chest placed as half of a pair is the less oxidised of the two kinds (wax set aside
/// when only one of them has it).
fn least_oxidised(table: &BlockTable, state: StateId, pos: Pos, blocks: &dyn Blocks) -> StateId {
    if kind(table, state) == "single" || !is_copper(table, state) {
        return state;
    }
    let Some(side) = partner_side(table, state) else {
        return state;
    };
    let p = at(pos, side);
    let Some(partner) = blocks.state(p.0, p.1, p.2) else {
        return state;
    };
    if !is_copper(table, partner) || !is_chest(table, partner) {
        return state;
    }
    let ((ours, our_wax), (theirs, their_wax)) =
        (weathering(table, state), weathering(table, partner));
    let (mut mine, mut other) = (table.block_of(state), table.block_of(partner));
    if our_wax != their_wax {
        mine = unwaxed(table, state);
        other = unwaxed(table, partner);
    }
    let block = if ours <= theirs { mine } else { other };
    with_properties_of(table, block, with_properties_of(table, mine, state))
}

/// The chest `state` at `pos` after its neighbour in direction `dir` changed: joined to a half
/// pointing at it, alone if its partner went; a copper half takes its partner's kind.
pub fn update(
    table: &BlockTable,
    state: StateId,
    pos: Pos,
    dir: Face,
    blocks: &dyn Blocks,
) -> StateId {
    let p = at(pos, dir);
    let Some(other) = blocks.state(p.0, p.1, p.2) else {
        return state;
    };
    let mut out = state;
    if can_join(table, state, other) && !matches!(dir, Face::Up | Face::Down) {
        let theirs = kind(table, other);
        if kind(table, state) == "single"
            && theirs != "single"
            && facing(table, state) == facing(table, other)
            && partner_side(table, other) == Some(dir.opposite())
        {
            out = set(table, state, "type", other_half(theirs)).unwrap_or(state);
        }
    } else if partner_side(table, state) == Some(dir) {
        out = set(table, state, "type", "single").unwrap_or(state);
    }
    if is_copper(table, state)
        && can_join(table, state, other)
        && kind(table, out) != "single"
        && partner_side(table, out) == Some(dir)
    {
        out = with_properties_of(table, table.block_of(other), out);
    }
    out
}
