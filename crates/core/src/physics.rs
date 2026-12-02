//! The player's movement (DESIGN.md §14 step 4): key presses turned into a move, the move resolved
//! against the blocks' collision boxes, and the velocity carried to the next tick, in the order
//! and with the arithmetic the game's client does it (`float` where Java has `float`, so the same
//! bits come out; checked against traces recorded from the game's own player).
//!
//! So far: walking, sprinting, sneaking (and not walking off an edge), jumping, falling, stepping up
//! onto slabs, and the friction, speed and jump factors of the block underfoot. Not yet: fluids,
//! climbing, ice-less slipperiness beyond friction, elytra, vehicles, and the blocks that act on a
//! body (cobweb, honey, slime, powder snow).

// Java's `!(a < b)` is not `a >= b` when a value is NaN, and the game's tests are written the first way.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::block::{BlockTable, StateId};
use crate::mth;

/// A position or a velocity, in doubles as the game's `Vec3`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    fn subtract(self, x: f64, y: f64, z: f64) -> Vec3 {
        Vec3::new(self.x - x, self.y - y, self.z - z)
    }

    fn scale(self, f: f64) -> Vec3 {
        Vec3::new(self.x * f, self.y * f, self.z * f)
    }

    fn multiply(self, x: f64, y: f64, z: f64) -> Vec3 {
        Vec3::new(self.x * x, self.y * y, self.z * z)
    }

    fn length_sqr(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    fn horizontal_distance_sqr(self) -> f64 {
        self.x * self.x + self.z * self.z
    }

    fn normalize(self) -> Vec3 {
        let d = self.length_sqr().sqrt();
        if d < f64::from(1.0E-5_f32) {
            Vec3::ZERO
        } else {
            Vec3::new(self.x / d, self.y / d, self.z / d)
        }
    }

    fn get(self, axis: usize) -> f64 {
        [self.x, self.y, self.z][axis]
    }

    fn with(self, axis: usize, value: f64) -> Vec3 {
        let mut v = [self.x, self.y, self.z];
        v[axis] = value;
        Vec3::new(v[0], v[1], v[2])
    }
}

const X: usize = 0;
const Y: usize = 1;
const Z: usize = 2;

/// An axis-aligned box: `min` and `max` per axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    fn moved(self, v: Vec3) -> Aabb {
        Aabb {
            min: [self.min[X] + v.x, self.min[Y] + v.y, self.min[Z] + v.z],
            max: [self.max[X] + v.x, self.max[Y] + v.y, self.max[Z] + v.z],
        }
    }

    fn expand_towards(self, d: [f64; 3]) -> Aabb {
        let mut b = self;
        for a in 0..3 {
            if d[a] < 0.0 {
                b.min[a] += d[a];
            } else if d[a] > 0.0 {
                b.max[a] += d[a];
            }
        }
        b
    }

    /// `inflate(-d)` on every side.
    fn deflate(self, d: f64) -> Aabb {
        Aabb {
            min: self.min.map(|c| c + d),
            max: self.max.map(|c| c - d),
        }
    }

    /// Whether the box shares volume with the block-sized cell at the position.
    fn intersects_cell(&self, x: i32, y: i32, z: i32) -> bool {
        let cell = [f64::from(x), f64::from(y), f64::from(z)];
        (0..3).all(|a| self.min[a] < cell[a] + 1.0 && self.max[a] > cell[a])
    }

    /// Whether the box shares volume with a box in world coordinates.
    fn intersects(&self, b: &[f64; 6]) -> bool {
        (0..3).all(|a| self.min[a] < b[a + 3] && self.max[a] > b[a])
    }
}

/// What the movement code reads of the world: the block at a position, none where nothing is loaded.
pub trait Blocks {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<StateId>;
}

/// The blocks and what they are, together.
pub struct Env<'a> {
    pub table: &'a BlockTable,
    pub blocks: &'a dyn Blocks,
}

/// One block's collision shape in the world: its boxes, `[min x, y, z, max x, y, z]`.
type Shape = Vec<[f64; 6]>;

/// How a shape is cut into cells along its three axes, as the game's voxel shapes are: the sorted
/// distinct box edges per axis, a cell filled when a box covers it.
struct Grid<'a> {
    boxes: &'a [[f64; 6]],
    coords: [Vec<f64>; 3],
}

