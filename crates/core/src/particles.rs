//! The bits a block breaks into (DESIGN.md §13, 2026-12-02): the game's terrain particles. Breaking
//! a block spawns a little grid of them over its shape, flying outward; hitting one while mining
//! chips one off the face that was hit. Each falls and bounces off the blocks round it, as the
//! game's `Particle` moves, and goes after a short random life. Drawing is the caller's: a square
//! facing the camera, a quarter of the block's particle texture, at the light of where it is.
//! Particles are the client's own and its own random numbers drive them, as in the game.

use crate::block::{Face, StateId};
use crate::physics::{Aabb, Env, Vec3, collide_box};
use crate::random::JavaRandom;
use crate::shapes::Box6;

/// One bit of a block.
#[derive(Clone, Debug)]
pub struct Particle {
    pub position: Vec3,
    /// Where it was the tick before, to draw between the two.
    pub previous: Vec3,
    velocity: Vec3,
    bounds: Aabb,
    on_ground: bool,
    stopped: bool,
    age: i32,
    lifetime: i32,
    gravity: f32,
    friction: f32,
    /// Half the side of its square, in blocks.
    pub size: f32,
    /// Its colour: the block's tint, darkened (0.6).
    pub colour: [f32; 3],
    /// Which quarter-sized piece of the texture it shows: from 0 to 3 across and down.
    pub piece: [f32; 2],
    /// The block it came from: its texture, and the light used where its own place has none.
    pub state: StateId,
    pub block: (i32, i32, i32),
    removed: bool,
}

/// How many particles there can be at once; the oldest go first. The game's is 16384; the 3DS
/// draws far fewer (PARITY.md).
pub const LIMIT: usize = 2048;

fn bounds_at(p: Vec3, width: f32, height: f32) -> Aabb {
    let half = f64::from(width / 2.0);
    Aabb {
        min: [p.x - half, p.y, p.z - half],
        max: [p.x + half, p.y + f64::from(height), p.z + half],
    }
}

impl Particle {
    /// `TerrainParticle` with a push of (`dx`, `dy`, `dz`), from `random` (the particle's own, as
    /// the game makes each particle a fresh random): the base life, the push spread and normalised,
    /// the square's size, then the texture piece.
    fn terrain(
        random: &mut JavaRandom,
        at: Vec3,
        push: Vec3,
        state: StateId,
        block: (i32, i32, i32),
        tint: Option<[f32; 3]>,
    ) -> Self {
        let lifetime = (4.0 / (random.next_float() * 0.9 + 0.1)) as i32;
        let spread = |random: &mut JavaRandom| f64::from((random.next_float() * 2.0 - 1.0) * 0.4);
        let mut v = Vec3::new(
            push.x + spread(random),
            push.y + spread(random),
            push.z + spread(random),
        );
        let speed = f64::from((random.next_float() + random.next_float() + 1.0) * 0.15);
        let length = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
        let scale = |c: f64| c / length * speed * f64::from(0.4_f32);
        v = Vec3::new(scale(v.x), scale(v.y) + f64::from(0.1_f32), scale(v.z));
        let size = 0.1 * (random.next_float() * 0.5 + 0.5) * 2.0 / 2.0;
        let mut colour = [0.6_f32; 3];
        if let Some(tint) = tint {
            for (c, t) in colour.iter_mut().zip(tint) {
                *c *= t;
            }
        }
        let piece = [random.next_float() * 3.0, random.next_float() * 3.0];
        Self {
            position: at,
            previous: at,
            velocity: v,
            bounds: bounds_at(at, 0.2, 0.2),
            on_ground: false,
            stopped: false,
            age: 0,
            lifetime,
            gravity: 1.0,
            friction: 0.98,
            size,
            colour,
            piece,
            state,
            block,
            removed: false,
        }
    }

    pub fn alive(&self) -> bool {
        !self.removed
    }

    /// `Particle.tick`: older, and when past its life gone; else falls, moves and slows.
    pub fn tick(&mut self, env: &Env) {
        self.previous = self.position;
        let age = self.age;
        self.age += 1;
        if age >= self.lifetime {
            self.removed = true;
            return;
        }
        self.velocity.y -= 0.04 * f64::from(self.gravity);
        self.move_by(env, self.velocity);
        let friction = f64::from(self.friction);
        self.velocity = Vec3::new(
            self.velocity.x * friction,
            self.velocity.y * friction,
            self.velocity.z * friction,
        );
        if self.on_ground {
            self.velocity.x *= f64::from(0.7_f32);
            self.velocity.z *= f64::from(0.7_f32);
        }
    }

