//! The last, largest families: illagers, ravagers, striders, foxes, the ender dragon.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth::{self, java_min, triangle_wave, wrap_degrees};

use super::humanoid::{
    DEGREES, Limbs, PI, QUARTER_TURN, cos, crossbow_charge, crossbow_hold, sin, swing_weapon_down,
    zombie_arms,
};
use crate::state::{Arm, IllagerArmPose, State};
use crate::{PartPose, child};

fn pi_over(n: f64) -> f32 {
    (std::f64::consts::PI / n) as f32
}

/// `IllagerModel` (vindicators, pillagers, evokers, illusioners): walking or riding, then an arm
/// pose of its own — attacking, casting, a bow, a crossbow, celebrating — and arms folded when
/// it has none.
#[derive(Debug, Clone, PartialEq)]
pub struct Illager {
    head: usize,
    hat: usize,
    /// The model hides its hat when it's built; only the illusioner's renderer shows it again.
    hat_shown: bool,
    arms: usize,
    left_leg: usize,
    right_leg: usize,
    left_arm: usize,
    right_arm: usize,
}

impl Limbs for Illager {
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

impl Illager {
    pub(super) fn find(layer: &Layer, hat_shown: bool) -> Option<Illager> {
        let at = |name| child(layer, 0, name);
        let head = at("head")?;
        Some(Illager {
            hat: child(layer, head, "hat")?,
            hat_shown,
            arms: at("arms")?,
            left_leg: at("left_leg")?,
            right_leg: at("right_leg")?,
            left_arm: at("left_arm")?,
            right_arm: at("right_arm")?,
            head,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let h = &s.humanoid;
        let k = s.kind.illager();
        let (r, l, rl, ll) = (self.right_arm, self.left_arm, self.right_leg, self.left_leg);
        p[self.hat].visible = self.hat_shown;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        if k.is_riding {
            let fifth = -pi_over(5.0);
            p[r].rotation = [fifth, 0.0, 0.0];
            p[l].rotation = [fifth, 0.0, 0.0];
            p[rl].rotation = [-1.4137167, pi_over(10.0), 0.07853982];
            p[ll].rotation = [-1.4137167, -pi_over(10.0), -0.07853982];
        } else {
            let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
            p[r].rotation = [cos(walked * 0.6662 + PI) * 2.0 * speed * 0.5, 0.0, 0.0];
            p[l].rotation = [cos(walked * 0.6662) * 2.0 * speed * 0.5, 0.0, 0.0];
            p[rl].rotation = [cos(walked * 0.6662) * 1.4 * speed * 0.5, 0.0, 0.0];
            p[ll].rotation = [cos(walked * 0.6662 + PI) * 1.4 * speed * 0.5, 0.0, 0.0];
        }

        let age = living.age_in_ticks;
        let [head_x, head_y, _] = p[self.head].rotation;
        match k.arm_pose {
            IllagerArmPose::Attacking => {
                // `getMainHandItemState()` goes by the base state's main arm, not the illager's own.
                let empty = if h.main_arm == Arm::Right {
                    !h.right_hand_held
                } else {
                    !h.left_hand_held
                };
                if empty {
                    zombie_arms(self, true, h, age, p);
                } else {
                    swing_weapon_down(self, k.main_arm, k.attack_anim, age, p);
                }
            }
            IllagerArmPose::Spellcasting => {
                p[r].position[2] = 0.0;
                p[r].position[0] = -5.0;
                p[l].position[2] = 0.0;
                p[l].position[0] = 5.0;
                p[r].rotation[0] = cos(age * 0.6662) * 0.25;
                p[l].rotation[0] = cos(age * 0.6662) * 0.25;
                let three_quarters = (std::f64::consts::PI * 3.0 / 4.0) as f32;
                p[r].rotation[2] = three_quarters;
                p[l].rotation[2] = -three_quarters;
                p[r].rotation[1] = 0.0;
                p[l].rotation[1] = 0.0;
            }
            IllagerArmPose::BowAndArrow => {
                p[r].rotation[1] = -0.1 + head_y;
                p[r].rotation[0] = -QUARTER_TURN + head_x;
                p[l].rotation[0] = -0.9424779 + head_x;
                p[l].rotation[1] = head_y - 0.4;
                p[l].rotation[2] = QUARTER_TURN;
            }
            IllagerArmPose::CrossbowHold => crossbow_hold(self, true, p),
            IllagerArmPose::CrossbowCharge => crossbow_charge(
                self,
                k.max_crossbow_charge_duration as f32,
                k.ticks_using_item,
                true,
                p,
            ),
            IllagerArmPose::Celebrating => {
                p[r].position[2] = 0.0;
                p[r].position[0] = -5.0;
                p[r].rotation[0] = cos(age * 0.6662) * 0.05;
                p[r].rotation[2] = 2.670354;
                p[r].rotation[1] = 0.0;
                p[l].position[2] = 0.0;
                p[l].position[0] = 5.0;
                p[l].rotation[0] = cos(age * 0.6662) * 0.05;
                p[l].rotation[2] = -((std::f64::consts::PI * 3.0 / 4.0) as f32);
                p[l].rotation[1] = 0.0;
            }
            IllagerArmPose::Crossed | IllagerArmPose::Neutral => {}
        }

        let crossed = k.arm_pose == IllagerArmPose::Crossed;
        p[self.arms].visible = crossed;
        p[l].visible = !crossed;
        p[r].visible = !crossed;
    }
}

/// `RavagerModel`: the neck lunging as it bites, rearing back stunned, the mouth gaping to roar.
#[derive(Debug, Clone, PartialEq)]
pub struct Ravager {
    neck: usize,
    head: usize,
    mouth: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
}

impl Ravager {
    pub(super) fn find(layer: &Layer) -> Option<Ravager> {
        let at = |name| child(layer, 0, name);
        let neck = at("neck")?;
        let head = child(layer, neck, "head")?;
        Some(Ravager {
            mouth: child(layer, head, "mouth")?,
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
            neck,
            head,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let r = s.kind.ravager();
        let (stunned, attack) = (r.stunned_ticks_remaining, r.attack_ticks_remaining);
        let (neck, mouth) = (self.neck, self.mouth);
        if attack > 0.0 {
            let wave = triangle_wave(attack, 10.0);
            let lunge = (1.0 + wave) * 0.5;
            let reach = lunge * lunge * lunge * 12.0;
            let lift = reach * sin(p[neck].rotation[0]);
            p[neck].position[2] = -6.5 + reach;
            p[neck].position[1] = -7.0 - lift;
            p[mouth].rotation[0] = if attack > 5.0 {
                sin((-4.0 + attack) / 4.0) * PI * 0.4
            } else {
                pi_over(20.0) * sin(PI * attack / 10.0)
            };
        } else {
            // Multiplied, as the game does, not negated.
            #[allow(clippy::neg_multiply)]
            let lift = -1.0 * sin(p[neck].rotation[0]);
            p[neck].position[0] = 0.0;
            p[neck].position[1] = -7.0 - lift;
            p[neck].position[2] = 5.5;
            let is_stunned = stunned > 0.0;
            p[neck].rotation[0] = if is_stunned { 0.21991149 } else { 0.0 };
            p[mouth].rotation[0] = PI * if is_stunned { 0.05 } else { 0.01 };
            if is_stunned {
                let d = stunned as f64 / 40.0;
                p[neck].position[0] = mth::real_sin(d * 10.0) as f32 * 3.0;
            } else if r.roar_animation > 0.0 {
                let open = sin(r.roar_animation * PI * 0.25);
                p[mouth].rotation[0] = QUARTER_TURN * open;
            }
        }
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        let walked = living.walk_animation_pos;
        let stride = 0.4 * living.walk_animation_speed;
        p[self.right_hind_leg].rotation[0] = cos(walked * 0.6662) * stride;
        p[self.left_hind_leg].rotation[0] = cos(walked * 0.6662 + PI) * stride;
        p[self.right_front_leg].rotation[0] = cos(walked * 0.6662 + PI) * stride;
        p[self.left_front_leg].rotation[0] = cos(walked * 0.6662) * stride;
    }
}

/// `StriderModel`: bobbing along on its legs, its bristles streaming and fluttering.
#[derive(Debug, Clone, PartialEq)]
pub struct Strider {
    right_leg: usize,
    left_leg: usize,
    body: usize,
    /// right bottom, middle, top; left top, middle, bottom.
    bristles: [usize; 6],
}

impl Strider {
    pub(super) fn find(layer: &Layer) -> Option<Strider> {
        let body = child(layer, 0, "body")?;
        let b = |name| child(layer, body, name);
        Some(Strider {
            right_leg: child(layer, 0, "right_leg")?,
            left_leg: child(layer, 0, "left_leg")?,
            bristles: [
                b("right_bottom_bristle")?,
                b("right_middle_bristle")?,
                b("right_top_bristle")?,
                b("left_top_bristle")?,
                b("left_middle_bristle")?,
                b("left_bottom_bristle")?,
            ],
            body,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let walked = living.walk_animation_pos;
        let speed = java_min(living.walk_animation_speed, 0.25);
        let body = self.body;
        if !s.kind.strider().is_ridden {
            p[body].rotation[0] = living.x_rot * DEGREES;
            p[body].rotation[1] = living.y_rot * DEGREES;
        } else {
            p[body].rotation[0] = 0.0;
            p[body].rotation[1] = 0.0;
        }
        p[body].rotation[2] = 0.1 * sin(walked * 1.5) * 4.0 * speed;
        p[body].position[1] = 2.0;
        p[body].position[1] -= 2.0 * cos(walked * 1.5) * 2.0 * speed;
        let (left, right) = (self.left_leg, self.right_leg);
        p[left].rotation[0] = sin(walked * 1.5 * 0.5) * 2.0 * speed;
        p[right].rotation[0] = sin(walked * 1.5 * 0.5 + PI) * 2.0 * speed;
        p[left].rotation[2] = pi_over(18.0) * cos(walked * 1.5 * 0.5) * speed;
        p[right].rotation[2] = pi_over(18.0) * cos(walked * 1.5 * 0.5 + PI) * speed;
        p[left].position[1] = 8.0 + 2.0 * sin(walked * 1.5 * 0.5 + PI) * 2.0 * speed;
        p[right].position[1] = 8.0 + 2.0 * sin(walked * 1.5 * 0.5) * 2.0 * speed;
        let [rb, rm, rt, lt, lm, lb] = self.bristles;
        p[rb].rotation[2] = -1.2217305;
        p[rm].rotation[2] = -1.134464;
        p[rt].rotation[2] = -0.87266463;
        p[lt].rotation[2] = 0.87266463;
        p[lm].rotation[2] = 1.134464;
        p[lb].rotation[2] = 1.2217305;
        let stream = cos(walked * 1.5 + PI) * speed;
        p[rb].rotation[2] += stream * 1.3;
        p[rm].rotation[2] += stream * 1.2;
        p[rt].rotation[2] += stream * 0.6;
        p[lt].rotation[2] += stream * 0.6;
        p[lm].rotation[2] += stream * 1.2;
        p[lb].rotation[2] += stream * 1.3;
        let age = living.age_in_ticks;
        p[rb].rotation[2] += 0.05 * sin(age * 1.0 * -0.4);
        p[rm].rotation[2] += 0.1 * sin(age * 1.0 * 0.2);
        p[rt].rotation[2] += 0.1 * sin(age * 1.0 * 0.4);
        p[lt].rotation[2] += 0.1 * sin(age * 1.0 * 0.4);
        p[lm].rotation[2] += 0.1 * sin(age * 1.0 * 0.2);
        p[lb].rotation[2] += 0.05 * sin(age * 1.0 * -0.4);
    }
}

/// `FoxModel`: legs and look, then crouching, sleeping curled, sitting, faceplanted after a
/// pounce. The faceplant counts a stride of its own that the model keeps between frames
/// (`legMotionPos`): the state carries its value from before this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Fox {
    head: usize,
    body: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
    tail: usize,
}

impl Fox {
    pub(super) fn find(layer: &Layer) -> Option<Fox> {
        let at = |name| child(layer, 0, name);
        let body = at("body")?;
        Some(Fox {
            head: at("head")?,
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
            tail: child(layer, body, "tail")?,
            body,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let f = s.kind.fox();
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        let (rh, lh, rf, lf) = (
            self.right_hind_leg,
            self.left_hind_leg,
            self.right_front_leg,
            self.left_front_leg,
        );
        let (head, body, tail) = (self.head, self.body, self.tail);
        p[rh].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        p[lh].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[rf].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[lf].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        p[head].rotation[2] = f.head_roll_angle;
        for leg in [rh, lh, rf, lf] {
            p[leg].visible = true;
        }
        let scale = living.age_scale;
        if f.is_crouching {
            p[body].rotation[0] += 0.10471976;
            let crouch = f.crouch_amount;
            p[body].position[1] += crouch * scale;
            p[head].position[1] += crouch * scale;
        } else if f.is_sleeping {
            p[body].rotation[2] = -QUARTER_TURN;
            p[body].position[1] += 5.0 * scale;
            p[tail].rotation[0] = (-std::f64::consts::PI * 5.0 / 6.0) as f32;
            if living.is_baby {
                p[tail].rotation[0] = -2.1816616;
                p[body].position[2] += 2.0;
            }
            p[head].position[0] += 2.0 * scale;
            p[head].position[1] += 2.99 * scale;
            p[head].rotation[1] = (-std::f64::consts::PI * 2.0 / 3.0) as f32;
            p[head].rotation[2] = 0.0;
            for leg in [rh, lh, rf, lf] {
                p[leg].visible = false;
            }
        } else if f.is_sitting {
            p[body].rotation[0] = pi_over(6.0);
            p[body].position[1] -= 7.0 * scale;
            p[body].position[2] += 3.0 * scale;
            p[tail].rotation[0] = pi_over(4.0);
            p[tail].position[2] -= 1.0 * scale;
            p[head].rotation[0] = 0.0;
            p[head].rotation[1] = 0.0;
            if living.is_baby {
                p[head].position[1] -= 1.75;
                p[head].position[2] -= 0.375;
            } else {
                p[head].position[1] -= 6.5;
                p[head].position[2] += 2.75;
            }
            let hind = (-std::f64::consts::PI * 5.0 / 12.0) as f32;
            p[rh].rotation[0] = hind;
            p[rh].position[1] += 4.0 * scale;
            p[rh].position[2] -= 0.25 * scale;
            p[lh].rotation[0] = hind;
            p[lh].position[1] += 4.0 * scale;
            p[lh].position[2] -= 0.25 * scale;
            p[rf].rotation[0] = -pi_over(12.0);
            p[lf].rotation[0] = -pi_over(12.0);
        }
        if !f.is_sleeping && !f.is_faceplanted && !f.is_crouching {
            p[head].rotation[0] = living.x_rot * DEGREES;
            p[head].rotation[1] = living.y_rot * DEGREES;
        }
        if f.is_sleeping {
            p[head].rotation[0] = 0.0;
            p[head].rotation[1] = (-std::f64::consts::PI * 2.0 / 3.0) as f32;
            p[head].rotation[2] = cos(living.age_in_ticks * 0.027) / 22.0;
        }
        if f.is_crouching {
            let shiver = cos(living.age_in_ticks) * 0.01;
            p[body].rotation[1] = shiver;
            p[rh].rotation[2] = shiver;
            p[lh].rotation[2] = shiver;
            p[rf].rotation[2] = shiver / 2.0;
            p[lf].rotation[2] = shiver / 2.0;
        }
        if f.is_faceplanted {
            let motion = f.leg_motion_pos + 0.67;
            p[rh].rotation[0] = cos(motion * 0.4662) * 0.1;
            p[lh].rotation[0] = cos(motion * 0.4662 + PI) * 0.1;
            p[rf].rotation[0] = cos(motion * 0.4662 + PI) * 0.1;
            p[lf].rotation[0] = cos(motion * 0.4662) * 0.1;
        }
    }
}

/// `EnderDragonModel`: jaw and wings beating, the neck and tail following the flight's recent
/// turns and heights, the legs set by the body's pitch.
#[derive(Debug, Clone, PartialEq)]
pub struct EnderDragon {
    head: usize,
    neck: [usize; 5],
    tail: [usize; 12],
    jaw: usize,
    body: usize,
    left_wing: usize,
    left_wing_tip: usize,
    right_wing: usize,
    right_wing_tip: usize,
    /// Each side: front leg, tip, foot, hind leg, tip, foot.
    left_legs: [usize; 6],
    right_legs: [usize; 6],
}

impl EnderDragon {
    pub(super) fn find(layer: &Layer) -> Option<EnderDragon> {
        let at = |name: &str| child(layer, 0, name);
        let head = at("head")?;
        let body = at("body")?;
        let side = |wing: &str, front: &str, hind: &str| -> Option<(usize, usize, [usize; 6])> {
            let wing_part = child(layer, body, wing)?;
            let wing_tip = child(layer, wing_part, &format!("{wing}_tip"))?;
            let front_leg = child(layer, body, front)?;
            let front_tip = child(layer, front_leg, &format!("{front}_tip"))?;
            let front_foot = child(layer, front_tip, &front.replace("leg", "foot"))?;
            let hind_leg = child(layer, body, hind)?;
            let hind_tip = child(layer, hind_leg, &format!("{hind}_tip"))?;
            let hind_foot = child(layer, hind_tip, &hind.replace("leg", "foot"))?;
            Some((
                wing_part,
                wing_tip,
                [
                    front_leg, front_tip, front_foot, hind_leg, hind_tip, hind_foot,
                ],
            ))
        };
        let (left_wing, left_wing_tip, left_legs) =
            side("left_wing", "left_front_leg", "left_hind_leg")?;
        let (right_wing, right_wing_tip, right_legs) =
            side("right_wing", "right_front_leg", "right_hind_leg")?;
        Some(EnderDragon {
            jaw: child(layer, head, "jaw")?,
            neck: std::array::from_fn(|i| at(&format!("neck{i}")).unwrap_or(0)),
            tail: std::array::from_fn(|i| at(&format!("tail{i}")).unwrap_or(0)),
            head,
            body,
            left_wing,
            left_wing_tip,
            right_wing,
            right_wing_tip,
            left_legs,
            right_legs,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let d = s.kind.ender_dragon();
        let flap = d.flap_time * (std::f64::consts::PI * 2.0) as f32;
        p[self.jaw].rotation[0] = (sin(flap) + 1.0) * 0.2;
        let mut lift = sin(flap - 1.0) + 1.0;
        lift = (lift * lift + lift * 2.0) * 0.05;
        p[0].position[1] = (lift - 2.0) * 16.0;
        p[0].position[2] = -48.0;
        p[0].rotation[0] = lift * 2.0 * DEGREES;

        // The part of the flight a head part follows: how far it is above the one before.
        let offset = |i: i32, from: (f64, f32), to: (f64, f32)| -> f32 {
            let value = if d.is_landing_or_taking_off {
                i as f64 / (d.distance_to_egg / 4.0).max(1.0)
            } else if d.is_sitting {
                i as f64
            } else if i == 6 {
                0.0
            } else {
                to.0 - from.0
            };
            value as f32
        };
        let at = |i: i32| d.flight_history.between(i, d.partial_ticks);

        let [mut x, mut y, mut z] = p[self.neck[0]].position;
        let reference = at(6);
        let turn = wrap_degrees(at(5).1 - at(10).1);
        let mid = wrap_degrees(at(5).1 + turn / 2.0);
        for (n, &part) in self.neck.iter().enumerate() {
            let sample = at(5 - n as i32);
            let wave = cos(n as f32 * 0.45 + flap) * 0.15;
            p[part].rotation[1] = wrap_degrees(sample.1 - reference.1) * DEGREES * 1.5;
            p[part].rotation[0] = wave + offset(n as i32, reference, sample) * DEGREES * 1.5 * 5.0;
            p[part].rotation[2] = -wrap_degrees(sample.1 - mid) * DEGREES * 1.5;
            p[part].position = [x, y, z];
            let [rx, ry, _] = p[part].rotation;
            x -= sin(ry) * cos(rx) * 10.0;
            y += sin(rx) * 10.0;
            z -= cos(ry) * cos(rx) * 10.0;
        }
        p[self.head].position = [x, y, z];
        let front = at(0);
        p[self.head].rotation[1] = wrap_degrees(front.1 - reference.1) * DEGREES;
        p[self.head].rotation[0] = wrap_degrees(offset(6, reference, front)) * DEGREES * 1.5 * 5.0;
        p[self.head].rotation[2] = -wrap_degrees(front.1 - mid) * DEGREES;
        p[self.body].rotation[2] = -turn * 1.5 * DEGREES;

        p[self.left_wing].rotation[0] = 0.125 - cos(flap) * 0.2;
        p[self.left_wing].rotation[1] = -0.25;
        p[self.left_wing].rotation[2] = -(sin(flap) + 0.125) * 0.8;
        p[self.left_wing_tip].rotation[2] = (sin(flap + 2.0) + 0.5) * 0.75;
        p[self.right_wing].rotation[0] = p[self.left_wing].rotation[0];
        p[self.right_wing].rotation[1] = -p[self.left_wing].rotation[1];
        p[self.right_wing].rotation[2] = -p[self.left_wing].rotation[2];
        p[self.right_wing_tip].rotation[2] = -p[self.left_wing_tip].rotation[2];
        for legs in [self.left_legs, self.right_legs] {
            let [
                front_leg,
                front_tip,
                front_foot,
                hind_leg,
                hind_tip,
                hind_foot,
            ] = legs;
            p[hind_leg].rotation[0] = 1.0 + lift * 0.1;
            p[hind_tip].rotation[0] = 0.5 + lift * 0.1;
            p[hind_foot].rotation[0] = 0.75 + lift * 0.1;
            p[front_leg].rotation[0] = 1.3 + lift * 0.1;
            p[front_tip].rotation[0] = -0.5 - lift * 0.1;
            p[front_foot].rotation[0] = 0.75 + lift * 0.1;
        }

        let mut sway = 0.0;
        let [mut x, mut y, mut z] = p[self.tail[0]].position;
        let reference = at(11);
        for (q, &part) in self.tail.iter().enumerate() {
            let sample = at(12 + q as i32);
            sway += sin(q as f32 * 0.45 + flap) * 0.05;
            p[part].rotation[1] = (wrap_degrees(sample.1 - reference.1) * 1.5 + 180.0) * DEGREES;
            p[part].rotation[0] = sway + (sample.0 - reference.0) as f32 * DEGREES * 1.5 * 5.0;
            p[part].rotation[2] = wrap_degrees(sample.1 - mid) * DEGREES * 1.5;
            p[part].position = [x, y, z];
            let [rx, ry, _] = p[part].rotation;
            y += sin(rx) * 10.0;
            z -= cos(ry) * cos(rx) * 10.0;
            x -= sin(ry) * cos(rx) * 10.0;
        }
    }
}

/// The parts these families move.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Big {
    Illager(Illager),
    Ravager(Ravager),
    Strider(Strider),
    Fox(Fox),
    EnderDragon(Box<EnderDragon>),
}

impl Big {
    pub(super) fn find(layer: &Layer, entity: &str, part: &str) -> Option<Option<Big>> {
        Some(match (entity, part) {
            ("illusioner", "main") => Illager::find(layer, true).map(Big::Illager),
            ("evoker" | "pillager" | "vindicator", "main") => {
                Illager::find(layer, false).map(Big::Illager)
            }
            ("ravager", "main") => Ravager::find(layer).map(Big::Ravager),
            ("strider" | "strider_cold", "main" | "saddle") => {
                Strider::find(layer).map(Big::Strider)
            }
            ("fox", "main") => Fox::find(layer).map(Big::Fox),
            ("ender_dragon", "main") => {
                EnderDragon::find(layer).map(|dragon| Big::EnderDragon(Box::new(dragon)))
            }
            _ => return None,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        match self {
            Big::Illager(f) => f.setup(s, p),
            Big::Ravager(f) => f.setup(s, p),
            Big::Strider(f) => f.setup(s, p),
            Big::Fox(f) => f.setup(s, p),
            Big::EnderDragon(f) => f.setup(s, p),
        }
    }
}
