//! Anything shaped like a player (`HumanoidModel`): the look, walking, riding, each arm holding
//! what it holds (bows, crossbows, tridents, shields, spyglasses, horns, brushes, spears), the
//! attack swing, crouching, the idle arm bob, swimming. Zombies, skeletons, piglins, endermen,
//! armor stands and the player build on it.
//!
//! The arithmetic keeps the game's: `float` throughout, each product in its order. `pose_vanilla.rs`
//! checks it bit for bit.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth::{self, clamp, java_clamp, lerp, rot_lerp_rad};

use crate::ease;
use crate::state::{Arm, ArmPose, Hand, Humanoid as HumanoidState, Kinetic, Living, Swing};
use crate::{PartPose, child};

pub(super) const PI: f32 = std::f64::consts::PI as f32;
pub(super) const DEGREES: f32 = (std::f64::consts::PI / 180.0) as f32;
pub(super) const QUARTER_TURN: f32 = std::f64::consts::FRAC_PI_2 as f32;

pub(super) fn sin(x: f32) -> f32 {
    mth::sin(x as f64)
}

pub(super) fn cos(x: f32) -> f32 {
    mth::cos(x as f64)
}

/// `(float) (Math.PI / n)`, as the game writes its fractions of a turn.
const fn pi_over(n: f64) -> f32 {
    (std::f64::consts::PI / n) as f32
}

/// The parts a humanoid moves, by index in its layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Humanoid {
    pub(super) head: usize,
    pub(super) hat: usize,
    pub(super) body: usize,
    pub(super) right_arm: usize,
    pub(super) left_arm: usize,
    pub(super) right_leg: usize,
    pub(super) left_leg: usize,
}

/// The parts the arm helpers move: anything with a head and two arms (humanoids, illagers).
pub(super) trait Limbs {
    fn head(&self) -> usize;
    fn right_arm(&self) -> usize;
    fn left_arm(&self) -> usize;
}

impl Limbs for Humanoid {
    fn head(&self) -> usize {
        self.head
    }
    fn right_arm(&self) -> usize {
        self.right_arm
    }
    fn left_arm(&self) -> usize {
        self.left_arm
    }
}

/// What a family does in place of the humanoid attack swing (`setupAttackAnimation`, which the
/// humanoid code calls partway through).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Attack {
    Humanoid,
    /// A piglin swinging its sword: down, both arms.
    PiglinMelee,
}

impl Humanoid {
    pub(super) fn find(layer: &Layer) -> Option<Humanoid> {
        let head = child(layer, 0, "head")?;
        Some(Humanoid {
            head,
            hat: child(layer, head, "hat")?,
            body: child(layer, 0, "body")?,
            right_arm: child(layer, 0, "right_arm")?,
            left_arm: child(layer, 0, "left_arm")?,
            right_leg: child(layer, 0, "right_leg")?,
            left_leg: child(layer, 0, "left_leg")?,
        })
    }

    pub(super) fn arm(&self, arm: Arm) -> usize {
        match arm {
            Arm::Left => self.left_arm,
            Arm::Right => self.right_arm,
        }
    }