impl<'a> Grid<'a> {
    fn new(boxes: &'a [[f64; 6]]) -> Self {
        let coords = [X, Y, Z].map(|a| {
            let mut c: Vec<f64> = boxes.iter().flat_map(|b| [b[a], b[a + 3]]).collect();
            c.sort_by(f64::total_cmp);
            c.dedup();
            c
        });
        Self { boxes, coords }
    }

    /// The cells along an axis.
    fn size(&self, axis: usize) -> usize {
        self.coords[axis].len().saturating_sub(1)
    }

    /// The largest index of an edge at or below `value`, -1 below them all (`findIndex`).
    fn find_index(&self, axis: usize, value: f64) -> i64 {
        self.coords[axis].partition_point(|&c| c <= value) as i64 - 1
    }

    fn filled(&self, p: [usize; 3]) -> bool {
        self.boxes.iter().any(|b| {
            (0..3).all(|a| b[a] <= self.coords[a][p[a]] && b[a + 3] >= self.coords[a][p[a] + 1])
        })
    }

    /// How far a box can move along `axis` by `d` before this shape stops it (`VoxelShape.collide`).
    fn collide(&self, axis: usize, aabb: &Aabb, mut d: f64) -> f64 {
        if self.boxes.is_empty() {
            return d;
        }
        if d.abs() < 1.0E-7 {
            return 0.0;
        }
        let (a2, a3) = match axis {
            X => (Y, Z),
            Y => (Z, X),
            _ => (X, Y),
        };
        let (max, min) = (aabb.max[axis], aabb.min[axis]);
        let i = self.find_index(axis, min + 1.0E-7);
        let j = self.find_index(axis, max - 1.0E-7);
        let window = |a: usize| {
            let from = self.find_index(a, aabb.min[a] + 1.0E-7).max(0) as usize;
            let to = (self.size(a) as i64).min(self.find_index(a, aabb.max[a] - 1.0E-7) + 1);
            (from, to.max(0) as usize)
        };
        let ((k, l), (m, n)) = (window(a2), window(a3));
        let cells = self.size(axis) as i64;
        let any = |p: usize| {
            (k..l).any(|q| {
                (m..n).any(|r| {
                    let mut at = [0; 3];
                    at[axis] = p;
                    at[a2] = q;
                    at[a3] = r;
                    self.filled(at)
                })
            })
        };
        if d > 0.0 {
            for p in (j + 1)..cells {
                if any(p as usize) {
                    let g = self.coords[axis][p as usize] - max;
                    if g >= -1.0E-7 {
                        d = d.min(g);
                    }
                    return d;
                }
            }
        } else if d < 0.0 {
            for p in (0..i).rev() {
                if any(p as usize) {
                    let g = self.coords[axis][p as usize + 1] - min;
                    if g <= 1.0E-7 {
                        d = d.max(g);
                    }
                    return d;
                }
            }
        }
        d
    }
}

/// The order a move is resolved in: up and down first, then the longer of x and z.
fn axis_step_order(v: Vec3) -> [usize; 3] {
    if v.x.abs() < v.z.abs() {
        [Y, Z, X]
    } else {
        [Y, X, Z]
    }
}

fn collide_with_shapes(v: Vec3, aabb: &Aabb, shapes: &[Shape]) -> Vec3 {
    if shapes.is_empty() {
        return v;
    }
    let mut moved = Vec3::ZERO;
    for axis in axis_step_order(v) {
        let d = v.get(axis);
        if d != 0.0 {
            let mut e = d;
            let at = aabb.moved(moved);
            for shape in shapes {
                // `Shapes.collide`: a move already below the threshold stops there.
                if e.abs() < 1.0E-7 {
                    e = 0.0;
                    break;
                }
                e = Grid::new(shape).collide(axis, &at, e);
            }
            moved = moved.with(axis, e);
        }
    }
    moved
}

/// What the player is doing with the keys, as the game's `Input`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub shift: bool,
    pub sprint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pose {
    Standing,
    Crouching,
    Swimming,
}

