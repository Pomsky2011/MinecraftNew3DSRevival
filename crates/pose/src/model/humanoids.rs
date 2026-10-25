//! The families built on `HumanoidModel`: the undead (zombies, their villagers, drowned, giants,
//! zombified piglins, skeletons, the bogged), endermen, piglins, armor stands, and the player
//! (with its cape and ears).

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth::{clamp, rot_lerp_rad};

use super::humanoid::{
    Attack, DEGREES, Humanoid, PI, bob_arms, cos, crossbow_charge, crossbow_hold, sin, zombie_arms,
};
use crate::state::{Arm, ArmPose, ArmorStand as ArmorStandState, Avatar, PiglinArmPose, State};
use crate::{PartPose, child};

/// `(float) (Math.PI / 6)`.
const SIXTH_TURN: f32 = (std::f64::consts::PI / 6.0) as f32;

/// `AbstractZombieModel`, `ZombieVillagerModel`: arms out ahead.
pub(super) fn zombie(h: &Humanoid, s: &State, p: &mut [PartPose]) {
    h.setup(&s.living, &s.humanoid, Attack::Humanoid, p);
    zombie_arms(
        h,
        s.kind.zombie().is_aggressive,
        &s.humanoid,
        s.living.age_in_ticks,
        p,
    );
}

/// `DrownedModel`: a zombie that throws tridents and swims.
pub(super) fn drowned(h: &Humanoid, s: &State, p: &mut [PartPose]) {
    zombie(h, s, p);
    let hs = &s.humanoid;
    for (pose, arm) in [
        (hs.left_arm_pose, h.left_arm),
        (hs.right_arm_pose, h.right_arm),
    ] {
        if pose == ArmPose::ThrowTrident {
            p[arm].rotation[0] = p[arm].rotation[0] * 0.5 - PI;
            p[arm].rotation[1] = 0.0;
        }
    }
    let swim = hs.swim_amount;
    if swim > 0.0 {
        let age = s.living.age_in_ticks;
        let reach = (-std::f64::consts::PI * 4.0 / 5.0) as f32;
        let (r, l) = (h.right_arm, h.left_arm);
        p[r].rotation[0] =
            rot_lerp_rad(swim, p[r].rotation[0], reach) + swim * 0.35 * sin(0.1 * age);
        p[l].rotation[0] =
            rot_lerp_rad(swim, p[l].rotation[0], reach) - swim * 0.35 * sin(0.1 * age);
        p[r].rotation[2] = rot_lerp_rad(swim, p[r].rotation[2], -0.15);
        p[l].rotation[2] = rot_lerp_rad(swim, p[l].rotation[2], 0.15);
        p[h.left_leg].rotation[0] -= swim * 0.55 * sin(0.1 * age);
        p[h.right_leg].rotation[0] += swim * 0.55 * sin(0.1 * age);
        p[h.head].rotation[0] = 0.0;
    }
}

/// `SkeletonModel`: arms up ahead while fighting with anything but a bow.
pub(super) fn skeleton(h: &Humanoid, s: &State, p: &mut [PartPose]) {
    h.setup(&s.living, &s.humanoid, Attack::Humanoid, p);
    let skeleton = s.kind.skeleton();
    if skeleton.is_aggressive && !skeleton.is_holding_bow {
        let f = s.humanoid.attack_time;
        let down = sin(f * PI);
        let up = sin((1.0 - (1.0 - f) * (1.0 - f)) * PI);
        let (r, l) = (h.right_arm, h.left_arm);
        p[r].rotation[2] = 0.0;
        p[l].rotation[2] = 0.0;
        p[r].rotation[1] = -(0.1 - down * 0.6);
        p[l].rotation[1] = 0.1 - down * 0.6;
        p[r].rotation[0] = -super::humanoid::QUARTER_TURN;
        p[l].rotation[0] = -super::humanoid::QUARTER_TURN;
        p[r].rotation[0] -= down * 1.2 - up * 0.4;
        p[l].rotation[0] -= down * 1.2 - up * 0.4;
        bob_arms(r, l, s.living.age_in_ticks, p);
    }
}

/// `BoggedModel`: a skeleton whose mushrooms can be sheared off.
#[derive(Debug, Clone, PartialEq)]
pub struct Bogged {
    pub(super) humanoid: Humanoid,
    mushrooms: usize,
}