    pub(super) fn setup(
        &self,
        living: &Living,
        h: &HumanoidState,
        attack: Attack,
        p: &mut [PartPose],
    ) {
        let swim = h.swim_amount;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        if h.is_fall_flying {
            p[self.head].rotation[0] = -pi_over(4.0);
        } else if swim > 0.0 {
            let x = p[self.head].rotation[0];
            p[self.head].rotation[0] = rot_lerp_rad(swim, x, -pi_over(4.0));
        }

        // Walking: arms and legs in opposite pairs, slower while flying (speed_value).
        let walked = living.walk_animation_pos;
        let speed = living.walk_animation_speed;
        let along = cos(walked * 0.6662);
        let against = cos(walked * 0.6662 + PI);
        p[self.right_arm].rotation[0] = against * 2.0 * speed * 0.5 / h.speed_value;
        p[self.left_arm].rotation[0] = along * 2.0 * speed * 0.5 / h.speed_value;
        p[self.right_leg].rotation[0] = along * 1.4 * speed / h.speed_value;
        p[self.left_leg].rotation[0] = against * 1.4 * speed / h.speed_value;
        p[self.right_leg].rotation[1] = 0.005;
        p[self.left_leg].rotation[1] = -0.005;
        p[self.right_leg].rotation[2] = 0.005;
        p[self.left_leg].rotation[2] = -0.005;

        if h.is_passenger {
            p[self.right_arm].rotation[0] += -pi_over(5.0);
            p[self.left_arm].rotation[0] += -pi_over(5.0);
            p[self.right_leg].rotation = [-1.4137167, pi_over(10.0), 0.07853982];
            p[self.left_leg].rotation = [-1.4137167, -pi_over(10.0), -0.07853982];
        }

        // Each arm's pose. The arm that's using an item, or holding something two-handed, goes
        // first; then the other, unless the first one posed it too.
        let right_handed = h.main_arm == Arm::Right;
        let right_first = if h.is_using_item {
            (h.use_item_hand == Hand::Main) == right_handed
        } else {
            let two_handed = if right_handed {
                h.left_arm_pose.is_two_handed()
            } else {
                h.right_arm_pose.is_two_handed()
            };
            right_handed == two_handed
        };
        if right_first {
            self.pose_arm(Arm::Right, h, p);
            if !h.right_arm_pose.affects_offhand_pose() {
                self.pose_arm(Arm::Left, h, p);
            }
        } else {
            self.pose_arm(Arm::Left, h, p);
            if !h.left_arm_pose.affects_offhand_pose() {
                self.pose_arm(Arm::Right, h, p);
            }
        }

        match attack {
            Attack::PiglinMelee if h.attack_time > 0.0 => {
                swing_weapon_down(self, h.main_arm, h.attack_time, living.age_in_ticks, p)
            }
            _ => self.attack(living, h, p),
        }

        if h.is_crouching {
            p[self.body].rotation[0] = 0.5;
            p[self.right_arm].rotation[0] += 0.4;
            p[self.left_arm].rotation[0] += 0.4;
            p[self.right_leg].position[2] += 4.0;
            p[self.left_leg].position[2] += 4.0;
            p[self.head].position[1] += 4.2;
            p[self.body].position[1] += 3.2;
            p[self.left_arm].position[1] += 3.2;
            p[self.right_arm].position[1] += 3.2;
        }

        // The idle sway, but not while looking through a spyglass.
        if h.right_arm_pose != ArmPose::Spyglass {
            bob(&mut p[self.right_arm], living.age_in_ticks, 1.0);
        }
        if h.left_arm_pose != ArmPose::Spyglass {
            bob(&mut p[self.left_arm], living.age_in_ticks, -1.0);
        }

        if swim > 0.0 {
            self.swim(living, h, p);
        }
    }