impl Pose {
    /// (width, height) as the game's `float`s.
    fn dimensions(self) -> (f32, f32) {
        match self {
            Pose::Standing => (0.6, 1.8),
            Pose::Crouching => (0.6, 1.5),
            Pose::Swimming => (0.6, 0.6),
        }
    }
}

/// A move's input vector, in `float`s as the game's `Vec2`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Vec2 {
    x: f32,
    y: f32,
}

impl Vec2 {
    fn scale(self, f: f32) -> Vec2 {
        Vec2 {
            x: self.x * f,
            y: self.y * f,
        }
    }

    fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    fn length(self) -> f32 {
        mth::sqrt(self.length_squared())
    }

    fn normalized(self) -> Vec2 {
        let f = self.length();
        if f < 1.0E-4 {
            Vec2::default()
        } else {
            Vec2 {
                x: self.x / f,
                y: self.y / f,
            }
        }
    }
}

fn impulse(positive: bool, negative: bool) -> f32 {
    if positive == negative {
        0.0
    } else if positive {
        1.0
    } else {
        -1.0
    }
}

/// Diagonals reach the corners of the unit square, not only the circle in it.
fn square_movement(v: Vec2) -> Vec2 {
    let length = v.length();
    if length <= 0.0 {
        return v;
    }
    let unit = v.scale(1.0 / length);
    let (x, y) = (unit.x.abs(), unit.y.abs());
    let ratio = if y > x { x / y } else { y / x };
    let to_square = mth::sqrt(1.0 + ratio * ratio);
    unit.scale((length * to_square).min(1.0))
}

/// The block with the same name test as the game's tag or class; the tables have names, not tags.
fn is_wall_or_gate(table: &BlockTable, state: StateId) -> bool {
    let name = table.name(table.block_of(state));
    name.ends_with("_wall") || name.ends_with("_fence_gate")
}

/// The first Java `float` the sprint modifier is multiplied in: `0.3F` as a double.
const SPRINT_BONUS: f64 = 0.3_f32 as f64;
/// The player's base movement speed, `0.1F` as a double.
const BASE_SPEED: f64 = 0.1_f32 as f64;
const SNEAKING_SPEED: f32 = 0.3;
const JUMP_STRENGTH: f32 = 0.42;
const GRAVITY: f64 = 0.08;
const STEP_HEIGHT: f32 = 0.6;
/// Options' `sprintWindow`.
const SPRINT_WINDOW: i32 = 7;

/// The local player, in the state the game's client keeps between ticks.
#[derive(Clone, Debug)]
pub struct Player {
    pub position: Vec3,
    pub velocity: Vec3,
    /// Degrees, as the game's `float`.
    pub yaw: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
    pub minor_horizontal_collision: bool,
    pub sprinting: bool,
    pose: Pose,
    pub fall_distance: f64,
    keys: Input,
    move_vector: Vec2,
    sprint_trigger_time: i32,
    no_jump_delay: i32,
    crouching: bool,
    xxa: f32,
    zza: f32,
    jumping: bool,
    /// The block the player stands on, which decides the friction, and whether none was found.
    supporting: Option<(i32, i32, i32)>,
    on_ground_no_blocks: bool,
    bounds: Aabb,
}

impl Player {
    pub fn new(position: Vec3, yaw: f32) -> Self {
        let mut player = Self {
            position,
            velocity: Vec3::ZERO,
            yaw,
            on_ground: false,
            horizontal_collision: false,
            vertical_collision: false,
            minor_horizontal_collision: false,
            sprinting: false,
            pose: Pose::Standing,
            fall_distance: 0.0,
            keys: Input::default(),
            move_vector: Vec2::default(),
            sprint_trigger_time: 0,
            no_jump_delay: 0,
            crouching: false,
            xxa: 0.0,
            zza: 0.0,
            jumping: false,
            supporting: None,
            on_ground_no_blocks: false,
            bounds: Aabb {
                min: [0.0; 3],
                max: [0.0; 3],
            },
        };
        player.bounds = player.make_bounds(position);
        player
    }

    pub fn is_crouching(&self) -> bool {
        self.crouching
    }

    /// What the player asks of the field of view (`getFieldOfViewModifier`, fov effects at their
    /// default full strength): 1 walking, wider at a faster speed, so 1.15 sprinting.
    pub fn fov_modifier(&self) -> f32 {
        let ratio = self.movement_speed() / 0.1;
        (ratio + 1.0) / 2.0
    }