    /// `Particle.move`: cut short by the blocks; a particle stopped dead in its fall stays there.
    fn move_by(&mut self, env: &Env, wanted: Vec3) {
        if self.stopped {
            return;
        }
        let mut moved = wanted;
        let any = wanted.x != 0.0 || wanted.y != 0.0 || wanted.z != 0.0;
        if any && wanted.x * wanted.x + wanted.y * wanted.y + wanted.z * wanted.z < 100.0 * 100.0 {
            moved = collide_box(env, &self.bounds, wanted);
        }
        if moved.x != 0.0 || moved.y != 0.0 || moved.z != 0.0 {
            self.bounds = self.bounds.moved(moved);
            self.position = Vec3::new(
                (self.bounds.min[0] + self.bounds.max[0]) / 2.0,
                self.bounds.min[1],
                (self.bounds.min[2] + self.bounds.max[2]) / 2.0,
            );
        }
        if wanted.y.abs() >= f64::from(1.0e-5_f32) && moved.y.abs() < f64::from(1.0e-5_f32) {
            self.stopped = true;
        }
        self.on_ground = wanted.y != moved.y && wanted.y < 0.0;
        if wanted.x != moved.x {
            self.velocity.x = 0.0;
        }
        if wanted.z != moved.z {
            self.velocity.z = 0.0;
        }
    }

    /// `setPower` and `scale` for the chip of a block being mined.
    fn chip(mut self) -> Self {
        let power = f64::from(0.2_f32);
        self.velocity.x *= power;
        self.velocity.y = (self.velocity.y - f64::from(0.1_f32)) * power + f64::from(0.1_f32);
        self.velocity.z *= power;
        self.size *= 0.6;
        // `setSize(0.12, 0.12)`: the box keeps its middle and its bottom.
        let (w, h) = (0.2_f32 * 0.6, 0.2_f32 * 0.6);
        let b = self.bounds;
        let x = (b.min[0] + b.max[0] - f64::from(w)) / 2.0;
        let z = (b.min[2] + b.max[2] - f64::from(w)) / 2.0;
        self.bounds = Aabb {
            min: [x, b.min[1], z],
            max: [x + f64::from(w), b.min[1] + f64::from(h), z + f64::from(w)],
        };
        self
    }

    /// The texture rectangle it shows, as fractions of the sprite: (u0, u1, v0, v1) as the game has
    /// them (u0 is the right edge of the piece, so the picture is mirrored).
    pub fn uvs(&self) -> [f32; 4] {
        let [u, v] = self.piece;
        [(u + 1.0) / 4.0, u / 4.0, v / 4.0, (v + 1.0) / 4.0]
    }
}

/// `ClientLevel.addDestroyBlockEffect`: a grid of bits over each box of the block's outline, at
/// least two along each side and one a quarter block, each pushed out from the middle. `seeds`
/// gives each particle's random.
pub fn destroy(
    boxes: &[Box6],
    state: StateId,
    (bx, by, bz): (i32, i32, i32),
    tint: Option<[f32; 3]>,
    seeds: &mut JavaRandom,
    out: &mut Vec<Particle>,
) {
    for b in boxes {
        let size = [0, 1, 2].map(|a| (b[a + 3] - b[a]).min(1.0));
        let count = size.map(|s| ((s / 0.25).ceil() as i32).max(2));
        for p in 0..count[0] {
            for q in 0..count[1] {
                for r in 0..count[2] {
                    let s = (f64::from(p) + 0.5) / f64::from(count[0]);
                    let t = (f64::from(q) + 0.5) / f64::from(count[1]);
                    let u = (f64::from(r) + 0.5) / f64::from(count[2]);
                    let at = Vec3::new(
                        f64::from(bx) + s * size[0] + b[0],
                        f64::from(by) + t * size[1] + b[1],
                        f64::from(bz) + u * size[2] + b[2],
                    );
                    let mut random = JavaRandom::new(seeds.next_long());
                    out.push(Particle::terrain(
                        &mut random,
                        at,
                        Vec3::new(s - 0.5, t - 0.5, u - 0.5),
                        state,
                        (bx, by, bz),
                        tint,
                    ));
                }
            }
        }
    }
}

