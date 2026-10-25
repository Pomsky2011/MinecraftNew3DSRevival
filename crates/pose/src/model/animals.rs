//! Animals with code of their own: horses, donkeys and mules; cats and ocelots; chickens,
//! rabbits, llamas, wolves, hoglins, dolphins.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth::{clamp, java_max, lerp, rot_lerp};

use super::humanoid::{DEGREES, PI, QUARTER_TURN, cos, sin};
use crate::state::State;
use crate::{PartPose, child};

const SIXTH_TURN: f32 = (std::f64::consts::PI / 6.0) as f32;
const TWELFTH_TURN: f32 = (std::f64::consts::PI / 12.0) as f32;
const EIGHTH_TURN: f32 = std::f64::consts::FRAC_PI_4 as f32;

/// `AbstractEquineModel` (and the donkey's chests, the saddle's reins): the head bobbing as it
/// trots, grazing, rearing, being fed; the tail swishing.
#[derive(Debug, Clone, PartialEq)]
pub struct Equine {
    body: usize,
    head_parts: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
    tail: usize,
    /// `DonkeyModel`'s chests, shown when it carries one.
    chests: Option<[usize; 2]>,
    /// `EquineSaddleModel`'s reins, shown while ridden.
    reins: Option<[usize; 2]>,
}