impl Bogged {
    pub(super) fn find(layer: &Layer) -> Option<Bogged> {
        let humanoid = Humanoid::find(layer)?;
        Some(Bogged {
            mushrooms: child(layer, humanoid.head, "mushrooms")?,
            humanoid,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        skeleton(&self.humanoid, s, p);
        p[self.mushrooms].visible = !s.kind.skeleton().is_sheared;
    }
}

/// `EndermanModel`: long limbs that swing half as far, arms out for a carried block, the jaw
/// dropped when it's staring.
pub(super) fn enderman(h: &Humanoid, s: &State, p: &mut [PartPose]) {
    h.setup(&s.living, &s.humanoid, Attack::Humanoid, p);
    p[h.head].visible = true;
    for limb in [h.right_arm, h.left_arm, h.right_leg, h.left_leg] {
        p[limb].rotation[0] *= 0.5;
    }
    for limb in [h.right_arm, h.left_arm, h.right_leg, h.left_leg] {
        p[limb].rotation[0] = clamp(p[limb].rotation[0], -0.4, 0.4);
    }
    let enderman = s.kind.enderman();
    if enderman.carrying {
        p[h.right_arm].rotation[0] = -0.5;
        p[h.left_arm].rotation[0] = -0.5;
        p[h.right_arm].rotation[2] = 0.05;
        p[h.left_arm].rotation[2] = -0.05;
    }
    if enderman.is_creepy {
        p[h.head].position[1] -= 5.0;
        p[h.hat].position[1] += 5.0;
    }
}

/// `AbstractPiglinModel`: a humanoid whose ears flop as it walks.
#[derive(Debug, Clone, PartialEq)]
pub struct Piglin {
    pub(super) humanoid: Humanoid,
    left_ear: usize,
    right_ear: usize,
}

impl Piglin {
    pub(super) fn find(layer: &Layer) -> Option<Piglin> {
        let humanoid = Humanoid::find(layer)?;
        Some(Piglin {
            right_ear: child(layer, humanoid.head, "right_ear")?,
            left_ear: child(layer, humanoid.head, "left_ear")?,
            humanoid,
        })
    }

    fn ears(&self, s: &State, attack: Attack, p: &mut [PartPose]) {
        self.humanoid.setup(&s.living, &s.humanoid, attack, p);
        let flop = s.living.age_in_ticks * 0.1 + s.living.walk_animation_pos * 0.5;
        let reach = 0.08 + s.living.walk_animation_speed * 0.4;
        p[self.left_ear].rotation[2] = -SIXTH_TURN - cos(flop * 1.2) * reach;
        p[self.right_ear].rotation[2] = SIXTH_TURN + cos(flop) * reach;
    }

    /// `PiglinModel`: dancing, holding a sword high, crossbows, admiring gold.
    pub(super) fn piglin(&self, s: &State, p: &mut [PartPose]) {
        let piglin = s.kind.piglin();
        let attack = if piglin.arm_pose == PiglinArmPose::AttackingWithMeleeWeapon {
            Attack::PiglinMelee
        } else {
            Attack::Humanoid
        };
        self.ears(s, attack, p);
        let h = &self.humanoid;
        let hs = &s.humanoid;
        let right_handed = hs.main_arm == Arm::Right;
        match piglin.arm_pose {
            PiglinArmPose::Dancing => {
                let t = s.living.age_in_ticks / 60.0;
                p[self.right_ear].rotation[2] = SIXTH_TURN + DEGREES * sin(t * 30.0) * 10.0;
                p[self.left_ear].rotation[2] = -SIXTH_TURN - DEGREES * cos(t * 30.0) * 10.0;
                p[h.head].position[0] += sin(t * 10.0);
                p[h.head].position[1] += sin(t * 40.0) + 0.4;
                p[h.right_arm].rotation[2] = DEGREES * (70.0 + cos(t * 40.0) * 10.0);
                // Multiplied, as the game does, not negated: the two differ on a NaN's sign.
                #[allow(clippy::neg_multiply)]
                let mirrored = p[h.right_arm].rotation[2] * -1.0;
                p[h.left_arm].rotation[2] = mirrored;
                p[h.right_arm].position[1] += sin(t * 40.0) * 0.5 - 0.5;
                p[h.left_arm].position[1] += sin(t * 40.0) * 0.5 + 0.5;
                p[h.body].position[1] += sin(t * 40.0) * 0.35;
            }
            PiglinArmPose::AttackingWithMeleeWeapon if hs.attack_time == 0.0 => {
                // The sword held high, ready.
                p[h.arm(hs.main_arm)].rotation[0] = -1.8;
            }
            PiglinArmPose::CrossbowHold => crossbow_hold(h, right_handed, p),
            PiglinArmPose::CrossbowCharge => crossbow_charge(
                h,
                piglin.max_crossbow_charge_duration,
                hs.ticks_using_item,
                right_handed,
                p,
            ),
            PiglinArmPose::AdmiringItem => {
                p[h.head].rotation[0] = 0.5;
                p[h.head].rotation[1] = 0.0;
                if hs.main_arm == Arm::Left {
                    p[h.right_arm].rotation[1] = -0.5;
                    p[h.right_arm].rotation[0] = -0.9;
                } else {
                    p[h.left_arm].rotation[1] = 0.5;
                    p[h.left_arm].rotation[0] = -0.9;
                }
            }
            _ => {}
        }
    }

    /// `ZombifiedPiglinModel`: a piglin's ears, a zombie's arms.
    pub(super) fn zombified(&self, s: &State, p: &mut [PartPose]) {
        self.ears(s, Attack::Humanoid, p);
        zombie_arms(
            &self.humanoid,
            s.kind.zombie().is_aggressive,
            &s.humanoid,
            s.living.age_in_ticks,
            p,
        );
    }
}

/// `ArmorStandArmorModel`: a humanoid whose every limb is posed as set, not as it moves.
pub(super) fn armor_stand_armor(h: &Humanoid, s: &State, p: &mut [PartPose]) {
    h.setup(&s.living, &s.humanoid, Attack::Humanoid, p);
    let stand = s.kind.armor_stand();
    let set = |part: &mut PartPose, [x, y, z]: [f32; 3]| {
        part.rotation = [DEGREES * x, DEGREES * y, DEGREES * z]
    };
    set(&mut p[h.head], stand.head);
    set(&mut p[h.body], stand.body);
    set(&mut p[h.left_arm], stand.left_arm);
    set(&mut p[h.right_arm], stand.right_arm);
    set(&mut p[h.left_leg], stand.left_leg);
    set(&mut p[h.right_leg], stand.right_leg);
}

/// `ArmorStandModel`: the stand itself, its sticks following the body, its base plate kept
/// still while it turns.
#[derive(Debug, Clone, PartialEq)]
pub struct ArmorStand {
    pub(super) humanoid: Humanoid,
    right_body_stick: usize,
    left_body_stick: usize,
    shoulder_stick: usize,
    base_plate: usize,
}

impl ArmorStand {
    pub(super) fn find(layer: &Layer) -> Option<ArmorStand> {
        Some(ArmorStand {
            humanoid: Humanoid::find(layer)?,
            right_body_stick: child(layer, 0, "right_body_stick")?,
            left_body_stick: child(layer, 0, "left_body_stick")?,
            shoulder_stick: child(layer, 0, "shoulder_stick")?,
            base_plate: child(layer, 0, "base_plate")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        armor_stand_armor(&self.humanoid, s, p);
        // A stand has no hat: the game hides it when it builds the model, for good.
        p[self.humanoid.hat].visible = false;
        let stand: ArmorStandState = s.kind.armor_stand();
        p[self.base_plate].rotation[1] = DEGREES * -stand.y_rot;
        p[self.humanoid.left_arm].visible = stand.show_arms;
        p[self.humanoid.right_arm].visible = stand.show_arms;
        p[self.base_plate].visible = stand.show_base_plate;
        let [x, y, z] = stand.body;
        for stick in [
            self.right_body_stick,
            self.left_body_stick,
            self.shoulder_stick,
        ] {
            p[stick].rotation = [DEGREES * x, DEGREES * y, DEGREES * z];
        }
    }
}

/// `PlayerModel`: a humanoid with the skin's outer layers, each shown as the player chose; only
/// the head for a spectator.
#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub(super) humanoid: Humanoid,
    jacket: usize,
    left_sleeve: usize,
    right_sleeve: usize,
    left_pants: usize,
    right_pants: usize,
}

impl Player {
    pub(super) fn find(layer: &Layer) -> Option<Player> {
        let humanoid = Humanoid::find(layer)?;
        Some(Player {
            jacket: child(layer, humanoid.body, "jacket")?,
            left_sleeve: child(layer, humanoid.left_arm, "left_sleeve")?,
            right_sleeve: child(layer, humanoid.right_arm, "right_sleeve")?,
            left_pants: child(layer, humanoid.left_leg, "left_pants")?,
            right_pants: child(layer, humanoid.right_leg, "right_pants")?,
            humanoid,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let avatar: Avatar = s.kind.avatar();
        let h = &self.humanoid;
        for part in [h.body, h.right_arm, h.left_arm, h.right_leg, h.left_leg] {
            p[part].visible = !avatar.is_spectator;
        }
        p[h.hat].visible = avatar.show_hat;
        p[self.jacket].visible = avatar.show_jacket;
        p[self.left_pants].visible = avatar.show_left_pants;
        p[self.right_pants].visible = avatar.show_right_pants;
        p[self.left_sleeve].visible = avatar.show_left_sleeve;
        p[self.right_sleeve].visible = avatar.show_right_sleeve;
        h.setup(&s.living, &s.humanoid, Attack::Humanoid, p);
    }
}

/// `PlayerCapeModel`: the player, and its cape swung by the player's motion.
#[derive(Debug, Clone, PartialEq)]
pub struct Cape {
    pub(super) player: Player,
    cape: usize,
}

impl Cape {
    pub(super) fn find(layer: &Layer) -> Option<Cape> {
        let player = Player::find(layer)?;
        Some(Cape {
            cape: child(layer, player.humanoid.body, "cape")?,
            player,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        use n3dsr_assets::joml::{Mat3, Quat};
        self.player.setup(s, p);
        let avatar = s.kind.avatar();
        // The swing as a quaternion, applied on top of the cape's rotation (`ModelPart.rotateBy`).
        let swing = Quat::IDENTITY
            .rotate_y(-PI)
            .rotate_x((6.0 + avatar.cape_lean / 2.0 + avatar.cape_flap) * DEGREES)
            .rotate_z(avatar.cape_lean2 / 2.0 * DEGREES)
            .rotate_y((180.0 - avatar.cape_lean2 / 2.0) * DEGREES);
        let [x, y, z] = p[self.cape].rotation;
        p[self.cape].rotation = Mat3::rotation_zyx(z, y, x)
            .rotate(&swing)
            .euler_angles_zyx();
    }
}