    fn pose_arm(&self, arm: Arm, h: &HumanoidState, p: &mut [PartPose]) {
        let right = arm == Arm::Right;
        let (this, pose) = match arm {
            Arm::Right => (self.right_arm, h.right_arm_pose),
            Arm::Left => (self.left_arm, h.left_arm_pose),
        };
        let [head_x, head_y, _] = p[self.head].rotation;
        // Which way this arm turns outward, for the poses mirrored between the arms.
        let out = if right { -1.0 } else { 1.0 };
        match pose {
            ArmPose::Empty => p[this].rotation[1] = 0.0,
            ArmPose::Item => {
                p[this].rotation[0] = p[this].rotation[0] * 0.5 - pi_over(10.0);
                p[this].rotation[1] = 0.0;
            }
            ArmPose::Block => {
                // A shield up, following the look a little.
                let x = p[this].rotation[0];
                p[this].rotation[0] = x * 0.5 - 0.9424779
                    + clamp(
                        head_x,
                        (-std::f64::consts::PI * 4.0 / 9.0) as f32,
                        0.43633232,
                    );
                p[this].rotation[1] = (if right { -30.0 } else { 30.0 }) * DEGREES
                    + clamp(head_y, -pi_over(6.0), pi_over(6.0));
            }
            ArmPose::BowAndArrow => {
                // Both arms out along the look, the drawing one a little wider.
                if right {
                    p[self.right_arm].rotation[1] = -0.1 + head_y;
                    p[self.left_arm].rotation[1] = 0.1 + head_y + 0.4;
                } else {
                    p[self.right_arm].rotation[1] = -0.1 + head_y - 0.4;
                    p[self.left_arm].rotation[1] = 0.1 + head_y;
                }
                p[self.right_arm].rotation[0] = -QUARTER_TURN + head_x;
                p[self.left_arm].rotation[0] = -QUARTER_TURN + head_x;
            }
            ArmPose::ThrowTrident => {
                p[this].rotation[0] = p[this].rotation[0] * 0.5 - PI;
                p[this].rotation[1] = 0.0;
            }
            ArmPose::CrossbowCharge => crossbow_charge(
                self,
                h.max_crossbow_charge_duration,
                h.ticks_using_item,
                right,
                p,
            ),
            ArmPose::CrossbowHold => crossbow_hold(self, right, p),
            ArmPose::Spyglass => {
                let crouch = if h.is_crouching { pi_over(12.0) } else { 0.0 };
                p[this].rotation[0] = clamp(head_x - 1.9198622 - crouch, -2.4, 3.3);
                p[this].rotation[1] = head_y + out * pi_over(12.0);
            }
            ArmPose::TootHorn => {
                p[this].rotation[0] = clamp(head_x, -1.2, 1.2) - 1.4835298;
                p[this].rotation[1] = head_y + out * pi_over(6.0);
            }
            ArmPose::Brush => {
                p[this].rotation[0] = p[this].rotation[0] * 0.5 - pi_over(5.0);
                p[this].rotation[1] = 0.0;
            }
            ArmPose::Spear => spear_use(this, self.head, right, h.kinetic_for(arm), h, p),
        }
    }

    /// `setupAttackAnimation`: the body twists into the swing, and the swinging arm comes down
    /// (or, with a spear, thrusts).
    fn attack(&self, living: &Living, h: &HumanoidState, p: &mut [PartPose]) {
        let f = h.attack_time;
        if f <= 0.0 {
            return;
        }
        let mut twist = sin(mth::sqrt(f) * (std::f64::consts::PI * 2.0) as f32) * 0.2;
        if h.attack_arm == Arm::Left {
            twist *= -1.0;
        }
        p[self.body].rotation[1] = twist;
        let age = living.age_scale;
        p[self.right_arm].position[2] = sin(twist) * 5.0 * age;
        p[self.right_arm].position[0] = -cos(twist) * 5.0 * age;
        p[self.left_arm].position[2] = -sin(twist) * 5.0 * age;
        p[self.left_arm].position[0] = cos(twist) * 5.0 * age;
        p[self.right_arm].rotation[1] += twist;
        p[self.left_arm].rotation[1] += twist;
        p[self.left_arm].rotation[0] += twist;
        match h.swing {
            Swing::Whack => {
                let eased = ease::out_quart(f);
                let down = sin(eased * PI);
                let follow = sin(f * PI) * -(p[self.head].rotation[0] - 0.7) * 0.75;
                let arm = self.arm(h.attack_arm);
                p[arm].rotation[0] -= down * 1.2 + follow;
                p[arm].rotation[1] += twist * 2.0;
                p[arm].rotation[2] += sin(f * PI) * -0.4;
            }
            Swing::None => {}
            Swing::Stab => {
                // The twist is taken back out, and the arm thrusts forward and back.
                p[self.right_arm].rotation[1] -= twist;
                p[self.left_arm].rotation[1] -= twist;
                p[self.left_arm].rotation[0] -= twist;
                let reach = ease::in_out_sine(progress(f, 0.0, 0.05));
                let pull = ease::in_quad(progress(f, 0.05, 0.2));
                let back = ease::in_out_expo(progress(f, 0.4, 1.0));
                p[self.arm(h.attack_arm)].rotation[0] +=
                    (90.0 * reach - 120.0 * pull + 30.0 * back) * DEGREES;
            }
        }
    }

