//! Small models with a line or two of their own: fish tails and fins, boats' paddles, arrows
//! quivering, ghast tentacles, endermites, magma cubes, squid, creepers, phantoms, the end
//! crystal, wind charges, shulker bullets, the riptide spin.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_assets::joml::{Mat3, Quat};
use n3dsr_core::mth::{self, java_max, wrap_degrees};

use super::humanoid::{DEGREES, PI, cos, sin};
use crate::state::State;
use crate::{PartPose, child};

/// `(float) (Math.PI / n)`.
fn pi_over(n: f64) -> f32 {
    (std::f64::consts::PI / n) as f32
}

/// `ModelPart.rotateBy`: a turn applied on top of the part's own rotation.
fn rotate_by(part: &mut PartPose, turn: &Quat) {
    let [x, y, z] = part.rotation;
    part.rotation = Mat3::rotation_zyx(z, y, x).rotate(turn).euler_angles_zyx();
}

/// Parts named `<prefix><n>` for `n` in `0..count`, children of the root.
fn numbered(layer: &Layer, prefix: &str, count: usize) -> Option<Vec<usize>> {
    (0..count)
        .map(|i| child(layer, 0, &format!("{prefix}{i}")))
        .collect()
}

/// A fish's tail swishing, faster out of water (`CodModel`, `TadpoleModel`, the tropical
/// fish's): `-out × reach × sin(rate × age)`, `out` 1 in water and 1.5 out of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Swish {
    tail: usize,
    reach: f32,
    rate: f32,
}