    /// How high the eyes are above the feet, as the game's dimensions of the pose give it.
    pub fn eye_height(&self) -> f32 {
        match self.pose {
            Pose::Standing => 1.62,
            Pose::Crouching => 1.27,
            Pose::Swimming => 0.4,
        }
    }

    fn make_bounds(&self, at: Vec3) -> Aabb {
        let (width, height) = self.pose.dimensions();
        let half = f64::from(width / 2.0);
        let height = f64::from(height);
        Aabb {
            min: [at.x - half, at.y, at.z - half],
            max: [at.x + half, at.y + height, at.z + half],
        }
    }

    fn set_position(&mut self, at: Vec3) {
        self.position = at;
        self.bounds = self.make_bounds(at);
    }

    // ---- the world around ----

    /// The block collision shapes that touch `aabb`, in the order the game finds them.
    fn block_collisions(&self, env: &Env, aabb: &Aabb) -> Vec<(i32, i32, i32, Shape)> {
        let lo = [X, Y, Z].map(|a| (aabb.min[a] - 1.0E-7).floor() as i32 - 1);
        let hi = [X, Y, Z].map(|a| (aabb.max[a] + 1.0E-7).floor() as i32 + 1);
        let mut found = Vec::new();
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    // How many of the three coordinates lie on the outer ring.
                    let ring = i32::from(x == lo[0] || x == hi[0])
                        + i32::from(y == lo[1] || y == hi[1])
                        + i32::from(z == lo[2] || z == hi[2]);
                    if ring == 3 {
                        continue;
                    }
                    let Some(state) = env.blocks.state(x, y, z) else {
                        continue;
                    };
                    let boxes = &env.table.physics(state).boxes;
                    if boxes.is_empty() {
                        continue;
                    }
                    // The ring holds only what reaches out of its own block.
                    let large = boxes
                        .iter()
                        .any(|b| (0..3).any(|a| b[a] < 0.0 || b[a + 3] > 1.0));
                    if (ring == 1 && !large) || ring == 2 {
                        continue;
                    }
                    let at = [f64::from(x), f64::from(y), f64::from(z)];
                    let shape: Shape = boxes
                        .iter()
                        .map(|b| {
                            [
                                b[0] + at[0],
                                b[1] + at[1],
                                b[2] + at[2],
                                b[3] + at[0],
                                b[4] + at[1],
                                b[5] + at[2],
                            ]
                        })
                        .collect();
                    let full_block = boxes.len() == 1 && boxes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
                    let touches = if full_block {
                        aabb.intersects_cell(x, y, z)
                    } else {
                        shape.iter().any(|b| aabb.intersects(b))
                    };
                    if touches {
                        found.push((x, y, z, shape));
                    }
                }
            }
        }
        found
    }

    fn shapes_touching(&self, env: &Env, aabb: &Aabb) -> Vec<Shape> {
        self.block_collisions(env, aabb)
            .into_iter()
            .map(|(_, _, _, shape)| shape)
            .collect()
    }

    /// Whether nothing solid is in the box.
    fn no_collision(&self, env: &Env, aabb: &Aabb) -> bool {
        self.block_collisions(env, aabb).is_empty()
    }

    /// The block under the feet that holds the player up, the one nearest the player's middle
    /// (`findSupportingBlock`).
    fn find_supporting_block(&self, env: &Env, aabb: &Aabb) -> Option<(i32, i32, i32)> {
        let mut best: Option<((i32, i32, i32), f64)> = None;
        for (x, y, z, _) in self.block_collisions(env, aabb) {
            let (dx, dy, dz) = (
                f64::from(x) + 0.5 - self.position.x,
                f64::from(y) + 0.5 - self.position.y,
                f64::from(z) + 0.5 - self.position.z,
            );
            let distance = dx * dx + dy * dy + dz * dz;
            // A tie goes to the greater position, ordered by y, then z, then x.
            let better = match best {
                None => true,
                Some((at, d)) => distance < d || distance == d && (at.1, at.2, at.0) < (y, z, x),
            };
            if better {
                best = Some(((x, y, z), distance));
            }
        }
        best.map(|(at, _)| at)
    }

    fn check_supporting_block(&mut self, env: &Env, on_ground: bool, moved: Option<Vec3>) {
        if on_ground {
            let b = self.bounds;
            let slice = Aabb {
                min: [b.min[X], b.min[Y] - 1.0E-6, b.min[Z]],
                max: [b.max[X], b.min[Y], b.max[Z]],
            };
            let mut found = self.find_supporting_block(env, &slice);
            if found.is_some() || self.on_ground_no_blocks {
                self.supporting = found;
            } else if let Some(v) = moved {
                found = self.find_supporting_block(env, &slice.moved(Vec3::new(-v.x, 0.0, -v.z)));
                self.supporting = found;
            }
            self.on_ground_no_blocks = found.is_none();
        } else {
            self.on_ground_no_blocks = false;
            self.supporting = None;
        }
    }

    /// `getOnPos(f)`: the block that is under the feet by `f`.
    fn on_pos(&self, env: &Env, f: f32) -> (i32, i32, i32) {
        let f = f64::from(f);
        if let Some(at) = self.supporting {
            if !(f > f64::from(1.0E-5_f32)) {
                return at;
            }
            let wall = env
                .blocks
                .state(at.0, at.1, at.2)
                .is_some_and(|s| is_wall_or_gate(env.table, s));
            if wall {
                at
            } else {
                (at.0, (self.position.y - f).floor() as i32, at.2)
            }
        } else {
            (
                self.position.x.floor() as i32,
                (self.position.y - f).floor() as i32,
                self.position.z.floor() as i32,
            )
        }
    }

    fn block_below_affecting_movement(&self, env: &Env) -> (i32, i32, i32) {
        self.on_pos(env, 0.500001)
    }

    fn block_position(&self) -> (i32, i32, i32) {
        (
            self.position.x.floor() as i32,
            self.position.y.floor() as i32,
            self.position.z.floor() as i32,
        )
    }

    fn state_at(env: &Env, at: (i32, i32, i32)) -> Option<StateId> {
        env.blocks.state(at.0, at.1, at.2)
    }

    fn factor(
        &self,
        env: &Env,
        of: impl Fn(&crate::block::Physics) -> f32,
        skip_in: impl Fn(StateId) -> bool,
    ) -> f32 {
        let here = Self::state_at(env, self.block_position());
        let f = here.map_or(1.0, |s| of(env.table.physics(s)));
        if here.is_some_and(&skip_in) {
            return f;
        }
        if f == 1.0 {
            Self::state_at(env, self.block_below_affecting_movement(env))
                .map_or(1.0, |s| of(env.table.physics(s)))
        } else {
            f
        }
    }

    fn block_speed_factor(&self, env: &Env) -> f32 {
        self.factor(
            env,
            |p| p.speed_factor,
            |s| {
                let name = env.table.name(env.table.block_of(s));
                name == "minecraft:water" || name == "minecraft:bubble_column"
            },
        )
    }

    fn block_jump_factor(&self, env: &Env) -> f32 {
        self.factor(env, |p| p.jump_factor, |_| false)
    }

    // ---- moving ----

    fn max_up_step(&self) -> f32 {
        STEP_HEIGHT
    }

    /// `Entity.collide`: the move cut by what is in the way, stepping up onto low blocks.
    fn collide(&self, env: &Env, movement: Vec3) -> Vec3 {
        let aabb = self.bounds;
        let shapes = self.shapes_touching(
            env,
            &aabb.expand_towards([movement.x, movement.y, movement.z]),
        );
        let collided = if movement.length_sqr() == 0.0 {
            movement
        } else {
            collide_with_shapes(movement, &aabb, &shapes)
        };
        let hit_x = movement.x != collided.x;
        let hit_y = movement.y != collided.y;
        let hit_z = movement.z != collided.z;
        let landed = hit_y && movement.y < 0.0;
        if self.max_up_step() > 0.0 && (landed || self.on_ground) && (hit_x || hit_z) {
            let base = if landed {
                aabb.moved(Vec3::new(0.0, collided.y, 0.0))
            } else {
                aabb
            };
            let step = f64::from(self.max_up_step());
            let mut reach = base.expand_towards([movement.x, step, movement.z]);
            if !landed {
                reach = reach.expand_towards([0.0, -f64::from(1.0E-5_f32), 0.0]);
            }
            let shapes = self.shapes_touching(env, &reach);
            let f = collided.y as f32;
            let mut candidates: Vec<f32> = Vec::new();
            for shape in &shapes {
                for &edge in &Grid::new(shape).coords[Y] {
                    let h = (edge - base.min[Y]) as f32;
                    if !(h < 0.0) && h != f {
                        if h > self.max_up_step() {
                            break;
                        }
                        if !candidates.contains(&h) {
                            candidates.push(h);
                        }
                    }
                }
            }
            candidates.sort_by(f32::total_cmp);
            for g in candidates {
                let stepped = collide_with_shapes(
                    Vec3::new(movement.x, f64::from(g), movement.z),
                    &base,
                    &shapes,
                );
                if stepped.horizontal_distance_sqr() > collided.horizontal_distance_sqr() {
                    let d = aabb.min[Y] - base.min[Y];
                    return stepped.subtract(0.0, d, 0.0);
                }
            }
        }
        collided
    }

    fn can_fall_at_least(&self, env: &Env, dx: f64, dz: f64, depth: f64) -> bool {
        let b = self.bounds;
        let below = Aabb {
            min: [
                b.min[X] + 1.0E-7 + dx,
                b.min[Y] - depth - 1.0E-7,
                b.min[Z] + 1.0E-7 + dz,
            ],
            max: [b.max[X] - 1.0E-7 + dx, b.min[Y], b.max[Z] - 1.0E-7 + dz],
        };
        self.no_collision(env, &below)
    }

    fn is_above_ground(&self, env: &Env, step: f32) -> bool {
        let step = f64::from(step);
        self.on_ground
            || self.fall_distance < step
                && !self.can_fall_at_least(env, 0.0, 0.0, step - self.fall_distance)
    }

    /// A sneaking player doesn't walk off the edge of a block (`Player.maybeBackOffFromEdge`).
    fn back_off_from_edge(&self, env: &Env, v: Vec3) -> Vec3 {
        let step = self.max_up_step();
        if !(v.y > 0.0) && self.keys.shift && self.is_above_ground(env, step) {
            let step = f64::from(step);
            let (mut d, mut e) = (v.x, v.z);
            let (h, i) = (d.signum() * 0.05, e.signum() * 0.05);
            while d != 0.0 && self.can_fall_at_least(env, d, 0.0, step) {
                if d.abs() <= 0.05 {
                    d = 0.0;
                    break;
                }
                d -= h;
            }
            while e != 0.0 && self.can_fall_at_least(env, 0.0, e, step) {
                if e.abs() <= 0.05 {
                    e = 0.0;
                    break;
                }
                e -= i;
            }
            while d != 0.0 && e != 0.0 && self.can_fall_at_least(env, d, e, step) {
                if d.abs() <= 0.05 {
                    d = 0.0;
                } else {
                    d -= h;
                }
                if e.abs() <= 0.05 {
                    e = 0.0;
                } else {
                    e -= i;
                }
            }
            Vec3::new(d, v.y, e)
        } else {
            v
        }
    }

    /// The hit was almost along the way the player was heading, so it only grazed
    /// (`LocalPlayer.isHorizontalCollisionMinor`).
    fn horizontal_collision_minor(&self, moved: Vec3) -> bool {
        let f = self.yaw * (std::f64::consts::PI / 180.0) as f32;
        let (sin, cos) = (
            f64::from(mth::sin(f64::from(f))),
            f64::from(mth::cos(f64::from(f))),
        );
        let g = f64::from(self.xxa) * cos - f64::from(self.zza) * sin;
        let h = f64::from(self.zza) * cos + f64::from(self.xxa) * sin;
        let i = g * g + h * h;
        let j = moved.x * moved.x + moved.z * moved.z;
        if !(i < f64::from(1.0E-5_f32)) && !(j < f64::from(1.0E-5_f32)) {
            let k = g * moved.x + h * moved.z;
            let l = (k / (i * j).sqrt()).acos();
            l < f64::from(0.13962634_f32)
        } else {
            false
        }
    }

    /// `Entity.move` for the player moving itself.
    fn move_by(&mut self, env: &Env, movement: Vec3) {
        let movement = self.back_off_from_edge(env, movement);
        let collided = self.collide(env, movement);
        let d = collided.length_sqr();
        if d > 1.0E-7 || movement.length_sqr() - d < 1.0E-7 {
            self.set_position(self.position.add(collided));
        }
        let equal = |a: f64, b: f64| (b - a).abs() < f64::from(1.0E-5_f32);
        let hit_x = !equal(movement.x, collided.x);
        let hit_z = !equal(movement.z, collided.z);
        self.horizontal_collision = hit_x || hit_z;
        // The local player is authoritative, so this always runs.
        self.vertical_collision = movement.y != collided.y;
        let below = self.vertical_collision && movement.y < 0.0;
        self.on_ground = below;
        self.check_supporting_block(env, below, Some(collided));
        self.minor_horizontal_collision =
            self.horizontal_collision && self.horizontal_collision_minor(collided);

        // The fall distance: nothing until the ground, then a fall adds what was dropped.
        if self.on_ground {
            self.fall_distance = 0.0;
        } else if collided.y < 0.0 {
            self.fall_distance -= collided.y;
        }
        if self.horizontal_collision {
            self.velocity = Vec3::new(
                if hit_x { 0.0 } else { self.velocity.x },
                self.velocity.y,
                if hit_z { 0.0 } else { self.velocity.z },
            );
        }
        if movement.y != collided.y {
            // Landing stops the fall, as an ordinary block has it.
            self.velocity = self.velocity.multiply(1.0, 0.0, 1.0);
        }
        let f = f64::from(self.block_speed_factor(env));
        self.velocity = self.velocity.multiply(f, 1.0, f);
    }

    /// `Entity.moveRelative`.
    fn move_relative(&mut self, speed: f32, input: Vec3) {
        let d = input.length_sqr();
        if d < 1.0E-7 {
            return;
        }
        let v = (if d > 1.0 { input.normalize() } else { input }).scale(f64::from(speed));
        let turn = self.yaw * (std::f64::consts::PI / 180.0) as f32;
        let sin = f64::from(mth::sin(f64::from(turn)));
        let cos = f64::from(mth::cos(f64::from(turn)));
        let add = Vec3::new(v.x * cos - v.z * sin, v.y, v.z * cos + v.x * sin);
        self.velocity = self.velocity.add(add);
    }

    fn travel_in_air(&mut self, env: &Env, input: Vec3) {
        let below = self.block_below_affecting_movement(env);
        let friction = if self.on_ground {
            Self::state_at(env, below).map_or(0.6, |s| env.table.physics(s).friction)
        } else {
            1.0
        };
        let g = friction * 0.91;
        // `getFrictionInfluencedSpeed`: the walking speed scaled by the block, or the air's.
        let speed = if self.on_ground {
            self.movement_speed() * (0.216_000_02_f32 / (friction * friction * friction))
        } else if self.sprinting {
            0.025_999_999
        } else {
            0.02
        };
        self.move_relative(speed, input);
        self.move_by(env, self.velocity);
        let moved = self.velocity;
        let mut d = moved.y;
        if Self::state_at(env, below).is_some() {
            d -= GRAVITY;
        } else if self.position.y > -64.0 {
            d = -0.1;
        } else {
            d = 0.0;
        }
        self.velocity = Vec3::new(
            moved.x * f64::from(g),
            d * f64::from(0.98_f32),
            moved.z * f64::from(g),
        );
    }

    // ---- the player's own tick ----

    /// The walking speed, read as the player's `getSpeed` does, from the attribute as it is now.
    fn movement_speed(&self) -> f32 {
        let mut value = BASE_SPEED;
        if self.sprinting {
            value *= 1.0 + SPRINT_BONUS;
        }
        value as f32
    }

    fn jump_power(&self, env: &Env) -> f32 {
        JUMP_STRENGTH * 1.0 * self.block_jump_factor(env) + 0.0
    }

    fn jump_from_ground(&mut self, env: &Env) {
        let f = self.jump_power(env);
        if !(f <= 1.0E-5) {
            self.velocity = Vec3::new(
                self.velocity.x,
                f64::from(f).max(self.velocity.y),
                self.velocity.z,
            );
            if self.sprinting {
                let g = self.yaw * (std::f64::consts::PI / 180.0) as f32;
                let boost = Vec3::new(
                    -f64::from(mth::sin(f64::from(g))) * 0.2,
                    0.0,
                    f64::from(mth::cos(f64::from(g))) * 0.2,
                );
                self.velocity = self.velocity.add(boost);
            }
        }
    }

    fn fits(&self, env: &Env, pose: Pose) -> bool {
        let (width, height) = pose.dimensions();
        let half = f64::from(width / 2.0);
        let at = self.position;
        let b = Aabb {
            min: [at.x - half, at.y, at.z - half],
            max: [at.x + half, at.y + f64::from(height), at.z + half],
        };
        self.no_collision(env, &b.deflate(1.0E-7))
    }

    fn moving_slowly(&self) -> bool {
        self.crouching
    }

    fn modify_input(&self, v: Vec2) -> Vec2 {
        if v.length_squared() == 0.0 {
            return v;
        }
        let mut scaled = v.scale(0.98);
        if self.moving_slowly() {
            scaled = scaled.scale(SNEAKING_SPEED);
        }
        square_movement(scaled)
    }

    fn can_start_sprinting(&self) -> bool {
        !self.sprinting && self.has_forward_impulse() && !self.moving_slowly()
    }

    fn has_forward_impulse(&self) -> bool {
        self.move_vector.y > 1.0E-5
    }

    /// One game tick (`LocalPlayer.aiStep`, `LivingEntity.aiStep` and `Player.tick`'s end).
    pub fn tick(&mut self, env: &Env, keys: Input) {
        // ---- the client's part: from the keys to what the entity reads ----
        if self.sprint_trigger_time > 0 {
            self.sprint_trigger_time -= 1;
        }
        let was_shift = self.keys.shift;
        let had_forward = self.has_forward_impulse();
        self.crouching =
            self.fits(env, Pose::Crouching) && (self.keys.shift || !self.fits(env, Pose::Standing));
        self.keys = keys;
        self.move_vector = Vec2 {
            x: impulse(keys.left, keys.right),
            y: impulse(keys.forward, keys.backward),
        }
        .normalized();
        if was_shift || keys.backward {
            self.sprint_trigger_time = 0;
        }
        if self.can_start_sprinting() {
            if !had_forward {
                if self.sprint_trigger_time > 0 {
                    self.sprinting = true;
                } else {
                    self.sprint_trigger_time = SPRINT_WINDOW;
                }
            }
            if keys.sprint {
                self.sprinting = true;
            }
        }
        if self.sprinting
            && (!self.has_forward_impulse()
                || self.horizontal_collision && !self.minor_horizontal_collision)
        {
            self.sprinting = false;
        }

        // ---- the entity's part ----
        if self.no_jump_delay > 0 {
            self.no_jump_delay -= 1;
        }
        let v = self.velocity;
        let (mut x, mut y, mut z) = (v.x, v.y, v.z);
        if v.horizontal_distance_sqr() < 9.0E-6 {
            x = 0.0;
            z = 0.0;
        }
        if v.y.abs() < 0.003 {
            y = 0.0;
        }
        self.velocity = Vec3::new(x, y, z);
        // applyInput
        let shaped = self.modify_input(self.move_vector);
        self.xxa = shaped.x;
        self.zza = shaped.y;
        self.jumping = keys.jump;
        if self.jumping {
            if self.on_ground && self.no_jump_delay == 0 {
                self.jump_from_ground(env);
                self.no_jump_delay = 10;
            }
        } else {
            self.no_jump_delay = 0;
        }
        self.travel_in_air(
            env,
            Vec3::new(f64::from(self.xxa), 0.0, f64::from(self.zza)),
        );
        self.update_pose(env);
    }

    /// `Player.updatePlayerPose`.
    fn update_pose(&mut self, env: &Env) {
        if self.fits(env, Pose::Swimming) {
            let desired = if self.keys.shift {
                Pose::Crouching
            } else {
                Pose::Standing
            };
            let pose = if self.fits(env, desired) {
                desired
            } else if self.fits(env, Pose::Crouching) {
                Pose::Crouching
            } else {
                Pose::Swimming
            };
            if pose != self.pose {
                self.pose = pose;
                self.bounds = self.make_bounds(self.position);
            }
        }
    }
}