    /// Swimming (or crawling): the arms stroke over a 26-tick cycle of the walk, unless an
    /// item's in use, and the legs kick.
    fn swim(&self, living: &Living, h: &HumanoidState, p: &mut [PartPose]) {
        let swim = h.swim_amount;
        let walked = living.walk_animation_pos;
        let cycle = walked % 26.0;
        let attacking = |arm: Arm| h.attack_arm == arm && h.attack_time > 0.0;
        let right = if h.right_arm_pose != ArmPose::Spear && !attacking(Arm::Right) {
            swim
        } else {
            0.0
        };
        let left = if h.left_arm_pose != ArmPose::Spear && !attacking(Arm::Left) {
            swim
        } else {
            0.0
        };
        if !h.is_using_item {
            let (l, r) = (self.left_arm, self.right_arm);
            // The left arm turns the short way round; the right lerps straight (as the game does).
            let mut set = |to: [f32; 3], [lx, ly, lz]: [f32; 3]| {
                let [rx, ry, rz] = to;
                let lo = p[l].rotation;
                p[l].rotation = [
                    rot_lerp_rad(left, lo[0], lx),
                    rot_lerp_rad(left, lo[1], ly),
                    rot_lerp_rad(left, lo[2], lz),
                ];
                let ro = p[r].rotation;
                p[r].rotation = [
                    lerp(right, ro[0], rx),
                    lerp(right, ro[1], ry),
                    lerp(right, ro[2], rz),
                ];
            };
            if cycle < 14.0 {
                let stroke = 1.8707964 * quadratic_arm(cycle) / quadratic_arm(14.0);
                set([0.0, PI, PI - stroke], [0.0, PI, PI + stroke]);
            } else if (14.0..22.0).contains(&cycle) {
                let t = (cycle - 14.0) / 8.0;
                set(
                    [QUARTER_TURN * t, PI, 1.2707963 + 1.8707964 * t],
                    [QUARTER_TURN * t, PI, 5.012389 - 1.8707964 * t],
                );
            } else if (22.0..26.0).contains(&cycle) {
                let t = (cycle - 22.0) / 4.0;
                let x = QUARTER_TURN - QUARTER_TURN * t;
                set([x, PI, PI], [x, PI, PI]);
            }
        }
        let ll = p[self.left_leg].rotation[0];
        p[self.left_leg].rotation[0] = lerp(swim, ll, 0.3 * cos(walked * 0.33333334 + PI));
        let rl = p[self.right_leg].rotation[0];
        p[self.right_leg].rotation[0] = lerp(swim, rl, 0.3 * cos(walked * 0.33333334));
    }
}

fn quadratic_arm(f: f32) -> f32 {
    -65.0 * f + f * f
}

/// `AnimationUtils.bobModelPart`: the idle sway of an arm, `side` 1 for the right, -1 the left.
pub(super) fn bob(part: &mut PartPose, age: f32, side: f32) {
    part.rotation[2] += side * (cos(age * 0.09) * 0.05 + 0.05);
    part.rotation[0] += side * (sin(age * 0.067) * 0.05);
}

/// `AnimationUtils.bobArms`.
pub(super) fn bob_arms(right: usize, left: usize, age: f32, p: &mut [PartPose]) {
    bob(&mut p[right], age, 1.0);
    bob(&mut p[left], age, -1.0);
}