impl Swish {
    pub(super) fn find(layer: &Layer, tail: &str, reach: f32, rate: f32) -> Option<Swish> {
        Some(Swish {
            tail: child(layer, 0, tail)?,
            reach,
            rate,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let out = if s.living.is_in_water { 1.0 } else { 1.5 };
        p[self.tail].rotation[1] = -out * self.reach * sin(self.rate * s.living.age_in_ticks);
    }
}

/// `SalmonModel`: the back half of the body swishing, faster and wider out of water.
pub(super) fn salmon(back: usize, s: &State, p: &mut [PartPose]) {
    let (reach, rate) = if s.living.is_in_water {
        (1.0, 1.0)
    } else {
        (1.3, 1.7)
    };
    p[back].rotation[1] = -reach * 0.25 * sin(rate * 0.6 * s.living.age_in_ticks);
}

/// A pufferfish's fins fanning, at any size.
pub(super) fn pufferfish([left, right]: [usize; 2], s: &State, p: &mut [PartPose]) {
    let fan = sin(s.living.age_in_ticks * 0.2);
    p[right].rotation[2] = -0.2 + 0.4 * fan;
    p[left].rotation[2] = 0.2 - 0.4 * fan;
}

/// `AbstractBoatModel` (boats, rafts, with or without a chest): each paddle rowing on its own
/// time.
pub(super) fn boat([left, right]: [usize; 2], s: &State, p: &mut [PartPose]) {
    let b = s.kind.boat();
    for (time, paddle, is_right) in [
        (b.rowing_time_left, left, false),
        (b.rowing_time_right, right, true),
    ] {
        p[paddle].rotation[0] =
            mth::clamped_lerp((sin(-time) + 1.0) / 2.0, -pi_over(3.0), -pi_over(12.0));
        p[paddle].rotation[1] =
            mth::clamped_lerp((sin(-time + 1.0) + 1.0) / 2.0, -pi_over(4.0), pi_over(4.0));
        if is_right {
            p[paddle].rotation[1] = PI - p[paddle].rotation[1];
        }
    }
}

/// `ArrowModel`: quivering where it's stuck.
pub(super) fn arrow(s: &State, p: &mut [PartPose]) {
    let shake = s.kind.arrow().shake;
    if shake > 0.0 {
        let quiver = -sin(shake * 3.0) * shake;
        p[0].rotation[2] += quiver * DEGREES;
    }
}

/// `GhastModel` (and the happy ghast's): tentacles waving, each a little behind the last.
pub(super) fn tentacles(tentacles: &[usize], s: &State, p: &mut [PartPose]) {
    for (i, &tentacle) in tentacles.iter().enumerate() {
        p[tentacle].rotation[0] = 0.2 * sin(s.living.age_in_ticks * 0.3 + i as f32) + 0.4;
    }
}

/// `EndermiteModel`: the segments wriggling side to side, the middle one least.
pub(super) fn endermite(segments: &[usize], s: &State, p: &mut [PartPose]) {
    let age = s.living.age_in_ticks;
    for (i, &segment) in segments.iter().enumerate() {
        let phase = age * 0.9 + i as f32 * 0.15 * PI;
        let off_middle = (i as i32 - 2).wrapping_abs();
        p[segment].rotation[1] = cos(phase) * PI * 0.01 * (1 + off_middle) as f32;
        p[segment].position[0] = sin(phase) * PI * 0.1 * off_middle as f32;
    }
}

/// `MagmaCubeModel`: its slices spreading apart as it squishes.
pub(super) fn magma_cube(slices: &[usize], s: &State, p: &mut [PartPose]) {
    let squish = java_max(0.0, s.kind.slime().squish);
    for (i, &slice) in slices.iter().enumerate() {
        p[slice].position[1] = -(4 - i as i32) as f32 * squish * 1.7;
    }
}

/// `SpinAttackEffectModel`: the riptide's two rings spinning, the outer faster.
pub(super) fn spin_attack(boxes: &[usize], s: &State, p: &mut [PartPose]) {
    for (i, &ring) in boxes.iter().enumerate() {
        let turned = s.living.age_in_ticks * -(45 + (i as i32 + 1) * 5) as f32;
        p[ring].rotation[1] = wrap_degrees(turned) * DEGREES;
    }
}

/// `SquidModel`: all its tentacles at one angle.
pub(super) fn squid(tentacles: &[usize], s: &State, p: &mut [PartPose]) {
    for &tentacle in tentacles {
        p[tentacle].rotation[0] = s.kind.squid().tentacle_angle;
    }
}

/// `CreeperModel`: the look, and a quadruped's walk. (The game's fields name its legs crosswise,
/// so these go by the parts' own names.)
#[derive(Debug, Clone, PartialEq)]
pub struct Creeper {
    head: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
}

impl Creeper {
    pub(super) fn find(layer: &Layer) -> Option<Creeper> {
        let at = |name| child(layer, 0, name);
        Some(Creeper {
            head: at("head")?,
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        p[self.left_hind_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        p[self.right_hind_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[self.left_front_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[self.right_front_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
    }
}

/// `PhantomModel`: wings flapping, the tail swaying with them.
#[derive(Debug, Clone, PartialEq)]
pub struct Phantom {
    tail_base: usize,
    tail_tip: usize,
    left_wing_base: usize,
    left_wing_tip: usize,
    right_wing_base: usize,
    right_wing_tip: usize,
}

impl Phantom {
    pub(super) fn find(layer: &Layer) -> Option<Phantom> {
        let body = child(layer, 0, "body")?;
        let tail_base = child(layer, body, "tail_base")?;
        let left_wing_base = child(layer, body, "left_wing_base")?;
        let right_wing_base = child(layer, body, "right_wing_base")?;
        Some(Phantom {
            tail_tip: child(layer, tail_base, "tail_tip")?,
            left_wing_tip: child(layer, left_wing_base, "left_wing_tip")?,
            right_wing_tip: child(layer, right_wing_base, "right_wing_tip")?,
            tail_base,
            left_wing_base,
            right_wing_base,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let flap = s.kind.phantom().flap_time * 7.448451 * DEGREES;
        p[self.left_wing_base].rotation[2] = cos(flap) * 16.0 * DEGREES;
        p[self.left_wing_tip].rotation[2] = cos(flap) * 16.0 * DEGREES;
        p[self.right_wing_base].rotation[2] = -p[self.left_wing_base].rotation[2];
        p[self.right_wing_tip].rotation[2] = -p[self.left_wing_tip].rotation[2];
        p[self.tail_base].rotation[0] = -(5.0 + cos(flap * 2.0) * 5.0) * DEGREES;
        p[self.tail_tip].rotation[0] = -(5.0 + cos(flap * 2.0) * 5.0) * DEGREES;
    }
}

/// `EndCrystalModel`: bobbing, its glass cubes tumbling on a tilted axis.
#[derive(Debug, Clone, PartialEq)]
pub struct EndCrystal {
    base: usize,
    outer_glass: usize,
    inner_glass: usize,
    cube: usize,
}

impl EndCrystal {
    pub(super) fn find(layer: &Layer) -> Option<EndCrystal> {
        let outer_glass = child(layer, 0, "outer_glass")?;
        let inner_glass = child(layer, outer_glass, "inner_glass")?;
        Some(EndCrystal {
            base: child(layer, 0, "base")?,
            cube: child(layer, inner_glass, "cube")?,
            outer_glass,
            inner_glass,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let age = s.living.age_in_ticks;
        p[self.base].visible = s.kind.end_crystal().shows_bottom;
        let spin = age * 3.0;
        // `EndCrystalRenderer.getY`: the bob, in blocks.
        let bob = {
            let t = sin(age * 0.2) / 2.0 + 0.5;
            (t * t + t) * 0.4 - 1.4
        } * 16.0;
        p[self.outer_glass].position[1] += bob / 2.0;
        // The tilt: a third of a turn about the axis halfway between x and z.
        let sin_45 = mth::real_sin(std::f64::consts::FRAC_PI_4) as f32;
        let third = pi_over(3.0);
        let outer = Quat::rotation_y(spin * DEGREES).rotate_axis(third, sin_45, 0.0, sin_45);
        rotate_by(&mut p[self.outer_glass], &outer);
        let inner = Quat::angle_axis(third, sin_45, 0.0, sin_45).rotate_y(spin * DEGREES);
        rotate_by(&mut p[self.inner_glass], &inner);
        rotate_by(&mut p[self.cube], &inner);
    }
}

/// `WindChargeModel`: the charge and its wind spinning opposite ways.
pub(super) fn wind_charge([wind, charge]: [usize; 2], s: &State, p: &mut [PartPose]) {
    let age = s.living.age_in_ticks;
    p[charge].rotation[1] = -age * 16.0 * DEGREES;
    p[wind].rotation[1] = age * 16.0 * DEGREES;
}

/// `ShulkerBulletModel`: turned along its flight.
pub(super) fn shulker_bullet(main: usize, s: &State, p: &mut [PartPose]) {
    p[main].rotation[1] = s.living.y_rot * DEGREES;
    p[main].rotation[0] = s.living.x_rot * DEGREES;
}

/// The parts the small families move, by family.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Small {
    /// Nothing but its rest pose (leash knots, llama spit, minecarts, slimes).
    Rest,
    Swish(Swish),
    Salmon(usize),
    Pufferfish([usize; 2]),
    Boat([usize; 2]),
    Arrow,
    Tentacles(Vec<usize>),
    Endermite(Vec<usize>),
    MagmaCube(Vec<usize>),
    SpinAttack(Vec<usize>),
    Squid(Vec<usize>),
    Creeper(Creeper),
    Phantom(Phantom),
    EndCrystal(EndCrystal),
    WindCharge([usize; 2]),
    ShulkerBullet(usize),
}

impl Small {
    /// The family for a layer of `entity`'s, if it's one of these.
    pub(super) fn find(layer: &Layer, entity: &str, part: &str) -> Option<Option<Small>> {
        let pair = |a: &str, b: &str| Some([child(layer, 0, a)?, child(layer, 0, b)?]);
        Some(match (entity, part) {
            ("leash_knot" | "llama_spit" | "slime", _) => Some(Small::Rest),
            (minecart, "main") if minecart.ends_with("minecart") => Some(Small::Rest),
            ("cod", "main") => Swish::find(layer, "tail_fin", 0.45, 0.6).map(Small::Swish),
            ("tadpole", "main") => Swish::find(layer, "tail", 0.25, 0.3).map(Small::Swish),
            ("tropical_fish_large" | "tropical_fish_small", _) => {
                Swish::find(layer, "tail", 0.45, 0.6).map(Small::Swish)
            }
            ("salmon" | "salmon_large" | "salmon_small", "main") => {
                child(layer, 0, "body_back").map(Small::Salmon)
            }
            ("pufferfish_big" | "pufferfish_medium", "main") => {
                pair("left_blue_fin", "right_blue_fin").map(Small::Pufferfish)
            }
            ("pufferfish_small", "main") => pair("left_fin", "right_fin").map(Small::Pufferfish),
            (boat, "main") if boat.starts_with("boat/") || boat.starts_with("chest_boat/") => {
                pair("left_paddle", "right_paddle").map(Small::Boat)
            }
            ("arrow", "main") => Some(Small::Arrow),
            ("ghast", "main") => numbered(layer, "tentacle", 9).map(Small::Tentacles),
            ("endermite", "main") => numbered(layer, "segment", 4).map(Small::Endermite),
            ("magma_cube", "main") => numbered(layer, "cube", 8).map(Small::MagmaCube),
            ("spin_attack", "main") => numbered(layer, "box", 2).map(Small::SpinAttack),
            ("squid" | "glow_squid", "main") => numbered(layer, "tentacle", 8).map(Small::Squid),
            ("creeper", _) => Creeper::find(layer).map(Small::Creeper),
            ("phantom", "main") => Phantom::find(layer).map(Small::Phantom),
            ("end_crystal", "main") => EndCrystal::find(layer).map(Small::EndCrystal),
            ("wind_charge", "main") => {
                let bone = child(layer, 0, "bone")?;
                Some(Small::WindCharge([
                    child(layer, bone, "wind")?,
                    child(layer, bone, "wind_charge")?,
                ]))
            }
            ("shulker_bullet", "main") => child(layer, 0, "main").map(Small::ShulkerBullet),
            _ => return None,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        match self {
            Small::Rest => {}
            Small::Swish(f) => f.setup(s, p),
            Small::Salmon(back) => salmon(*back, s, p),
            Small::Pufferfish(fins) => pufferfish(*fins, s, p),
            Small::Boat(paddles) => boat(*paddles, s, p),
            Small::Arrow => arrow(s, p),
            Small::Tentacles(t) => tentacles(t, s, p),
            Small::Endermite(t) => endermite(t, s, p),
            Small::MagmaCube(t) => magma_cube(t, s, p),
            Small::SpinAttack(t) => spin_attack(t, s, p),
            Small::Squid(t) => squid(t, s, p),
            Small::Creeper(c) => c.setup(s, p),
            Small::Phantom(f) => f.setup(s, p),
            Small::EndCrystal(c) => c.setup(s, p),
            Small::WindCharge(parts) => wind_charge(*parts, s, p),
            Small::ShulkerBullet(main) => shulker_bullet(*main, s, p),
        }
    }
}