/// `ClientLevel.addBreakingBlockEffect`: one small, slow chip just off the face hit, somewhere
/// over the bounds of the block's outline.
pub fn crack(
    boxes: &[Box6],
    state: StateId,
    (bx, by, bz): (i32, i32, i32),
    face: Face,
    tint: Option<[f32; 3]>,
    seeds: &mut JavaRandom,
) -> Option<Particle> {
    let first = boxes.first()?;
    let mut b = *first;
    for other in boxes {
        for a in 0..3 {
            b[a] = b[a].min(other[a]);
            b[a + 3] = b[a + 3].max(other[a + 3]);
        }
    }
    let inset = f64::from(0.2_f32);
    let edge = f64::from(0.1_f32);
    let mut random = seeds.clone();
    let mut along = |a: usize, base: i32| {
        f64::from(base) + random.next_double() * (b[a + 3] - b[a] - inset) + edge + b[a]
    };
    let mut at = [along(0, bx), along(1, by), along(2, bz)];
    match face {
        Face::Down => at[1] = f64::from(by) + b[1] - edge,
        Face::Up => at[1] = f64::from(by) + b[4] + edge,
        Face::North => at[2] = f64::from(bz) + b[2] - edge,
        Face::South => at[2] = f64::from(bz) + b[5] + edge,
        Face::West => at[0] = f64::from(bx) + b[0] - edge,
        Face::East => at[0] = f64::from(bx) + b[3] + edge,
    }
    *seeds = random;
    let mut own = JavaRandom::new(seeds.next_long());
    Some(
        Particle::terrain(
            &mut own,
            Vec3::new(at[0], at[1], at[2]),
            Vec3::ZERO,
            state,
            (bx, by, bz),
            tint,
        )
        .chip(),
    )
}

/// The particles alive, oldest first.
#[derive(Default)]
pub struct Particles {
    pub list: Vec<Particle>,
}

impl Particles {
    pub fn add(&mut self, new: impl IntoIterator<Item = Particle>) {
        self.list.extend(new);
        if self.list.len() > LIMIT {
            let extra = self.list.len() - LIMIT;
            self.list.drain(..extra);
        }
    }

    pub fn tick(&mut self, env: &Env) {
        for p in &mut self.list {
            p.tick(env);
        }
        self.list.retain(Particle::alive);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_block_breaks_into_sixty_four_bits_and_a_slab_into_thirty_two() {
        let mut seeds = JavaRandom::new(1);
        let mut out = Vec::new();
        destroy(
            &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            StateId(1),
            (0, 0, 0),
            None,
            &mut seeds,
            &mut out,
        );
        assert_eq!(out.len(), 64);
        out.clear();
        destroy(
            &[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]],
            StateId(1),
            (0, 0, 0),
            None,
            &mut seeds,
            &mut out,
        );
        assert_eq!(out.len(), 32);
        // A torch-thin box still gets two a side.
        out.clear();
        destroy(
            &[[0.4, 0.0, 0.4, 0.6, 0.6, 0.6]],
            StateId(1),
            (0, 0, 0),
            None,
            &mut seeds,
            &mut out,
        );
        assert_eq!(out.len(), 2 * 3 * 2);
        for p in &out {
            assert!((1..=40).contains(&p.lifetime), "{}", p.lifetime);
            assert!(p.size > 0.049 && p.size <= 0.1, "{}", p.size);
            assert!(p.piece.iter().all(|c| (0.0..3.0).contains(c)));
            assert_eq!(p.colour, [0.6; 3]);
        }
    }

    #[test]
    fn a_chip_starts_just_off_the_face_hit() {
        let mut seeds = JavaRandom::new(2);
        let p = crack(
            &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            StateId(1),
            (3, 4, 5),
            Face::Up,
            Some([0.5, 1.0, 0.5]),
            &mut seeds,
        )
        .unwrap();
        assert!((p.position.y - (5.0 + f64::from(0.1_f32))).abs() < 1e-9);
        assert!((3.1..3.9).contains(&p.position.x) && (5.1..5.9).contains(&p.position.z));
        assert_eq!(p.colour, [0.3, 0.6, 0.3]);
        assert!(p.size < 0.061);
    }
}
