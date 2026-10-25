//! A render state from the vectors' `set` lines, by the game's field names: `<field> <value>`, or
//! `<class>.<field>` where a subclass's field hides one of the same name.

use n3dsr_pose::state::{
    Allay, Arm, ArmPose, Armadillo, ArmorStand, Arrow, Avatar, Axolotl, Bat, Bee, Boat, Breeze,
    Camel, Chicken, CopperGolem, Creaking, Dolphin, EndCrystal, EnderDragon, Enderman, Equine,
    EvokerFangs, Feline, Fox, Frog, Goat, Guardian, Hand, HappyGhast, Hoglin, Illager,
    IllagerArmPose, IronGolem, Kind, Kinetic, Llama, Nautilus, Panda, Parrot, ParrotPose, Phantom,
    Piglin, PiglinArmPose, PolarBear, Rabbit, Ravager, Sheep, Shulker, Skeleton, Slime, Sniffer,
    Squid, State, Strider, Swing, Turtle, Vex, Villager, Warden, Witch, Wither, Wolf, Zombie,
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

/// An animation state: the tick it started, or `stopped`.
fn started(value: &str) -> Option<i32> {
    (value != "stopped").then(|| value.parse().unwrap())
}

/// `null`, or a `Vec3`'s three doubles as raw bits.
fn double3(value: &str) -> Option<[f64; 3]> {
    if value == "null" {
        return None;
    }
    let v: Vec<f64> = value
        .split(' ')
        .map(|f| f64::from_bits(u64::from_str_radix(f, 16).unwrap()))
        .collect();
    Some([v[0], v[1], v[2]])
}

fn two(value: &str) -> [f32; 2] {
    let v: Vec<f32> = value.split(' ').map(bits).collect();
    [v[0], v[1]]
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
    if value == "-" || value == "empty" {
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
    let (mut warden, mut camel, mut sniffer) =
        (Warden::default(), Camel::default(), Sniffer::default());
    let (mut frog, mut armadillo, mut breeze) =
        (Frog::default(), Armadillo::default(), Breeze::default());
    let (mut creaking, mut bat, mut golem) =
        (Creaking::default(), Bat::default(), CopperGolem::default());
    let mut nautilus = Nautilus::default();
    let (mut equine, mut feline, mut chicken) =
        (Equine::default(), Feline::default(), Chicken::default());
    let (mut rabbit, mut llama, mut wolf) = (Rabbit::default(), Llama::default(), Wolf::default());
    let (mut hoglin, mut dolphin) = (Hoglin::default(), Dolphin::default());
    let (mut boat, mut arrow, mut slime) = (Boat::default(), Arrow::default(), Slime::default());
    let (mut squid, mut crystal, mut phantom) =
        (Squid::default(), EndCrystal::default(), Phantom::default());
    let (mut allay, mut axolotl, mut bee) = (Allay::default(), Axolotl::default(), Bee::default());
    let (mut fangs, mut guardian, mut ghast) = (
        EvokerFangs::default(),
        Guardian::default(),
        HappyGhast::default(),
    );
    let (mut golem_iron, mut villager, mut witch) =
        (IronGolem::default(), Villager::default(), Witch::default());
    let (mut shulker, mut vex, mut parrot, mut wither) = (
        Shulker::default(),
        Vex::default(),
        Parrot::default(),
        Wither::default(),
    );
    let (mut illager, mut ravager, mut strider) =
        (Illager::default(), Ravager::default(), Strider::default());
    let (mut fox, mut dragon) = (Fox::default(), EnderDragon::default());
    for &(field, value) in sets {
        // The armor stand's own fields keep their class; the rest are the same field wherever.
        let name = match field.split_once('.') {
            Some(("ArmorStandRenderState" | "ParrotRenderState" | "IllagerRenderState", _)) => {
                field
            }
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
            "isInWater" => living.is_in_water = flag(value),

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
            "isCrouching" => {
                h.is_crouching = flag(value);
                feline.is_crouching = flag(value);
                fox.is_crouching = flag(value);
            }
            "isFallFlying" => h.is_fall_flying = flag(value),
            "isPassenger" => h.is_passenger = flag(value),
            "isUsingItem" => h.is_using_item = flag(value),

            "headEatPositionScale" => sheep.head_eat_position_scale = bits(value),
            "headEatAngleScale" => sheep.head_eat_angle_scale = bits(value),
            "isOnLand" => turtle.is_on_land = flag(value),
            "isLayingEgg" => turtle.is_laying_egg = flag(value),
            "hasEgg" => turtle.has_egg = flag(value),
            "standScale" => bear.stand_scale = bits(value),
            "isUnhappy" => {
                panda.is_unhappy = flag(value);
                villager.is_unhappy = flag(value);
            }
            "isSneezing" => panda.is_sneezing = flag(value),
            "sneezeTime" => panda.sneeze_time = value.parse().unwrap(),
            "isEating" => panda.is_eating = flag(value),
            "isScared" => panda.is_scared = flag(value),
            "sitAmount" => panda.sit_amount = bits(value),
            "lieOnBackAmount" => panda.lie_on_back_amount = bits(value),
            "hasLeftHorn" => goat.has_left_horn = flag(value),
            "hasRightHorn" => goat.has_right_horn = flag(value),
            "rammingXHeadRot" => goat.ramming_x_head_rot = bits(value),

            "isAggressive" => {
                zombie.is_aggressive = flag(value);
                skeleton.is_aggressive = flag(value);
            }
            "isAngry" => {
                wolf.is_angry = flag(value);
                bee.is_angry = flag(value);
            }
            "isHoldingBow" => skeleton.is_holding_bow = flag(value),
            "isSheared" => skeleton.is_sheared = flag(value),
            "carriedBlock" => enderman.carrying = flag(value),
            "isCreepy" => enderman.is_creepy = flag(value),
            "armPose" if kind.starts_with("Piglin") => {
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
            "tendrilAnimation" => warden.tendril_animation = bits(value),
            "isRidden" => {
                camel.is_ridden = flag(value);
                equine.is_ridden = flag(value);
                ghast.is_ridden = flag(value);
                strider.is_ridden = flag(value);
            }
            "jumpCooldown" => camel.jump_cooldown = bits(value),
            "sitAnimationState" => camel.sit = started(value),
            "sitPoseAnimationState" => camel.sit_pose = started(value),
            "sitUpAnimationState" => camel.sit_up = started(value),
            "dashAnimationState" => camel.dash = started(value),
            "isSearching" => sniffer.is_searching = flag(value),
            "sniffingAnimationState" => sniffer.sniffing = started(value),
            "risingAnimationState" => sniffer.rising = started(value),
            "feelingHappyAnimationState" => sniffer.feeling_happy = started(value),
            "scentingAnimationState" => sniffer.scenting = started(value),
            "isSwimming" => frog.is_swimming = flag(value),
            "jumpAnimationState" => frog.jump = started(value),
            "croakAnimationState" => frog.croak = started(value),
            "tongueAnimationState" => frog.tongue = started(value),
            "swimIdleAnimationState" => frog.swim_idle = started(value),
            "isHidingInShell" => armadillo.is_hiding_in_shell = flag(value),
            "rollOutAnimationState" => armadillo.roll_out = started(value),
            "rollUpAnimationState" => armadillo.roll_up = started(value),
            "peekAnimationState" => armadillo.peek = started(value),
            "idle" => breeze.idle = started(value),
            "shoot" => breeze.shoot = started(value),
            "slide" => breeze.slide = started(value),
            "slideBack" => breeze.slide_back = started(value),
            "inhale" => breeze.inhale = started(value),
            "longJump" => breeze.long_jump = started(value),
            "canMove" => creaking.can_move = flag(value),
            "invulnerabilityAnimationState" => creaking.invulnerability = started(value),
            "deathAnimationState" => creaking.death = started(value),
            "isResting" => bat.is_resting = flag(value),
            "flyAnimationState" => bat.fly = started(value),
            "restAnimationState" => bat.rest = started(value),
            "rightHandItemState" => {
                h.right_hand_held = value == "held";
                golem.holding |= value == "held";
                vex.right_hand_held = value == "held";
            }
            "leftHandItemState" => {
                h.left_hand_held = value == "held";
                golem.holding |= value == "held";
                vex.left_hand_held = value == "held";
            }
            "interactionGetItem" => golem.get_item = started(value),
            "interactionGetNoItem" => golem.get_no_item = started(value),
            "interactionDropItem" => golem.drop_item = started(value),
            "interactionDropNoItem" => golem.drop_no_item = started(value),
            "bodyArmorItem" => nautilus.has_body_armor = value != "empty",
            // Shared names, each kind its own.
            "attackAnimationState" => {
                warden.attack = started(value);
                creaking.attack = started(value);
            }
            "diggingAnimationState" => {
                warden.digging = started(value);
                sniffer.digging = started(value);
            }
            "idleAnimationState" => {
                camel.idle = started(value);
                golem.idle = started(value);
            }
            "sonicBoomAnimationState" => warden.sonic_boom = started(value),
            "emergeAnimationState" => warden.emerge = started(value),
            "roarAnimationState" => warden.roar = started(value),
            "sniffAnimationState" => warden.sniff = started(value),
            "animateTail" => equine.animate_tail = flag(value),
            "eatAnimation" => equine.eat_animation = bits(value),
            "standAnimation" => equine.stand_animation = bits(value),
            "feedingAnimation" => equine.feeding_animation = bits(value),
            "hasChest" => {
                equine.has_chest = flag(value);
                llama.has_chest = flag(value);
            }
            "isSprinting" => feline.is_sprinting = flag(value),
            "isSitting" => {
                feline.is_sitting = flag(value);
                wolf.is_sitting = flag(value);
                fox.is_sitting = flag(value);
                dragon.is_sitting = flag(value);
            }
            "lieDownAmount" => feline.lie_down_amount = bits(value),
            "lieDownAmountTail" => feline.lie_down_amount_tail = bits(value),
            "relaxStateOneAmount" => feline.relax_state_one_amount = bits(value),
            "flap" => chicken.flap = bits(value),
            "flapSpeed" => chicken.flap_speed = bits(value),
            "jumpCompletion" => rabbit.jump_completion = bits(value),
            "tailAngle" => wolf.tail_angle = bits(value),
            "headRollAngle" => {
                wolf.head_roll_angle = bits(value);
                fox.head_roll_angle = bits(value);
            }
            "shakeAnim" => wolf.shake_anim = bits(value),
            "attackAnimationRemainingTicks" => {
                hoglin.attack_animation_remaining_ticks = value.parse().unwrap()
            }
            "isMoving" => dolphin.is_moving = flag(value),
            "rowingTimeLeft" => boat.rowing_time_left = bits(value),
            "rowingTimeRight" => boat.rowing_time_right = bits(value),
            "shake" => arrow.shake = bits(value),
            "squish" => slime.squish = bits(value),
            "tentacleAngle" => squid.tentacle_angle = bits(value),
            "showsBottom" => crystal.shows_bottom = flag(value),
            "flapTime" => {
                phantom.flap_time = bits(value);
                dragon.flap_time = bits(value);
            }
            "elytraRotX" => h.elytra_rot_x = bits(value),
            "elytraRotY" => h.elytra_rot_y = bits(value),
            "elytraRotZ" => h.elytra_rot_z = bits(value),
            "isDancing" => allay.is_dancing = flag(value),
            "isSpinning" => allay.is_spinning = flag(value),
            "spinningProgress" => allay.spinning_progress = bits(value),
            "holdingAnimationProgress" => allay.holding_animation_progress = bits(value),
            "playingDeadFactor" => axolotl.playing_dead_factor = bits(value),
            "movingFactor" => axolotl.moving_factor = bits(value),
            "inWaterFactor" => axolotl.in_water_factor = bits(value),
            "onGroundFactor" => axolotl.on_ground_factor = bits(value),
            "rollAmount" => {
                bee.roll_amount = bits(value);
                panda.roll_amount = bits(value);
            }
            "hasStinger" => bee.has_stinger = flag(value),
            "isOnGround" => bee.is_on_ground = flag(value),
            "biteProgress" => fangs.bite_progress = bits(value),
            "spikesAnimation" => guardian.spikes_animation = bits(value),
            "tailAnimation" => guardian.tail_animation = bits(value),
            "eyePosition" => guardian.eye_position = double3(value).unwrap(),
            "lookDirection" => guardian.look_direction = double3(value),
            "lookAtPosition" => guardian.look_at_position = double3(value),
            "bodyItem" => ghast.has_body_item = value != "empty",
            "bodyRot" => living.body_rot = bits(value),
            "attackTicksRemaining" => {
                golem_iron.attack_ticks_remaining = bits(value);
                ravager.attack_ticks_remaining = bits(value);
            }
            "offerFlowerTick" => golem_iron.offer_flower_tick = value.parse().unwrap(),
            "entityId" => witch.entity_id = value.parse().unwrap(),
            "isHoldingItem" => witch.is_holding_item = flag(value),
            "peekAmount" => shulker.peek_amount = bits(value),
            "yHeadRot" => shulker.y_head_rot = bits(value),
            "yBodyRot" => shulker.y_body_rot = bits(value),
            "isCharging" => vex.is_charging = flag(value),
            "flapAngle" => parrot.flap_angle = bits(value),
            "armPose" => {
                illager.arm_pose = match value {
                    "CROSSED" => IllagerArmPose::Crossed,
                    "ATTACKING" => IllagerArmPose::Attacking,
                    "SPELLCASTING" => IllagerArmPose::Spellcasting,
                    "BOW_AND_ARROW" => IllagerArmPose::BowAndArrow,
                    "CROSSBOW_HOLD" => IllagerArmPose::CrossbowHold,
                    "CROSSBOW_CHARGE" => IllagerArmPose::CrossbowCharge,
                    "CELEBRATING" => IllagerArmPose::Celebrating,
                    "NEUTRAL" => IllagerArmPose::Neutral,
                    _ => panic!("no illager arm pose {value}"),
                }
            }
            "ParrotRenderState.pose" => {
                parrot.pose = match value {
                    "FLYING" => ParrotPose::Flying,
                    "STANDING" => ParrotPose::Standing,
                    "SITTING" => ParrotPose::Sitting,
                    "PARTY" => ParrotPose::Party,
                    "ON_SHOULDER" => ParrotPose::OnShoulder,
                    _ => panic!("no parrot pose {value}"),
                }
            }
            "xHeadRots" => wither.x_head_rots = two(value),
            "yHeadRots" => wither.y_head_rots = two(value),
            "IllagerRenderState.mainArm" => illager.main_arm = arm(value),
            "IllagerRenderState.maxCrossbowChargeDuration" => {
                illager.max_crossbow_charge_duration = value.parse().unwrap()
            }
            "IllagerRenderState.ticksUsingItem" => illager.ticks_using_item = bits(value),
            "isRiding" => illager.is_riding = flag(value),
            "attackAnim" => illager.attack_anim = bits(value),
            "stunnedTicksRemaining" => ravager.stunned_ticks_remaining = bits(value),
            "roarAnimation" => ravager.roar_animation = bits(value),
            "crouchAmount" => fox.crouch_amount = bits(value),
            "isSleeping" => fox.is_sleeping = flag(value),
            "isFaceplanted" => fox.is_faceplanted = flag(value),
            "@legMotionPos" => fox.leg_motion_pos = bits(value),
            "isLandingOrTakingOff" => dragon.is_landing_or_taking_off = flag(value),
            "distanceToEgg" => {
                dragon.distance_to_egg = f64::from_bits(u64::from_str_radix(value, 16).unwrap())
            }
            "partialTicks" => dragon.partial_ticks = bits(value),
            "flightHistory" => {
                let f: Vec<&str> = value.split(' ').collect();
                for pair in f[1..].chunks(2) {
                    let y = f64::from_bits(u64::from_str_radix(pair[0], 16).unwrap());
                    dragon.flight_history.record(y, bits(pair[1]));
                }
            }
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
        "WardenRenderState" => Kind::Warden(warden),
        "CamelRenderState" => Kind::Camel(camel),
        "SnifferRenderState" => Kind::Sniffer(sniffer),
        "FrogRenderState" => Kind::Frog(frog),
        "ArmadilloRenderState" => Kind::Armadillo(armadillo),
        "BreezeRenderState" => Kind::Breeze(breeze),
        "CreakingRenderState" => Kind::Creaking(creaking),
        "BatRenderState" => Kind::Bat(bat),
        "CopperGolemRenderState" => Kind::CopperGolem(golem),
        "NautilusRenderState" => Kind::Nautilus(nautilus),
        "EquineRenderState" | "DonkeyRenderState" | "HorseRenderState" => Kind::Equine(equine),
        "FelineRenderState" | "CatRenderState" => Kind::Feline(feline),
        "ChickenRenderState" => Kind::Chicken(chicken),
        "RabbitRenderState" => Kind::Rabbit(rabbit),
        "LlamaRenderState" => Kind::Llama(llama),
        "WolfRenderState" => Kind::Wolf(wolf),
        "HoglinRenderState" => Kind::Hoglin(hoglin),
        "DolphinRenderState" => Kind::Dolphin(dolphin),
        "BoatRenderState" => Kind::Boat(boat),
        "ArrowRenderState" | "TippableArrowRenderState" => Kind::Arrow(arrow),
        "SlimeRenderState" => Kind::Slime(slime),
        "SquidRenderState" => Kind::Squid(squid),
        "EndCrystalRenderState" => Kind::EndCrystal(crystal),
        "PhantomRenderState" => Kind::Phantom(phantom),
        "AllayRenderState" => Kind::Allay(allay),
        "AxolotlRenderState" => Kind::Axolotl(axolotl),
        "BeeRenderState" => Kind::Bee(bee),
        "EvokerFangsRenderState" => Kind::EvokerFangs(fangs),
        "GuardianRenderState" => Kind::Guardian(guardian),
        "HappyGhastRenderState" => Kind::HappyGhast(ghast),
        "IronGolemRenderState" => Kind::IronGolem(golem_iron),
        "VillagerRenderState" => Kind::Villager(villager),
        "WitchRenderState" => Kind::Witch(witch),
        "ShulkerRenderState" => Kind::Shulker(shulker),
        "VexRenderState" => Kind::Vex(vex),
        "ParrotRenderState" => Kind::Parrot(parrot),
        "WitherRenderState" => Kind::Wither(wither),
        "IllagerRenderState" | "EvokerRenderState" | "IllusionerRenderState" => {
            Kind::Illager(illager)
        }
        "RavagerRenderState" => Kind::Ravager(ravager),
        "StriderRenderState" => Kind::Strider(strider),
        "FoxRenderState" => Kind::Fox(fox),
        "EnderDragonRenderState" => Kind::EnderDragon(dragon),
        _ => Kind::Plain,
    };
    state
}