impl Equine {
    pub(super) fn find(layer: &Layer, chests: bool, reins: bool) -> Option<Equine> {
        let body = child(layer, 0, "body")?;
        let head_parts = child(layer, 0, "head_parts")?;
        Some(Equine {
            right_hind_leg: child(layer, 0, "right_hind_leg")?,
            left_hind_leg: child(layer, 0, "left_hind_leg")?,
            right_front_leg: child(layer, 0, "right_front_leg")?,
            left_front_leg: child(layer, 0, "left_front_leg")?,
            tail: child(layer, body, "tail")?,
            chests: if chests {
                Some([
                    child(layer, body, "left_chest")?,
                    child(layer, body, "right_chest")?,
                ])
            } else {
                None
            },
            reins: if reins {
                Some([
                    child(layer, head_parts, "left_saddle_line")?,
                    child(layer, head_parts, "right_saddle_line")?,
                ])
            } else {
                None
            },
            body,
            head_parts,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let e = s.kind.equine();
        let yaw = clamp(living.y_rot, -20.0, 20.0);
        let mut pitch = living.x_rot * DEGREES;
        let speed = living.walk_animation_speed;
        let walked = living.walk_animation_pos;
        if speed > 0.2 {
            pitch += cos(walked * 0.8) * 0.15 * speed;
        }
        let (eat, stand, feed) = (e.eat_animation, e.stand_animation, e.feeding_animation);
        let unstand = 1.0 - stand;
        let head = self.head_parts;
        p[head].rotation[0] = SIXTH_TURN + pitch;
        p[head].rotation[1] = yaw * DEGREES;
        let swim = if living.is_in_water { 0.2 } else { 1.0 };
        let stride = cos(swim * walked * 0.6662 + PI);
        let front = stride * 0.8 * speed;
        let free = 1.0 - java_max(stand, eat);
        let age = living.age_in_ticks;
        let looking = free * (SIXTH_TURN + pitch + feed * sin(age) * 0.05);
        p[head].rotation[0] =
            stand * (TWELFTH_TURN + pitch) + eat * (2.1816616 + sin(age) * 0.05) + looking;
        p[head].rotation[1] = stand * yaw * DEGREES + free * p[head].rotation[1];
        let scale = living.age_scale;
        p[head].position[1] += lerp(eat, lerp(stand, 0.0, -8.0 * scale), 7.0 * scale);
        p[head].position[2] = lerp(stand, p[head].position[2], -4.0 * scale);
        p[self.body].rotation[0] = stand * -EIGHTH_TURN + unstand * p[self.body].rotation[0];
        let reared = TWELFTH_TURN * stand;
        let kick = cos(age * 0.6 + PI);
        p[self.left_front_leg].position[1] -= 12.0 * scale * stand;
        p[self.left_front_leg].position[2] += 4.0 * scale * stand;
        p[self.right_front_leg].position[1] = p[self.left_front_leg].position[1];
        p[self.right_front_leg].position[2] = p[self.left_front_leg].position[2];
        let third = (std::f64::consts::PI / 3.0) as f32;
        let left_front = (-third + kick) * stand + front * unstand;
        let right_front = (-third - kick) * stand - front * unstand;
        p[self.left_hind_leg].rotation[0] = reared - stride * 0.5 * speed * unstand;
        p[self.right_hind_leg].rotation[0] = reared + stride * 0.5 * speed * unstand;
        p[self.left_front_leg].rotation[0] = left_front;
        p[self.right_front_leg].rotation[0] = right_front;
        p[self.tail].rotation[0] = SIXTH_TURN + speed * 0.75;
        p[self.tail].position[1] += speed * scale;
        p[self.tail].position[2] += speed * 2.0 * scale;
        p[self.tail].rotation[1] = if e.animate_tail { cos(age * 0.7) } else { 0.0 };

        if let Some(chests) = self.chests {
            for chest in chests {
                p[chest].visible = e.has_chest;
            }
        }
        if let Some(reins) = self.reins {
            for line in reins {
                p[line].visible = e.is_ridden;
            }
        }
    }
}

/// `FelineModel` (cats, ocelots): crouching and sprinting tails, sitting, lying down beside a
/// sleeping player, the relaxed head.
#[derive(Debug, Clone, PartialEq)]
pub struct Feline {
    head: usize,
    body: usize,
    tail1: usize,
    tail2: usize,
    left_hind_leg: usize,
    right_hind_leg: usize,
    left_front_leg: usize,
    right_front_leg: usize,
}

impl Feline {
    pub(super) fn find(layer: &Layer) -> Option<Feline> {
        let at = |name| child(layer, 0, name);
        Some(Feline {
            head: at("head")?,
            body: at("body")?,
            tail1: at("tail1")?,
            tail2: at("tail2")?,
            left_hind_leg: at("left_hind_leg")?,
            right_hind_leg: at("right_hind_leg")?,
            left_front_leg: at("left_front_leg")?,
            right_front_leg: at("right_front_leg")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let f = s.kind.feline();
        let scale = living.age_scale;
        let (head, body, tail1, tail2) = (self.head, self.body, self.tail1, self.tail2);
        let (lh, rh, lf, rf) = (
            self.left_hind_leg,
            self.right_hind_leg,
            self.left_front_leg,
            self.right_front_leg,
        );
        if f.is_crouching {
            p[body].position[1] += 1.0 * scale;
            p[head].position[1] += 2.0 * scale;
            p[tail1].position[1] += 1.0 * scale;
            p[tail2].position[1] += -4.0 * scale;
            p[tail2].position[2] += 2.0 * scale;
            p[tail1].rotation[0] = QUARTER_TURN;
            p[tail2].rotation[0] = QUARTER_TURN;
        } else if f.is_sprinting {
            p[tail2].position[1] = p[tail1].position[1];
            p[tail2].position[2] += 2.0 * scale;
            p[tail1].rotation[0] = QUARTER_TURN;
            p[tail2].rotation[0] = QUARTER_TURN;
        }
        p[head].rotation[0] = living.x_rot * DEGREES;
        p[head].rotation[1] = living.y_rot * DEGREES;
        if !f.is_sitting {
            p[body].rotation[0] = QUARTER_TURN;
            let speed = living.walk_animation_speed;
            let walked = living.walk_animation_pos;
            if f.is_sprinting {
                // A gallop: the legs of each pair a little apart.
                p[lh].rotation[0] = cos(walked * 0.6662) * speed;
                p[rh].rotation[0] = cos(walked * 0.6662 + 0.3) * speed;
                p[lf].rotation[0] = cos(walked * 0.6662 + PI + 0.3) * speed;
                p[rf].rotation[0] = cos(walked * 0.6662 + PI) * speed;
                p[tail2].rotation[0] =
                    1.7278761 + (std::f64::consts::PI / 10.0) as f32 * cos(walked) * speed;
            } else {
                p[lh].rotation[0] = cos(walked * 0.6662) * speed;
                p[rh].rotation[0] = cos(walked * 0.6662 + PI) * speed;
                p[lf].rotation[0] = cos(walked * 0.6662 + PI) * speed;
                p[rf].rotation[0] = cos(walked * 0.6662) * speed;
                p[tail2].rotation[0] = if !f.is_crouching {
                    1.7278761 + EIGHTH_TURN * cos(walked) * speed
                } else {
                    1.7278761 + 0.47123894 * cos(walked) * speed
                };
            }
        }
        if f.is_sitting {
            p[body].rotation[0] = EIGHTH_TURN;
            p[body].position[1] += -4.0 * scale;
            p[body].position[2] += 5.0 * scale;
            p[head].position[1] += -3.3 * scale;
            p[head].position[2] += 1.0 * scale;
            p[tail1].position[1] += 8.0 * scale;
            p[tail1].position[2] += -2.0 * scale;
            p[tail2].position[1] += 2.0 * scale;
            p[tail2].position[2] += -0.8 * scale;
            p[tail1].rotation[0] = 1.7278761;
            p[tail2].rotation[0] = 2.670354;
            let front = (-std::f64::consts::PI / 20.0) as f32;
            for leg in [lf, rf] {
                p[leg].rotation[0] = front;
                p[leg].position[1] += 2.0 * scale;
                p[leg].position[2] -= 2.0 * scale;
            }
            for leg in [lh, rh] {
                p[leg].rotation[0] = -QUARTER_TURN;
                p[leg].position[1] += 3.0 * scale;
                p[leg].position[2] -= 4.0 * scale;
            }
        }
        if f.lie_down_amount > 0.0 {
            let lie = f.lie_down_amount;
            p[head].rotation[2] = rot_lerp(lie, p[head].rotation[2], -1.2707963);
            p[head].rotation[1] = rot_lerp(lie, p[head].rotation[1], 1.2707963);
            p[lf].rotation[0] = -1.2707963;
            p[rf].rotation[0] = -0.47079635;
            p[rf].rotation[2] = -0.2;
            p[rf].position[0] += scale;
            p[lh].rotation[0] = -0.4;
            p[rh].rotation[0] = 0.5;
            p[rh].rotation[2] = -0.5;
            p[rh].position[0] += 0.8 * scale;
            p[rh].position[1] += 2.0 * scale;
            p[tail1].rotation[0] = rot_lerp(f.lie_down_amount_tail, p[tail1].rotation[0], 0.8);
            p[tail2].rotation[0] = rot_lerp(f.lie_down_amount_tail, p[tail2].rotation[0], -0.4);
        }
        if f.relax_state_one_amount > 0.0 {
            p[head].rotation[0] =
                rot_lerp(f.relax_state_one_amount, p[head].rotation[0], -0.58177644);
        }
    }
}

/// `ChickenModel`: the look, walking, flapping.
#[derive(Debug, Clone, PartialEq)]
pub struct Chicken {
    head: usize,
    right_leg: usize,
    left_leg: usize,
    right_wing: usize,
    left_wing: usize,
}

impl Chicken {
    pub(super) fn find(layer: &Layer) -> Option<Chicken> {
        let at = |name| child(layer, 0, name);
        Some(Chicken {
            head: at("head")?,
            right_leg: at("right_leg")?,
            left_leg: at("left_leg")?,
            right_wing: at("right_wing")?,
            left_wing: at("left_wing")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let c = s.kind.chicken();
        let flap = (sin(c.flap) + 1.0) * c.flap_speed;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        p[self.right_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        p[self.left_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[self.right_wing].rotation[2] = flap;
        p[self.left_wing].rotation[2] = -flap;
    }
}

/// `RabbitModel`: the look, and the legs kicking through a hop.
#[derive(Debug, Clone, PartialEq)]
pub struct Rabbit {
    head: usize,
    haunches: [usize; 2],
    front_legs: [usize; 2],
}

impl Rabbit {
    pub(super) fn find(layer: &Layer) -> Option<Rabbit> {
        let at = |name| child(layer, 0, name);
        Some(Rabbit {
            head: at("head")?,
            haunches: [at("left_haunch")?, at("right_haunch")?],
            front_legs: [at("left_front_leg")?, at("right_front_leg")?],
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        let hop = sin(s.kind.rabbit().jump_completion * PI);
        for haunch in self.haunches {
            p[haunch].rotation[0] += hop * 50.0 * DEGREES;
        }
        for leg in self.front_legs {
            p[leg].rotation[0] += hop * -40.0 * DEGREES;
        }
    }
}

/// `LlamaModel`: a quadruped's walk, and chests when it carries them.
#[derive(Debug, Clone, PartialEq)]
pub struct Llama {
    head: usize,
    chests: [usize; 2],
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
}

impl Llama {
    pub(super) fn find(layer: &Layer) -> Option<Llama> {
        let at = |name| child(layer, 0, name);
        Some(Llama {
            head: at("head")?,
            chests: [at("right_chest")?, at("left_chest")?],
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        p[self.right_hind_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        p[self.left_hind_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[self.right_front_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
        p[self.left_front_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        for chest in self.chests {
            p[chest].visible = s.kind.llama().has_chest;
        }
    }
}

/// `WolfModel`: wagging (unless angry), sitting, shaking itself dry, tilting its head to beg.
#[derive(Debug, Clone, PartialEq)]
pub struct Wolf {
    head: usize,
    real_head: usize,
    body: usize,
    upper_body: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
    tail: usize,
    real_tail: usize,
}

impl Wolf {
    pub(super) fn find(layer: &Layer) -> Option<Wolf> {
        let at = |name| child(layer, 0, name);
        let head = at("head")?;
        let tail = at("tail")?;
        Some(Wolf {
            real_head: child(layer, head, "real_head")?,
            body: at("body")?,
            upper_body: at("upper_body")?,
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
            real_tail: child(layer, tail, "real_tail")?,
            head,
            tail,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let w = s.kind.wolf();
        let (walked, speed) = (living.walk_animation_pos, living.walk_animation_speed);
        p[self.tail].rotation[1] = if w.is_angry {
            0.0
        } else {
            cos(walked * 0.6662) * 1.4 * speed
        };
        let (rh, lh, rf, lf) = (
            self.right_hind_leg,
            self.left_hind_leg,
            self.right_front_leg,
            self.left_front_leg,
        );
        if w.is_sitting {
            let scale = living.age_scale;
            p[self.upper_body].position[1] += 2.0 * scale;
            p[self.upper_body].rotation[0] = (std::f64::consts::PI * 2.0 / 5.0) as f32;
            p[self.upper_body].rotation[1] = 0.0;
            p[self.body].position[1] += 4.0 * scale;
            p[self.body].position[2] -= 2.0 * scale;
            p[self.body].rotation[0] = EIGHTH_TURN;
            p[self.tail].position[1] += 9.0 * scale;
            p[self.tail].position[2] -= 2.0 * scale;
            let three_halves = (std::f64::consts::PI * 3.0 / 2.0) as f32;
            for leg in [rh, lh] {
                p[leg].position[1] += 6.7 * scale;
                p[leg].position[2] -= 5.0 * scale;
                p[leg].rotation[0] = three_halves;
            }
            p[rf].rotation[0] = 5.811947;
            p[rf].position[0] += 0.01 * scale;
            p[rf].position[1] += 1.0 * scale;
            p[lf].rotation[0] = 5.811947;
            p[lf].position[0] -= 0.01 * scale;
            p[lf].position[1] += 1.0 * scale;
        } else {
            p[rh].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
            p[lh].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
            p[rf].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed;
            p[lf].rotation[0] = cos(walked * 0.6662) * 1.4 * speed;
        }
        p[self.real_head].rotation[2] = w.head_roll_angle + w.body_roll_angle(0.0);
        p[self.upper_body].rotation[2] = w.body_roll_angle(-0.08);
        p[self.body].rotation[2] = w.body_roll_angle(-0.16);
        p[self.real_tail].rotation[2] = w.body_roll_angle(-0.2);
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        p[self.tail].rotation[0] = w.tail_angle;
    }
}

/// `HoglinModel` (and the zoglin): ears flapping as it walks, the head thrown up as it attacks.
#[derive(Debug, Clone, PartialEq)]
pub struct Hoglin {
    head: usize,
    right_ear: usize,
    left_ear: usize,
    right_front_leg: usize,
    left_front_leg: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
}

impl Hoglin {
    pub(super) fn find(layer: &Layer) -> Option<Hoglin> {
        let at = |name| child(layer, 0, name);
        let head = at("head")?;
        Some(Hoglin {
            right_ear: child(layer, head, "right_ear")?,
            left_ear: child(layer, head, "left_ear")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            head,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        let ear = (std::f64::consts::PI * 2.0 / 9.0) as f32;
        p[self.right_ear].rotation[2] = -ear - speed * sin(walked);
        p[self.left_ear].rotation[2] = ear + speed * sin(walked);
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        // The attack: the head swings up and back over 10 ticks.
        let ticks = s.kind.hoglin().attack_animation_remaining_ticks;
        let thrown = 1.0 - (10 - 2 * ticks).wrapping_abs() as f32 / 10.0;
        p[self.head].rotation[0] = lerp(thrown, 0.87266463, (-std::f64::consts::PI / 9.0) as f32);
        if living.is_baby {
            p[self.head].position[1] += thrown * 2.5;
        }
        p[self.right_front_leg].rotation[0] = cos(walked) * 1.2 * speed;
        p[self.left_front_leg].rotation[0] = cos(walked + PI) * 1.2 * speed;
        p[self.right_hind_leg].rotation[0] = p[self.left_front_leg].rotation[0];
        p[self.left_hind_leg].rotation[0] = p[self.right_front_leg].rotation[0];
    }
}

/// `DolphinModel`: the body turned to the look, the tail beating while it swims.
#[derive(Debug, Clone, PartialEq)]
pub struct Dolphin {
    body: usize,
    tail: usize,
    tail_fin: usize,
}

impl Dolphin {
    pub(super) fn find(layer: &Layer) -> Option<Dolphin> {
        let body = child(layer, 0, "body")?;
        let tail = child(layer, body, "tail")?;
        Some(Dolphin {
            tail_fin: child(layer, tail, "tail_fin")?,
            body,
            tail,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        p[self.body].rotation[0] = living.x_rot * DEGREES;
        p[self.body].rotation[1] = living.y_rot * DEGREES;
        if s.kind.dolphin().is_moving {
            let beat = cos(living.age_in_ticks * 0.3);
            p[self.body].rotation[0] += -0.05 - 0.05 * beat;
            p[self.tail].rotation[0] = -0.1 * beat;
            p[self.tail_fin].rotation[0] = -0.2 * beat;
        }
    }
}