/// `AnimationUtils.animateCrossbowHold`: aiming along the look, the other hand on the stock.
pub(super) fn crossbow_hold(parts: &impl Limbs, right: bool, p: &mut [PartPose]) {
    let (holding, other) = if right {
        (parts.right_arm(), parts.left_arm())
    } else {
        (parts.left_arm(), parts.right_arm())
    };
    let [head_x, head_y, _] = p[parts.head()].rotation;
    p[holding].rotation[1] = (if right { -0.3 } else { 0.3 }) + head_y;
    p[other].rotation[1] = (if right { 0.6 } else { -0.6 }) + head_y;
    p[holding].rotation[0] = -QUARTER_TURN + head_x + 0.1;
    p[other].rotation[0] = -1.5 + head_x;
}

/// `AnimationUtils.animateCrossbowCharge`: the other hand drawing the string back over the
/// charge.
pub(super) fn crossbow_charge(
    parts: &impl Limbs,
    duration: f32,
    ticks: f32,
    right: bool,
    p: &mut [PartPose],
) {
    let (holding, drawing) = if right {
        (parts.right_arm(), parts.left_arm())
    } else {
        (parts.left_arm(), parts.right_arm())
    };
    p[holding].rotation[1] = if right { -0.8 } else { 0.8 };
    p[holding].rotation[0] = -0.97079635;
    p[drawing].rotation[0] = p[holding].rotation[0];
    let drawn = clamp(ticks, 0.0, duration) / duration;
    p[drawing].rotation[1] = lerp(drawn, 0.4, 0.85) * if right { 1.0 } else { -1.0 };
    let x = p[drawing].rotation[0];
    p[drawing].rotation[0] = lerp(drawn, x, -QUARTER_TURN);
}

/// `AnimationUtils.swingWeaponDown`: a two-handed overhead chop (piglins, vindicators).
pub(super) fn swing_weapon_down(
    parts: &impl Limbs,
    arm: Arm,
    f: f32,
    age: f32,
    p: &mut [PartPose],
) {
    let (r, l) = (parts.right_arm(), parts.left_arm());
    let down = sin(f * PI);
    let up = sin((1.0 - (1.0 - f) * (1.0 - f)) * PI);
    p[r].rotation[2] = 0.0;
    p[l].rotation[2] = 0.0;
    p[r].rotation[1] = pi_over(20.0);
    p[l].rotation[1] = -pi_over(20.0);
    let (swinging, other) = if arm == Arm::Right { (r, l) } else { (l, r) };
    p[swinging].rotation[0] = -1.8849558 + cos(age * 0.09) * 0.15;
    p[other].rotation[0] = -0.0 + cos(age * 0.19) * 0.5;
    p[swinging].rotation[0] += down * 2.2 - up * 0.4;
    p[other].rotation[0] += down * 1.2 - up * 0.4;
    bob_arms(r, l, age, p);
}

/// `AnimationUtils.animateZombieArms`: both arms out ahead, higher when aggressive, swinging
/// with the attack (unless it's a spear's stab).
pub(super) fn zombie_arms(
    parts: &impl Limbs,
    aggressive: bool,
    h: &HumanoidState,
    age: f32,
    p: &mut [PartPose],
) {
    let (r, l) = (parts.right_arm(), parts.left_arm());
    if h.swing != Swing::Stab {
        let f = h.attack_time;
        let reach = -PI / if aggressive { 1.5 } else { 2.25 };
        let down = sin(f * PI);
        let up = sin((1.0 - (1.0 - f) * (1.0 - f)) * PI);
        p[r].rotation[2] = 0.0;
        p[r].rotation[1] = -(0.1 - down * 0.6);
        p[r].rotation[0] = reach;
        p[r].rotation[0] += down * 1.2 - up * 0.4;
        p[l].rotation[2] = 0.0;
        p[l].rotation[1] = 0.1 - down * 0.6;
        p[l].rotation[0] = reach;
        p[l].rotation[0] += down * 1.2 - up * 0.4;
    }
    bob_arms(r, l, age, p);
}

