//! A render state from the vectors' `set` lines, by the game's field names: `<field> <value>`, or
//! `<class>.<field>` where a subclass's field hides one of the same name.

use n3dsr_pose::state::{
    Arm, ArmPose, ArmorStand, Avatar, Enderman, Goat, Hand, Kind, Kinetic, Panda, Piglin,
    PiglinArmPose, PolarBear, Sheep, Skeleton, State, Swing, Turtle, Zombie,
};

pub fn flag(value: &str) -> bool {
    value == "true"
}

pub fn bits(value: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(value, 16).unwrap())
}

fn three(value: &str) -> [f32; 3] {
    let v: Vec<f32> = value.split(' ').map(bits).collect();
    [v[0], v[1], v[2]]
}

fn arm(value: &str) -> Arm {
    match value {
        "RIGHT" => Arm::Right,
        "LEFT" => Arm::Left,
        _ => panic!("no arm {value}"),
    }
}

fn arm_pose(value: &str) -> ArmPose {
    match value {
        "EMPTY" => ArmPose::Empty,
        "ITEM" => ArmPose::Item,
        "BLOCK" => ArmPose::Block,
        "BOW_AND_ARROW" => ArmPose::BowAndArrow,
        "THROW_TRIDENT" => ArmPose::ThrowTrident,
        "CROSSBOW_CHARGE" => ArmPose::CrossbowCharge,
        "CROSSBOW_HOLD" => ArmPose::CrossbowHold,
        "SPYGLASS" => ArmPose::Spyglass,
        "TOOT_HORN" => ArmPose::TootHorn,
        "BRUSH" => ArmPose::Brush,
        "SPEAR" => ArmPose::Spear,
        _ => panic!("no arm pose {value}"),
    }
}

/// `-`, or a spear's `<delay> <dismount|-> <knockback|-> <damage|-> <forward bits>`.
fn kinetic(value: &str) -> Option<Kinetic> {
    if value == "-" {
        return None;
    }
    let f: Vec<&str> = value.split(' ').collect();
    let ticks = |t: &str| (t != "-").then(|| t.parse().unwrap());
    Some(Kinetic {
        delay_ticks: f[0].parse().unwrap(),
        dismount_ticks: ticks(f[1]),
        knockback_ticks: ticks(f[2]),
        damage_ticks: ticks(f[3]),
        forward_movement: bits(f[4]),
    })
}

