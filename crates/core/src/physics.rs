//! The player's movement (DESIGN.md §14 step 4): key presses turned into a move, the move resolved
//! against the blocks' collision boxes, and the velocity carried to the next tick, in the order
//! and with the arithmetic the game's client does it (`float` where Java has `float`, so the same
//! bits come out; checked against traces recorded from the game's own player).
//!
//! So far: walking, sprinting, sneaking (and not walking off an edge), jumping, falling, stepping up
//! onto slabs and stairs, the friction, speed and jump factors of the block underfoot, and water and
//! lava (the current's push, swimming, sinking, jumping out), climbing, and the blocks that act on a
//! body (cobweb, sweet berries and powder snow slow it, honey slides it down, slime and beds bounce
//! it, soul sand and honey slow walking). Not yet: elytra and vehicles.

// Java's `!(a < b)` is not `a >= b` when a value is NaN, and the game's tests are written the first way.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::block::{BlockTable, Face, Fluid, FluidKind, StateId};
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

    fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f64 {
        self.length_sqr().sqrt()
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
    pub fn moved(self, v: Vec3) -> Aabb {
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

/// The blocks' collision shapes that touch `aabb` (`BlockCollisions`), each moved to its place.
/// `fall_distance` is the body's, for powder snow (none: a body without one, like a particle, which
/// powder snow doesn't hold).
fn block_collisions(
    env: &Env,
    aabb: &Aabb,
    fall_distance: Option<f64>,
) -> Vec<(i32, i32, i32, Shape)> {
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
                // Powder snow holds up a body that has fallen far enough, and lets the rest through.
                let falling_snow = [[0.0, 0.0, 0.0, 1.0, f64::from(0.9_f32), 1.0]];
                let boxes: &[[f64; 6]] =
                    if env.table.name(env.table.block_of(state)) == "minecraft:powder_snow" {
                        if fall_distance.is_some_and(|d| d > 2.5) {
                            &falling_snow
                        } else {
                            &[]
                        }
                    } else {
                        boxes
                    };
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

/// `Entity.collideBoundingBox` for a body with no entity (a particle): `movement` cut short by the
/// blocks round `aabb`, with no step up.
pub fn collide_box(env: &Env, aabb: &Aabb, movement: Vec3) -> Vec3 {
    let shapes: Vec<Shape> = block_collisions(
        env,
        &aabb.expand_towards([movement.x, movement.y, movement.z]),
        None,
    )
    .into_iter()
    .map(|(_, _, _, shape)| shape)
    .collect();
    if movement.length_sqr() == 0.0 {
        movement
    } else {
        collide_with_shapes(movement, aabb, &shapes)
    }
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

/// What a move gives the sounds to work from (`Entity.applyMovementEmissionAndPlaySound`): how far
/// it went, which blocks the feet are on, and what the body was doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Emission {
    pub moved: Vec3,
    /// The velocity after the move, as the game's delta movement.
    pub velocity: Vec3,
    /// `getOnPosLegacy()` and `getOnPos()`.
    pub legacy: (i32, i32, i32),
    pub on_pos: (i32, i32, i32),
    pub on_ground: bool,
    /// The shift key is down (a discrete walker makes no steps on the ground).
    pub shift: bool,
    pub crouching: bool,
    pub swimming: bool,
    pub in_water: bool,
}

/// Something the player did that sounds are made for, in the order it happened.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A move ended.
    Step(Emission),
    /// The body went into water, at this velocity.
    Splash(Vec3),
    /// The body landed after falling this far, onto the block at `legacy`.
    Fall {
        distance: f64,
        at: (i32, i32, i32),
        /// The block the feet are in (`playBlockFallSound`), which can differ from `at` by a block.
        feet: (i32, i32, i32),
        shift: bool,
    },
}

/// The local player, in the state the game's client keeps between ticks.
#[derive(Clone, Debug)]
pub struct Player {
    pub position: Vec3,
    pub velocity: Vec3,
    /// Degrees, as the game's `float`.
    pub yaw: f32,
    /// Degrees, as the game's `xRot`: positive looks down.
    pub pitch: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
    pub minor_horizontal_collision: bool,
    pub sprinting: bool,
    pub swimming: bool,
    /// In some water, and how far up the water reaches above the feet (then the same for lava).
    pub in_water: bool,
    water_height: f64,
    lava_height: f64,
    /// Whether the eyes were in water last tick, and are now.
    was_eye_in_water: bool,
    eye_in_water: bool,
    first_tick: bool,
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
    /// How a block the player is in slows its next move (cobweb), as a factor per axis.
    stuck: Vec3,
    /// How far the player walked this tick, as the game counts it for the camera's bob (0.6 a
    /// block), and how strong the bob is asking to be (walking speed, at most 0.1, on the ground).
    pub walked: f32,
    pub bob_target: f32,
    /// The auto-jump option: hop onto a block that is in the way, as the game's option of that name.
    pub auto_jump: bool,
    auto_jump_time: i32,
    /// Where the player was when the tick began, and the moves of this tick (from, to, the move asked).
    old_position: Vec3,
    moves: Vec<(Vec3, Vec3, Vec3)>,
    /// What happened this tick that sounds follow.
    pub events: Vec<Event>,
}

impl Player {
    pub fn new(position: Vec3, yaw: f32) -> Self {
        let mut player = Self {
            position,
            velocity: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            on_ground: false,
            horizontal_collision: false,
            vertical_collision: false,
            minor_horizontal_collision: false,
            sprinting: false,
            swimming: false,
            in_water: false,
            water_height: 0.0,
            lava_height: 0.0,
            was_eye_in_water: false,
            eye_in_water: false,
            first_tick: true,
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
            stuck: Vec3::ZERO,
            walked: 0.0,
            bob_target: 0.0,
            auto_jump: false,
            auto_jump_time: 0,
            old_position: position,
            moves: Vec::new(),
            events: Vec::new(),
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
    /// The box the body fills now.
    pub fn bounds(&self) -> Aabb {
        self.bounds
    }

    /// Whether the eyes are in water (`isEyeInFluid(WATER)`).
    pub fn eye_in_water(&self) -> bool {
        self.eye_in_water
    }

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
        block_collisions(env, aabb, Some(self.fall_distance))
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
        let before = self.position;
        let mut movement = movement;
        if self.stuck.length_sqr() > 1.0E-7 {
            movement = movement.multiply(self.stuck.x, self.stuck.y, self.stuck.z);
            self.stuck = Vec3::ZERO;
            self.velocity = Vec3::ZERO;
        }
        let movement = self.back_off_from_edge(env, movement);
        let collided = self.collide(env, movement);
        let d = collided.length_sqr();
        if d > 1.0E-7 || movement.length_sqr() - d < 1.0E-7 {
            let from = self.position;
            self.set_position(self.position.add(collided));
            self.moves.push((from, self.position, movement));
        }
        // `LocalPlayer.move`: the distance moved, in floats, adds to what the camera bobs by.
        let (dx, dz) = (
            (self.position.x - before.x) as f32,
            (self.position.z - before.z) as f32,
        );
        self.update_auto_jump(env, dx, dz);
        self.walked += mth::sqrt(dx * dx + dz * dz) * 0.6;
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

        // The fall distance: a fall adds what was dropped (not in water), and the ground ends it.
        // (A living body looks at the water first, so one that has just gone in splashes.)
        if !self.in_water {
            self.update_in_water(env);
        }
        if !self.in_water && collided.y < 0.0 {
            self.fall_distance -= f64::from(collided.y as f32);
        }
        if self.on_ground {
            if self.fall_distance > 0.0 {
                let at = self.on_pos(env, 0.2);
                self.events.push(Event::Fall {
                    distance: self.fall_distance,
                    at,
                    feet: (
                        self.position.x.floor() as i32,
                        (self.position.y - f64::from(0.2_f32)).floor() as i32,
                        self.position.z.floor() as i32,
                    ),
                    shift: self.keys.shift,
                });
            }
            self.fall_distance = 0.0;
        }
        if self.horizontal_collision {
            self.velocity = Vec3::new(
                if hit_x { 0.0 } else { self.velocity.x },
                self.velocity.y,
                if hit_z { 0.0 } else { self.velocity.z },
            );
        }
        if movement.y != collided.y {
            self.land(env);
        }
        let emission = Emission {
            moved: collided,
            velocity: self.velocity,
            legacy: self.on_pos(env, 0.2),
            on_pos: self.on_pos(env, 1.0E-5),
            on_ground: self.on_ground,
            shift: self.keys.shift,
            crouching: self.crouching,
            swimming: self.swimming,
            in_water: self.in_water,
        };
        self.events.push(Event::Step(emission));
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
        self.velocity = self.handle_on_climbable(env, self.velocity);
        self.move_by(env, self.velocity);
        let mut moved = self.velocity;
        if (self.horizontal_collision || self.jumping) && self.on_climbable(env) {
            moved = Vec3::new(moved.x, 0.2, moved.z);
        }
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

    // ---- blocks that act on a body ----

    fn is_named(env: &Env, state: StateId, name: &str) -> bool {
        env.table.name(env.table.block_of(state)) == name
    }

    /// `Entity.makeStuckInBlock`: the next move is slowed by this much per axis.
    fn make_stuck(&mut self, factor: Vec3) {
        self.fall_distance = 0.0;
        self.stuck = factor;
    }

    /// What a landing does to the velocity (`Block.updateEntityMovementAfterFallOn`): the fall
    /// stops, except on slime and beds, which throw a body that isn't sneaking back up.
    fn land(&mut self, env: &Env) {
        let at = self.on_pos(env, 0.2);
        let bounce = env
            .blocks
            .state(at.0, at.1, at.2)
            .map(|s| env.table.name(env.table.block_of(s)))
            .and_then(|name| match name {
                "minecraft:slime_block" => Some(1.0),
                n if n.ends_with("_bed") => Some(f64::from(0.66_f32)),
                _ => None,
            });
        match bounce {
            Some(factor) if !self.keys.shift => {
                let v = self.velocity;
                if v.y < 0.0 {
                    self.velocity = Vec3::new(v.x, -v.y * factor, v.z);
                }
            }
            _ => self.velocity = self.velocity.multiply(1.0, 0.0, 1.0),
        }
    }

    /// `Block.stepOn` for the block under the feet: slime slows a slow walker.
    fn step_on(&mut self, env: &Env) {
        let at = self.on_pos(env, 0.2);
        let slime = env
            .blocks
            .state(at.0, at.1, at.2)
            .is_some_and(|s| Self::is_named(env, s, "minecraft:slime_block"));
        if slime {
            let d = self.velocity.y.abs();
            if d < 0.1 && !self.keys.shift {
                let e = 0.4 + d * 0.2;
                self.velocity = self.velocity.multiply(e, 1.0, e);
            }
        }
    }

    /// `HoneyBlock.entityInside`: a body falling along the side of a honey block slides down it slowly.
    fn honey_slide(&mut self, at: (i32, i32, i32)) {
        let old_delta_y = |d: f64| d / f64::from(0.98_f32) + 0.08;
        let new_delta_y = |d: f64| (d - 0.08) * f64::from(0.98_f32);
        if self.on_ground
            || self.position.y > f64::from(at.1) + 0.9375 - 1.0E-7
            || old_delta_y(self.velocity.y) >= -0.08
        {
            return;
        }
        let d = (f64::from(at.0) + 0.5 - self.position.x).abs();
        let e = (f64::from(at.2) + 0.5 - self.position.z).abs();
        let f = 0.4375 + f64::from(self.pose.dimensions().0 / 2.0);
        if !(d + 1.0E-7 > f || e + 1.0E-7 > f) {
            return;
        }
        let v = self.velocity;
        if old_delta_y(v.y) < -0.13 {
            let scale = -0.05 / old_delta_y(v.y);
            self.velocity = Vec3::new(v.x * scale, new_delta_y(-0.05), v.z * scale);
        } else {
            self.velocity = Vec3::new(v.x, new_delta_y(-0.05), v.z);
        }
        self.fall_distance = 0.0;
    }

    /// `Block.entityInside` for the blocks that matter to movement.
    fn entity_inside(&mut self, env: &Env, state: StateId, at: (i32, i32, i32)) {
        match env.table.name(env.table.block_of(state)) {
            "minecraft:cobweb" => self.make_stuck(Vec3::new(0.25, f64::from(0.05_f32), 0.25)),
            "minecraft:sweet_berry_bush" => {
                self.make_stuck(Vec3::new(f64::from(0.8_f32), 0.75, f64::from(0.8_f32)))
            }
            "minecraft:powder_snow" => {
                let here = self.block_position();
                let in_snow = env
                    .blocks
                    .state(here.0, here.1, here.2)
                    .is_some_and(|s| Self::is_named(env, s, "minecraft:powder_snow"));
                if in_snow {
                    self.make_stuck(Vec3::new(f64::from(0.9_f32), 1.5, f64::from(0.9_f32)));
                }
            }
            "minecraft:honey_block" => self.honey_slide(at),
            _ => {}
        }
    }

    /// The blocks a step from `from` to `to` passed through: those the player's box touches at either
    /// end or between (a step is along one axis, so that is one box of blocks).
    fn visit_blocks(
        &mut self,
        env: &Env,
        from: Vec3,
        to: Vec3,
        visited: &mut Vec<(i32, i32, i32)>,
    ) {
        let end = self.make_bounds(to).deflate(f64::from(1.0E-5_f32));
        let delta = to.subtract(from.x, from.y, from.z);
        let start = if delta.length_sqr() < f64::from(1.0E-5_f32) * f64::from(1.0E-5_f32) {
            end
        } else {
            end.moved(delta.scale(-1.0))
        };
        let low = [X, Y, Z].map(|a| start.min[a].min(end.min[a]).floor() as i32);
        let high = [X, Y, Z].map(|a| start.max[a].max(end.max[a]).floor() as i32);
        for x in low[0]..=high[0] {
            for y in low[1]..=high[1] {
                for z in low[2]..=high[2] {
                    let Some(state) = env.blocks.state(x, y, z) else {
                        continue;
                    };
                    if env.table.has_flag(state, crate::block::flags::AIR)
                        || visited.contains(&(x, y, z))
                    {
                        continue;
                    }
                    visited.push((x, y, z));
                    self.entity_inside(env, state, (x, y, z));
                }
            }
        }
    }

    /// `Entity.applyEffectsFromBlocks`: after the move, the block underfoot is stepped on and the
    /// blocks passed through act on the body.
    fn apply_effects_from_blocks(&mut self, env: &Env) {
        let mut moves: Vec<(Vec3, Vec3, Option<Vec3>)> = std::mem::take(&mut self.moves)
            .into_iter()
            .map(|(from, to, asked)| (from, to, Some(asked)))
            .collect();
        match moves.last() {
            None => moves.push((self.old_position, self.position, None)),
            Some(&(_, to, _)) => {
                let p = self.position;
                if to.subtract(p.x, p.y, p.z).length_sqr() > f64::from(9.999_999_4E-11_f32) {
                    moves.push((to, self.position, None));
                }
            }
        }
        if self.on_ground {
            self.step_on(env);
        }
        let mut visited = Vec::new();
        for (from, to, asked) in moves {
            let delta = to.subtract(from.x, from.y, from.z);
            match asked {
                Some(asked) if delta.length_sqr() > 0.0 => {
                    let mut at = from;
                    for axis in axis_step_order(asked) {
                        let d = delta.get(axis);
                        if d != 0.0 {
                            let next = at.with(axis, at.get(axis) + d);
                            self.visit_blocks(env, at, next, &mut visited);
                            at = next;
                        }
                    }
                }
                _ => self.visit_blocks(env, from, to, &mut visited),
            }
        }
    }

    // ---- auto-jump ----

    /// Whether a block is there to stop a body: its collision shape has something in it.
    fn has_collision(env: &Env, x: i32, y: i32, z: i32) -> bool {
        env.blocks
            .state(x, y, z)
            .is_some_and(|s| !env.table.physics(s).boxes.is_empty())
    }

    /// The top of a block's collision shape, relative to the block, none for an empty one.
    fn shape_top(env: &Env, x: i32, y: i32, z: i32) -> Option<f64> {
        let state = env.blocks.state(x, y, z)?;
        env.table
            .physics(state)
            .boxes
            .iter()
            .map(|b| b[4])
            .max_by(f64::total_cmp)
    }

    fn can_auto_jump(&self, env: &Env) -> bool {
        self.auto_jump
            && self.auto_jump_time <= 0
            && self.on_ground
            && !self.keys.shift
            && self.move_vector.length_squared() > 0.0
            && self.block_jump_factor(env) >= 1.0
    }

    /// The direction a look points in, as the game's `Vec3.directionFromRotation`.
    fn look_vector(pitch: f32, yaw: f32) -> Vec3 {
        let rad = (std::f64::consts::PI / 180.0) as f32;
        let (h, i) = (
            mth::cos(f64::from(-yaw * rad - std::f32::consts::PI)),
            mth::sin(f64::from(-yaw * rad - std::f32::consts::PI)),
        );
        let (j, k) = (
            -mth::cos(f64::from(-pitch * rad)),
            mth::sin(f64::from(-pitch * rad)),
        );
        Vec3::new(f64::from(i * j), f64::from(k), f64::from(h * j))
    }

    /// After a move that went `(dx, dz)`: if a block a step up stands in the way and there is room
    /// above it, ask for a jump on the next tick (`LocalPlayer.updateAutoJump`).
    fn update_auto_jump(&mut self, env: &Env, dx: f32, dz: f32) {
        if !self.can_auto_jump(env) {
            return;
        }
        let start = self.position;
        let after = start.add(Vec3::new(f64::from(dx), 0.0, f64::from(dz)));
        let speed = self.movement_speed();
        // Where the player is heading: how far it just went, or if hardly at all, where it is asking
        // to go.
        let mut heading = Vec3::new(f64::from(dx), 0.0, f64::from(dz));
        let mut length_sqr = heading.length_sqr() as f32;
        if length_sqr <= 0.001 {
            let (j, k) = (speed * self.move_vector.x, speed * self.move_vector.y);
            let yaw = self.yaw * (std::f64::consts::PI / 180.0) as f32;
            let (sin, cos) = (mth::sin(f64::from(yaw)), mth::cos(f64::from(yaw)));
            heading = Vec3::new(
                f64::from(j * cos - k * sin),
                heading.y,
                f64::from(k * cos + j * sin),
            );
            length_sqr = heading.length_sqr() as f32;
            if length_sqr <= 0.001 {
                return;
            }
        }
        let inverse = 1.0_f32 / mth::sqrt(length_sqr);
        let direction = heading.scale(f64::from(inverse));
        // Not when it is backing away from where it looks.
        let look = Self::look_vector(self.pitch, self.yaw);
        if ((look.x * direction.x + look.z * direction.z) as f32) < -0.15 {
            return;
        }
        // Its head and the block above must be clear.
        let head = (
            start.x.floor() as i32,
            self.bounds.max[Y].floor() as i32,
            start.z.floor() as i32,
        );
        if Self::has_collision(env, head.0, head.1, head.2)
            || Self::has_collision(env, head.0, head.1 + 1, head.2)
        {
            return;
        }
        // How high a step it may take: 1.2 blocks.
        let reach = 1.2_f32;
        let ahead = (speed * 7.0).max(1.0 / inverse);
        let end = after.add(direction.scale(f64::from(ahead)));
        let (width, height) = {
            let (w, h) = self.pose.dimensions();
            (f64::from(w), f64::from(h))
        };
        let top = Vec3::new(end.x, end.y + height, end.z);
        let swept = Aabb {
            min: [
                start.x.min(top.x) - width,
                start.y.min(top.y),
                start.z.min(top.z) - width,
            ],
            max: [
                start.x.max(top.x) + width,
                start.y.max(top.y),
                start.z.max(top.z) + width,
            ],
        };
        // Two lines from just above the knees, one at each side of the body, along the heading.
        let lift = f64::from(0.51_f32);
        let (a, b) = (
            Vec3::new(start.x, start.y + lift, start.z),
            Vec3::new(end.x, end.y + lift, end.z),
        );
        let side = direction
            .cross(Vec3::new(0.0, 1.0, 0.0))
            .scale(f64::from(self.pose.dimensions().0 * 0.5));
        let lines = [
            (
                a.subtract(side.x, side.y, side.z),
                b.subtract(side.x, side.y, side.z),
            ),
            (a.add(side), b.add(side)),
        ];
        let hits = |bx: &[f64; 6], (p, q): (Vec3, Vec3)| {
            bx[0] < p.x.max(q.x)
                && bx[3] > p.x.min(q.x)
                && bx[1] < p.y.max(q.y)
                && bx[4] > p.y.min(q.y)
                && bx[2] < p.z.max(q.z)
                && bx[5] > p.z.min(q.z)
        };
        let mut found = f32::from_bits(1);
        let mut above_head = (head.0, head.1 + 1, head.2);
        'search: for shape in self.shapes_touching(env, &swept) {
            for bx in &shape {
                if !(hits(bx, lines[0]) || hits(bx, lines[1])) {
                    continue;
                }
                found = bx[4] as f32;
                let centre = [0, 1, 2].map(|i| (bx[i] + 0.5 * (bx[i + 3] - bx[i])).floor() as i32);
                let mut u = 1;
                while (u as f32) < reach {
                    let (x, y, z) = (centre[0], centre[1] + u, centre[2]);
                    if let Some(shape_top) = Self::shape_top(env, x, y, z) {
                        found = shape_top as f32 + y as f32;
                        if f64::from(found) - self.position.y > f64::from(reach) {
                            return;
                        }
                    }
                    if u > 1 {
                        above_head.1 += 1;
                        if Self::has_collision(env, above_head.0, above_head.1, above_head.2) {
                            return;
                        }
                    }
                    u += 1;
                }
                break 'search;
            }
        }
        if found != f32::from_bits(1) {
            let rise = (f64::from(found) - self.position.y) as f32;
            if !(rise <= 0.5) && !(rise > reach) {
                self.auto_jump_time = 1;
            }
        }
    }

    // ---- climbing ----

    /// Whether the block the player is in can be climbed (`LivingEntity.onClimbable`): a block of the
    /// `climbable` tag, or an open trapdoor over a ladder that faces the same way.
    fn on_climbable(&self, env: &Env) -> bool {
        let at = self.block_position();
        let Some(state) = env.blocks.state(at.0, at.1, at.2) else {
            return false;
        };
        if env.table.physics(state).climbable {
            return true;
        }
        let name = env.table.name(env.table.block_of(state));
        if !name.ends_with("_trapdoor") || env.table.property(state, "open") != Some("true") {
            return false;
        }
        let Some(below) = env.blocks.state(at.0, at.1 - 1, at.2) else {
            return false;
        };
        env.table.name(env.table.block_of(below)) == "minecraft:ladder"
            && env.table.property(below, "facing") == env.table.property(state, "facing")
    }

    /// `LivingEntity.handleOnClimbable`: climbing slows the sides and the fall, and a sneaking
    /// player holds on.
    fn handle_on_climbable(&mut self, env: &Env, v: Vec3) -> Vec3 {
        if !self.on_climbable(env) {
            return v;
        }
        self.fall_distance = 0.0;
        let limit = f64::from(0.15_f32);
        let clamp = |value: f64| {
            if value < -limit {
                -limit
            } else {
                value.min(limit)
            }
        };
        let (x, z) = (clamp(v.x), clamp(v.z));
        let mut y = v.y.max(-limit);
        let at = self.block_position();
        let on_scaffolding = env
            .blocks
            .state(at.0, at.1, at.2)
            .is_some_and(|s| env.table.name(env.table.block_of(s)) == "minecraft:scaffolding");
        if y < 0.0 && !on_scaffolding && self.keys.shift {
            y = 0.0;
        }
        Vec3::new(x, y, z)
    }

    // ---- fluids ----

    fn fluid_at(env: &Env, x: i32, y: i32, z: i32) -> Option<Fluid> {
        env.blocks.state(x, y, z).and_then(|s| env.table.fluid(s))
    }

    /// `FluidState.getHeight`: whole under more of itself, else as full as it is.
    fn fluid_height(env: &Env, at: (i32, i32, i32), fluid: Fluid) -> f32 {
        let same_above =
            Self::fluid_at(env, at.0, at.1 + 1, at.2).is_some_and(|f| f.kind == fluid.kind);
        if same_above { 1.0 } else { fluid.own_height() }
    }

    /// Whether the block at `at` has a solid face toward a fluid flowing past it (`isSolidFace`).
    fn solid_face(env: &Env, at: (i32, i32, i32), toward: Face, kind: FluidKind) -> bool {
        let Some(state) = env.blocks.state(at.0, at.1, at.2) else {
            return false;
        };
        if env.table.fluid(state).is_some_and(|f| f.kind == kind) {
            return false;
        }
        if toward == Face::Up {
            return true;
        }
        let name = env.table.name(env.table.block_of(state));
        name != "minecraft:ice"
            && name != "minecraft:frosted_ice"
            && env.table.face_full(state, toward.opposite())
    }

    /// Which way a fluid at `at` flows, as a unit vector (`FlowingFluid.getFlow`).
    fn fluid_flow(env: &Env, at: (i32, i32, i32), fluid: Fluid) -> Vec3 {
        let affects = |f: Option<Fluid>| f.is_none_or(|f| f.kind == fluid.kind);
        let own = |f: Option<Fluid>| f.map_or(0.0, Fluid::own_height);
        const HORIZONTAL: [(Face, i32, i32); 4] = [
            (Face::North, 0, -1),
            (Face::East, 1, 0),
            (Face::South, 0, 1),
            (Face::West, -1, 0),
        ];
        let (mut d, mut e) = (0.0f64, 0.0f64);
        for (_, dx, dz) in HORIZONTAL {
            let there = Self::fluid_at(env, at.0 + dx, at.1, at.2 + dz);
            if !affects(there) {
                continue;
            }
            let mut f = own(there);
            let mut g = 0.0f32;
            if f == 0.0 {
                let state = env.blocks.state(at.0 + dx, at.1, at.2 + dz);
                let blocks_motion = state.is_some_and(|s| !env.table.physics(s).boxes.is_empty());
                if !blocks_motion {
                    let below = Self::fluid_at(env, at.0 + dx, at.1 - 1, at.2 + dz);
                    if affects(below) {
                        f = own(below);
                        if f > 0.0 {
                            g = fluid.own_height() - (f - 0.888_888_9);
                        }
                    }
                }
            } else if f > 0.0 {
                g = fluid.own_height() - f;
            }
            if g != 0.0 {
                d += f64::from(dx) * f64::from(g);
                e += f64::from(dz) * f64::from(g);
            }
        }
        let mut v = Vec3::new(d, 0.0, e);
        if fluid.falling {
            for (face, dx, dz) in HORIZONTAL {
                let p = (at.0 + dx, at.1, at.2 + dz);
                if Self::solid_face(env, p, face, fluid.kind)
                    || Self::solid_face(env, (p.0, p.1 + 1, p.2), face, fluid.kind)
                {
                    v = v.normalize().add(Vec3::new(0.0, -6.0, 0.0));
                    break;
                }
            }
        }
        v.normalize()
    }

    fn touching_unloaded_chunk(&self, env: &Env) -> bool {
        let b = self.bounds;
        let (i, j) = (
            (b.min[X] - 1.0).floor() as i32,
            (b.max[X] + 1.0).ceil() as i32,
        );
        let (k, l) = (
            (b.min[Z] - 1.0).floor() as i32,
            (b.max[Z] + 1.0).ceil() as i32,
        );
        (i >> 4..=j >> 4)
            .any(|cx| (k >> 4..=l >> 4).any(|cz| env.blocks.state(cx * 16, 0, cz * 16).is_none()))
    }

    /// `Entity.updateFluidHeightAndDoFluidPushing`: how high a kind of fluid reaches above the feet,
    /// and the current's push on the velocity; whether any of it touches.
    fn update_fluid_height_and_push(&mut self, env: &Env, kind: FluidKind, strength: f64) -> bool {
        if self.touching_unloaded_chunk(env) {
            return false;
        }
        let b = self.bounds.deflate(0.001);
        let range = |a: usize| (b.min[a].floor() as i32, b.max[a].ceil() as i32);
        let ((i, j), (k, l), (m, n)) = (range(X), range(Y), range(Z));
        let mut height = 0.0f64;
        let mut touching = false;
        let mut push = Vec3::ZERO;
        let mut count = 0u32;
        for x in i..j {
            for y in k..l {
                for z in m..n {
                    let Some(fluid) = Self::fluid_at(env, x, y, z).filter(|f| f.kind == kind)
                    else {
                        continue;
                    };
                    // Java adds the int to the float height in `float`, then widens.
                    let top = f64::from(y as f32 + Self::fluid_height(env, (x, y, z), fluid));
                    if top >= b.min[Y] {
                        touching = true;
                        height = (top - b.min[Y]).max(height);
                        let mut flow = Self::fluid_flow(env, (x, y, z), fluid);
                        if height < 0.4 {
                            flow = flow.scale(height);
                        }
                        push = push.add(flow);
                        count += 1;
                    }
                }
            }
        }
        if push.length() > 0.0 {
            if count > 0 {
                push = push.scale(1.0 / f64::from(count));
            }
            let v = self.velocity;
            push = push.scale(strength);
            let least = 0.004_500_000_000_000_000_5;
            if v.x.abs() < 0.003 && v.z.abs() < 0.003 && push.length() < least {
                push = push.normalize().scale(least);
            }
            self.velocity = self.velocity.add(push);
        }
        match kind {
            FluidKind::Water => self.water_height = height,
            FluidKind::Lava => self.lava_height = height,
        }
        touching
    }

    fn is_in_lava(&self) -> bool {
        !self.first_tick && self.lava_height > 0.0
    }

    fn is_under_water(&self) -> bool {
        self.was_eye_in_water && self.in_water
    }

    /// `updateInWaterStateAndDoWaterCurrentPushing`: whether the body is in water now, the splash
    /// of going in, and the push of a current.
    fn update_in_water(&mut self, env: &Env) {
        let was_in_water = self.in_water;
        if self.update_fluid_height_and_push(env, FluidKind::Water, 0.014) {
            if !was_in_water && !self.first_tick {
                self.events.push(Event::Splash(self.velocity));
            }
            self.fall_distance = 0.0;
            self.in_water = true;
        } else {
            self.in_water = false;
        }
    }

    fn is_in_shallow_water(&self) -> bool {
        self.in_water && !self.is_under_water()
    }

    /// `Entity.baseTick`'s part that matters here: which fluids the player is in, and in which the
    /// eyes are, and whether that makes it swim.
    fn base_tick(&mut self, env: &Env) {
        self.water_height = 0.0;
        self.lava_height = 0.0;
        self.update_in_water(env);
        // Lava in the overworld; the Nether's pushes three times as hard.
        self.update_fluid_height_and_push(env, FluidKind::Lava, 0.002_333_333_333_333_333_5);

        self.was_eye_in_water = self.eye_in_water;
        self.eye_in_water = false;
        let eye = self.position.y + f64::from(self.eye_height());
        let at = (
            self.position.x.floor() as i32,
            eye.floor() as i32,
            self.position.z.floor() as i32,
        );
        if let Some(fluid) = Self::fluid_at(env, at.0, at.1, at.2) {
            let top = f64::from(at.1 as f32 + Self::fluid_height(env, at, fluid));
            if top > eye && fluid.kind == FluidKind::Water {
                self.eye_in_water = true;
            }
        }

        let here = self.block_position();
        let in_water_block =
            Self::fluid_at(env, here.0, here.1, here.2).is_some_and(|f| f.kind == FluidKind::Water);
        self.swimming = if self.swimming {
            self.sprinting && self.in_water
        } else {
            self.sprinting && self.is_under_water() && in_water_block
        };
        self.first_tick = false;
    }

    fn fluid_jump_threshold(&self) -> f64 {
        if self.eye_height() < 0.4 { 0.0 } else { 0.4 }
    }

    /// Whether the box moved by `(dx, dy, dz)` has no block and no fluid in it.
    fn is_free(&self, env: &Env, dx: f64, dy: f64, dz: f64) -> bool {
        let b = self.bounds.moved(Vec3::new(dx, dy, dz));
        if !self.no_collision(env, &b) {
            return false;
        }
        let range = |a: usize| (b.min[a].floor() as i32, b.max[a].ceil() as i32);
        let ((i, j), (k, l), (m, n)) = (range(X), range(Y), range(Z));
        !(i..j).any(|x| (k..l).any(|y| (m..n).any(|z| Self::fluid_at(env, x, y, z).is_some())))
    }

    /// `LivingEntity.getFluidFallingAdjustedMovement`: a slow sink, as the game lets a body drift down.
    fn fluid_falling_adjusted(&self, gravity: f64, falling: bool, v: Vec3) -> Vec3 {
        if gravity != 0.0 && !self.sprinting {
            let y = if falling
                && (v.y - 0.005).abs() >= 0.003
                && (v.y - gravity / 16.0).abs() < 0.003
            {
                -0.003
            } else {
                v.y - gravity / 16.0
            };
            Vec3::new(v.x, y, v.z)
        } else {
            v
        }
    }

    fn jump_out_of_fluid(&mut self, env: &Env, y_before: f64) {
        let v = self.velocity;
        if self.horizontal_collision
            && self.is_free(
                env,
                v.x,
                v.y + f64::from(0.6_f32) - self.position.y + y_before,
                v.z,
            )
        {
            self.velocity = Vec3::new(v.x, f64::from(0.3_f32), v.z);
        }
    }

    fn travel_in_water(
        &mut self,
        env: &Env,
        input: Vec3,
        gravity: f64,
        falling: bool,
        y_before: f64,
    ) {
        // No water movement efficiency (depth strider) on the bare player.
        let slow_down = if self.sprinting { 0.9_f32 } else { 0.8_f32 };
        self.move_relative(0.02, input);
        self.move_by(env, self.velocity);
        let mut v = self.velocity;
        if self.horizontal_collision && self.on_climbable(env) {
            v = Vec3::new(v.x, 0.2, v.z);
        }
        let v = v.multiply(
            f64::from(slow_down),
            f64::from(0.8_f32),
            f64::from(slow_down),
        );
        self.velocity = self.fluid_falling_adjusted(gravity, falling, v);
        self.jump_out_of_fluid(env, y_before);
    }

    fn travel_in_lava(
        &mut self,
        env: &Env,
        input: Vec3,
        gravity: f64,
        falling: bool,
        y_before: f64,
    ) {
        self.move_relative(0.02, input);
        self.move_by(env, self.velocity);
        if self.lava_height <= self.fluid_jump_threshold() {
            self.velocity = self.velocity.multiply(0.5, f64::from(0.8_f32), 0.5);
            self.velocity = self.fluid_falling_adjusted(gravity, falling, self.velocity);
        } else {
            self.velocity = self.velocity.scale(0.5);
        }
        if gravity != 0.0 {
            self.velocity = self.velocity.add(Vec3::new(0.0, -gravity / 4.0, 0.0));
        }
        self.jump_out_of_fluid(env, y_before);
    }

    fn travel_in_fluid(&mut self, env: &Env, input: Vec3) {
        let falling = self.velocity.y <= 0.0;
        let y_before = self.position.y;
        if self.in_water {
            self.travel_in_water(env, input, GRAVITY, falling, y_before);
        } else {
            self.travel_in_lava(env, input, GRAVITY, falling, y_before);
        }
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

    /// Crawling: in the swimming pose with no water to swim in.
    fn visually_crawling(&self) -> bool {
        self.pose == Pose::Swimming && !self.in_water
    }

    fn moving_slowly(&self) -> bool {
        self.crouching || self.visually_crawling()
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

    /// Food and the like are always enough here; running doesn't go on in shallow water.
    fn sprinting_possible(&self, flying: bool) -> bool {
        flying || !self.is_in_shallow_water()
    }

    fn can_start_sprinting(&self) -> bool {
        !self.sprinting
            && self.has_forward_impulse()
            && self.sprinting_possible(false)
            && (!self.moving_slowly() || self.is_under_water())
    }

    fn has_forward_impulse(&self) -> bool {
        self.move_vector.y > 1.0E-5
    }

    /// The game's `getLookAngle().y` for the pitch: how far the look points up.
    fn look_y(&self) -> f64 {
        let h = self.pitch * (std::f64::consts::PI / 180.0) as f32;
        f64::from(-mth::sin(f64::from(h)))
    }

    /// `Player.travel`, then the entity's, for a player in the world: swimming steers by the look.
    fn travel(&mut self, env: &Env, input: Vec3) {
        if self.swimming {
            let d = self.look_y();
            let e = if d < -0.2 { 0.085 } else { 0.06 };
            let (x, y, z) = (
                self.position.x,
                self.position.y + 1.0 - 0.1,
                self.position.z,
            );
            let fluid_above =
                Self::fluid_at(env, x.floor() as i32, y.floor() as i32, z.floor() as i32).is_some();
            if d <= 0.0 || self.jumping || fluid_above {
                self.velocity = self
                    .velocity
                    .add(Vec3::new(0.0, (d - self.velocity.y) * e, 0.0));
            }
        }
        if self.in_water || self.is_in_lava() {
            self.travel_in_fluid(env, input);
        } else {
            self.travel_in_air(env, input);
        }
    }

    /// One game tick (`Entity.baseTick`'s fluids, `LocalPlayer.aiStep`, `LivingEntity.aiStep` and
    /// `Player.tick`'s end).
    pub fn tick(&mut self, env: &Env, keys: Input) {
        self.old_position = self.position;
        self.moves.clear();
        self.events.clear();
        self.walked = 0.0;
        self.base_tick(env);

        // ---- the client's part: from the keys to what the entity reads ----
        if self.sprint_trigger_time > 0 {
            self.sprint_trigger_time -= 1;
        }
        let was_shift = self.keys.shift;
        let had_forward = self.has_forward_impulse();
        self.crouching = !self.swimming
            && self.fits(env, Pose::Crouching)
            && (self.keys.shift || !self.fits(env, Pose::Standing));
        self.move_vector = Vec2 {
            x: impulse(keys.left, keys.right),
            y: impulse(keys.forward, keys.backward),
        }
        .normalized();
        // A hop asked for by the last move is a jump pressed this tick.
        let keys = if self.auto_jump_time > 0 {
            self.auto_jump_time -= 1;
            Input { jump: true, ..keys }
        } else {
            keys
        };
        self.keys = keys;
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
        if self.sprinting {
            let stop = if self.swimming {
                !self.sprinting_possible(true)
                    || !self.in_water
                    || !self.has_forward_impulse() && !self.on_ground && !keys.shift
            } else {
                !self.sprinting_possible(false)
                    || !self.has_forward_impulse()
                    || self.horizontal_collision && !self.minor_horizontal_collision
            };
            if stop {
                self.sprinting = false;
            }
        }
        if self.in_water && keys.shift {
            // `goDownInWater`.
            self.velocity = self.velocity.add(Vec3::new(0.0, f64::from(-0.04_f32), 0.0));
        }

        // AbstractClientPlayer.aiStep: how hard the camera bobs, from the speed on the ground.
        self.bob_target = if self.on_ground && !self.swimming {
            (self.velocity.horizontal_distance_sqr().sqrt() as f32).min(0.1)
        } else {
            0.0
        };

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
            let lava = self.is_in_lava();
            let height = if lava {
                self.lava_height
            } else {
                self.water_height
            };
            let in_water = self.in_water && height > 0.0;
            let threshold = self.fluid_jump_threshold();
            let kick = f64::from(0.04_f32);
            if !in_water || self.on_ground && !(height > threshold) {
                if !lava || self.on_ground && !(height > threshold) {
                    if (self.on_ground || in_water && height <= threshold)
                        && self.no_jump_delay == 0
                    {
                        self.jump_from_ground(env);
                        self.no_jump_delay = 10;
                    }
                } else {
                    self.velocity = self.velocity.add(Vec3::new(0.0, kick, 0.0));
                }
            } else {
                self.velocity = self.velocity.add(Vec3::new(0.0, kick, 0.0));
            }
        } else {
            self.no_jump_delay = 0;
        }
        self.travel(
            env,
            Vec3::new(f64::from(self.xxa), 0.0, f64::from(self.zza)),
        );
        self.apply_effects_from_blocks(env);
        self.update_pose(env);
    }

    /// `Player.updatePlayerPose`.
    fn update_pose(&mut self, env: &Env) {
        if self.fits(env, Pose::Swimming) {
            let desired = if self.swimming {
                Pose::Swimming
            } else if self.keys.shift {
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