/// `SpearAnimations.progress`: how far `f` is from `from` to `to`, held to 0–1.
pub(super) fn progress(f: f32, from: f32, to: f32) -> f32 {
    clamp(mth::inverse_lerp(f, from, to), 0.0, 1.0)
}

/// `SpearAnimations.UseParams`: where a spear's charge is, `ticks` into using it. (`raise` and
/// `sway` only move the item itself, drawn in the hand; the arm uses the rest.)
#[allow(dead_code)]
struct SpearUse {
    raise: f32,
    raise_start: f32,
    raise_middle: f32,
    raise_end: f32,
    sway: f32,
    lower: f32,
    raise_back: f32,
    sway_intensity: f32,
    sway_slow: f32,
    sway_fast: f32,
}

impl SpearUse {
    fn new(k: &Kinetic, ticks: f32) -> SpearUse {
        let delay = k.delay_ticks;
        let dismount = k.dismount_ticks.unwrap_or(0) + delay;
        let sway_from = dismount - 20;
        let knockback = k.knockback_ticks.unwrap_or(0) + delay;
        let lower_from = knockback - 40;
        let damage = k.damage_ticks.unwrap_or(0) + delay;
        let raise = progress(ticks, 0.0, delay as f32);
        let sway = progress(ticks, sway_from as f32, lower_from as f32);
        let lower = ease::out_cubic(ease::in_out_elastic(progress(
            ticks - 20.0,
            lower_from as f32,
            knockback as f32,
        )));
        let raise_back = progress(ticks, (damage - 5) as f32, damage as f32);
        let intensity = 2.0 * ease::out_circ(sway) - 2.0 * ease::in_circ(raise_back);
        SpearUse {
            raise,
            raise_start: progress(raise, 0.0, 0.5),
            raise_middle: progress(raise, 0.5, 0.8),
            raise_end: progress(raise, 0.8, 1.0),
            sway,
            lower,
            raise_back,
            sway_intensity: intensity,
            sway_slow: sin(ticks * 19.0 * DEGREES) * intensity,
            sway_fast: sin(ticks * 30.0 * DEGREES) * intensity,
        }
    }
}

/// `SpearAnimations.thirdPersonHandUse`: a spear held out along the look, raised, swayed and
/// lowered as its charge goes on.
fn spear_use(
    arm: usize,
    head: usize,
    right: bool,
    kinetic: Option<Kinetic>,
    h: &HumanoidState,
    p: &mut [PartPose],
) {
    let side = if right { 1.0 } else { -1.0 };
    let [head_x, head_y, _] = p[head].rotation;
    p[arm].rotation[1] = -0.1 * side + head_y;
    p[arm].rotation[0] = -QUARTER_TURN + head_x + 0.8;
    if h.is_fall_flying || h.swim_amount > 0.0 {
        p[arm].rotation[0] -= 0.9599311;
    }
    let to_degrees = 180.0 / PI;
    p[arm].rotation[1] = DEGREES * java_clamp(to_degrees * p[arm].rotation[1], -60.0, 60.0);
    p[arm].rotation[0] = DEGREES * java_clamp(to_degrees * p[arm].rotation[0], -120.0, 30.0);
    let this_hand = if right { Hand::Main } else { Hand::Off };
    // As the game tests it: NaN ticks count as using.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(h.ticks_using_item <= 0.0)
        && (!h.is_using_item || h.use_item_hand == this_hand)
        && let Some(kinetic) = kinetic
    {
        let u = SpearUse::new(&kinetic, h.ticks_using_item);
        let back = -side;
        p[arm].rotation[1] += back * u.sway_fast * DEGREES * u.sway_intensity * 1.0;
        p[arm].rotation[2] += back * u.sway_slow * DEGREES * u.sway_intensity * 0.5;
        p[arm].rotation[0] += DEGREES
            * (-40.0 * u.raise_start
                + 30.0 * u.raise_middle
                + -20.0 * u.raise_end
                + 20.0 * u.lower
                + 10.0 * u.raise_back
                + 0.6 * u.sway_slow * u.sway_intensity);
    }
}