pub fn state(kind: &str, sets: &[(&str, &str)]) -> State {
    let mut state = State::default();
    let (mut sheep, mut turtle, mut bear) =
        (Sheep::default(), Turtle::default(), PolarBear::default());
    let (mut panda, mut goat) = (Panda::default(), Goat::default());
    let (mut zombie, mut skeleton, mut enderman) =
        (Zombie::default(), Skeleton::default(), Enderman::default());
    let (mut piglin, mut stand, mut avatar) =
        (Piglin::default(), ArmorStand::default(), Avatar::default());
    for &(field, value) in sets {
        // The armor stand's own fields keep their class; the rest are the same field wherever.
        let name = match field.split_once('.') {
            Some(("ArmorStandRenderState", _)) => field,
            Some((_, name)) => name,
            None => field,
        };
        let living = &mut state.living;
        let h = &mut state.humanoid;
        match name {
            "ageInTicks" => living.age_in_ticks = bits(value),
            "isBaby" => living.is_baby = flag(value),
            "xRot" => living.x_rot = bits(value),
            "yRot" => living.y_rot = bits(value),
            "walkAnimationPos" => living.walk_animation_pos = bits(value),
            "walkAnimationSpeed" => living.walk_animation_speed = bits(value),
            "ageScale" => living.age_scale = bits(value),

            "mainArm" => h.main_arm = arm(value),
            "rightArmPose" => h.right_arm_pose = arm_pose(value),
            "leftArmPose" => h.left_arm_pose = arm_pose(value),
            "rightHandItemStack" => h.right_hand_kinetic = kinetic(value),
            "leftHandItemStack" => h.left_hand_kinetic = kinetic(value),
            "swingAnimationType" => {
                h.swing = match value {
                    "NONE" => Swing::None,
                    "WHACK" => Swing::Whack,
                    "STAB" => Swing::Stab,
                    _ => panic!("no swing {value}"),
                }
            }
            "attackTime" => h.attack_time = bits(value),
            "attackArm" => h.attack_arm = arm(value),
            "swimAmount" => h.swim_amount = bits(value),
            "speedValue" => h.speed_value = bits(value),
            "maxCrossbowChargeDuration" => h.max_crossbow_charge_duration = bits(value),
            "ticksUsingItem" => h.ticks_using_item = bits(value),
            "useItemHand" => {
                h.use_item_hand = match value {
                    "MAIN_HAND" => Hand::Main,
                    "OFF_HAND" => Hand::Off,
                    _ => panic!("no hand {value}"),
                }
            }
            "isCrouching" => h.is_crouching = flag(value),
            "isFallFlying" => h.is_fall_flying = flag(value),
            "isPassenger" => h.is_passenger = flag(value),
            "isUsingItem" => h.is_using_item = flag(value),

            "headEatPositionScale" => sheep.head_eat_position_scale = bits(value),
            "headEatAngleScale" => sheep.head_eat_angle_scale = bits(value),
            "isOnLand" => turtle.is_on_land = flag(value),
            "isLayingEgg" => turtle.is_laying_egg = flag(value),
            "hasEgg" => turtle.has_egg = flag(value),
            "standScale" => bear.stand_scale = bits(value),
            "isUnhappy" => panda.is_unhappy = flag(value),
            "isSneezing" => panda.is_sneezing = flag(value),
            "sneezeTime" => panda.sneeze_time = value.parse().unwrap(),
            "isEating" => panda.is_eating = flag(value),
            "isScared" => panda.is_scared = flag(value),
            "sitAmount" => panda.sit_amount = bits(value),
            "lieOnBackAmount" => panda.lie_on_back_amount = bits(value),
            "rollAmount" => panda.roll_amount = bits(value),
            "hasLeftHorn" => goat.has_left_horn = flag(value),
            "hasRightHorn" => goat.has_right_horn = flag(value),
            "rammingXHeadRot" => goat.ramming_x_head_rot = bits(value),

            "isAggressive" => {
                zombie.is_aggressive = flag(value);
                skeleton.is_aggressive = flag(value);
            }
            "isHoldingBow" => skeleton.is_holding_bow = flag(value),
            "isSheared" => skeleton.is_sheared = flag(value),
            "carriedBlock" => enderman.carrying = flag(value),
            "isCreepy" => enderman.is_creepy = flag(value),
            "armPose" => {
                piglin.arm_pose = match value {
                    "ATTACKING_WITH_MELEE_WEAPON" => PiglinArmPose::AttackingWithMeleeWeapon,
                    "CROSSBOW_HOLD" => PiglinArmPose::CrossbowHold,
                    "CROSSBOW_CHARGE" => PiglinArmPose::CrossbowCharge,
                    "ADMIRING_ITEM" => PiglinArmPose::AdmiringItem,
                    "DANCING" => PiglinArmPose::Dancing,
                    "DEFAULT" => PiglinArmPose::Default,
                    _ => panic!("no piglin arm pose {value}"),
                }
            }
            "maxCrossbowChageDuration" => piglin.max_crossbow_charge_duration = bits(value),

            "ArmorStandRenderState.yRot" => stand.y_rot = bits(value),
            "showArms" => stand.show_arms = flag(value),
            "showBasePlate" => stand.show_base_plate = flag(value),
            "headPose" => stand.head = three(value),
            "bodyPose" => stand.body = three(value),
            "ArmorStandRenderState.leftArmPose" => stand.left_arm = three(value),
            "ArmorStandRenderState.rightArmPose" => stand.right_arm = three(value),
            "leftLegPose" => stand.left_leg = three(value),
            "rightLegPose" => stand.right_leg = three(value),

            "isSpectator" => avatar.is_spectator = flag(value),
            "showHat" => avatar.show_hat = flag(value),
            "showJacket" => avatar.show_jacket = flag(value),
            "showLeftPants" => avatar.show_left_pants = flag(value),
            "showRightPants" => avatar.show_right_pants = flag(value),
            "showLeftSleeve" => avatar.show_left_sleeve = flag(value),
            "showRightSleeve" => avatar.show_right_sleeve = flag(value),
            "capeFlap" => avatar.cape_flap = bits(value),
            "capeLean" => avatar.cape_lean = bits(value),
            "capeLean2" => avatar.cape_lean2 = bits(value),
            // Not read by any family done yet; a family that reads one fails until it's here.
            _ => {}
        }
    }
    state.humanoid.undead = matches!(
        kind,
        "ZombieRenderState" | "ZombieVillagerRenderState" | "ZombifiedPiglinRenderState"
    );
    state.kind = match kind {
        "SheepRenderState" => Kind::Sheep(sheep),
        "TurtleRenderState" => Kind::Turtle(turtle),
        "PolarBearRenderState" => Kind::PolarBear(bear),
        "PandaRenderState" => Kind::Panda(panda),
        "GoatRenderState" => Kind::Goat(goat),
        "ZombieRenderState" | "ZombieVillagerRenderState" | "ZombifiedPiglinRenderState" => {
            Kind::Zombie(zombie)
        }
        "SkeletonRenderState" | "BoggedRenderState" => Kind::Skeleton(skeleton),
        "EndermanRenderState" => Kind::Enderman(enderman),
        "PiglinRenderState" => Kind::Piglin(piglin),
        "ArmorStandRenderState" => Kind::ArmorStand(stand),
        "AvatarRenderState" => Kind::Avatar(avatar),
        _ => Kind::Plain,
    };
    state
}
