//! What a model's code reads of its entity: the game's render state (`EntityRenderState` and its
//! kinds), with only the fields some model reads. Angles in degrees, as the game keeps them,
//! unless a field says otherwise.

/// `LivingEntityRenderState` (with `EntityRenderState` under it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Living {
    /// Ticks since the entity was made, with the frame's part of a tick.
    pub age_in_ticks: f32,
    /// The head's pitch, and its yaw relative to the body.
    pub x_rot: f32,
    pub y_rot: f32,
    /// How far the legs have walked, and how fast they're walking now (0 standing, about 1 at
    /// full speed): `WalkAnimationState`'s position and speed.
    pub walk_animation_pos: f32,
    pub walk_animation_speed: f32,
    /// 1 for adults, less for babies.
    pub age_scale: f32,
    /// The body's yaw, which side heads (the wither's) turn relative to.
    pub body_rot: f32,
    pub is_baby: bool,
    pub is_in_water: bool,
}

impl Default for Living {
    /// As the game makes one.
    fn default() -> Self {
        Living {
            age_in_ticks: 0.0,
            x_rot: 0.0,
            y_rot: 0.0,
            walk_animation_pos: 0.0,
            walk_animation_speed: 0.0,
            age_scale: 1.0,
            body_rot: 0.0,
            is_baby: false,
            is_in_water: false,
        }
    }
}

/// `HumanoidArm`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Arm {
    #[default]
    Right,
    Left,
}

/// `InteractionHand`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hand {
    #[default]
    Main,
    Off,
}

/// `HumanoidModel.ArmPose`: how an arm holds what it holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ArmPose {
    #[default]
    Empty,
    Item,
    Block,
    BowAndArrow,
    ThrowTrident,
    CrossbowCharge,
    CrossbowHold,
    Spyglass,
    TootHorn,
    Brush,
    Spear,
}

impl ArmPose {
    /// Held in both hands: the other arm's pose then follows this one's.
    pub fn is_two_handed(self) -> bool {
        matches!(
            self,
            ArmPose::BowAndArrow | ArmPose::CrossbowCharge | ArmPose::CrossbowHold
        )
    }

    /// Poses the other arm too, so the other arm's own pose isn't applied.
    pub fn affects_offhand_pose(self) -> bool {
        matches!(
            self,
            ArmPose::BowAndArrow
                | ArmPose::ThrowTrident
                | ArmPose::CrossbowCharge
                | ArmPose::CrossbowHold
                | ArmPose::Spear
        )
    }
}

/// `SwingAnimationType`: how the arm moves when attacking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Swing {
    None,
    #[default]
    Whack,
    Stab,
}

/// What models read of a held spear: its `KineticWeapon` component (the item's data). Durations
/// in ticks; `None` where the item has no such condition.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Kinetic {
    pub delay_ticks: i32,
    pub dismount_ticks: Option<i32>,
    pub knockback_ticks: Option<i32>,
    pub damage_ticks: Option<i32>,
    pub forward_movement: f32,
}

/// `HumanoidRenderState` (with `ArmedEntityRenderState` under it): what anything shaped like a
/// player has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Humanoid {
    pub main_arm: Arm,
    pub right_arm_pose: ArmPose,
    pub left_arm_pose: ArmPose,
    /// The spear in each hand, if it holds one.
    pub right_hand_kinetic: Option<Kinetic>,
    pub left_hand_kinetic: Option<Kinetic>,
    pub swing: Swing,
    /// How far into an attack swing, 0 to 1 (0 not swinging).
    pub attack_time: f32,
    pub attack_arm: Arm,
    /// How far into swimming (or crawling), 0 to 1.
    pub swim_amount: f32,
    /// What walking is divided by (more while flying with elytra).
    pub speed_value: f32,
    pub max_crossbow_charge_duration: f32,
    pub ticks_using_item: f32,
    pub use_item_hand: Hand,
    pub is_crouching: bool,
    pub is_fall_flying: bool,
    pub is_passenger: bool,
    pub is_using_item: bool,
    /// Whether each hand holds anything (`ItemStackRenderState.isEmpty()` the other way).
    pub right_hand_held: bool,
    pub left_hand_held: bool,
    /// The wearer's elytra, as their flight sets them (radians).
    pub elytra_rot_x: f32,
    pub elytra_rot_y: f32,
    pub elytra_rot_z: f32,
    /// The undead (zombies, skeletons, zombified piglins) use their main hand's item for either
    /// arm (`UndeadRenderState`).
    pub undead: bool,
}

impl Default for Humanoid {
    fn default() -> Self {
        Humanoid {
            main_arm: Arm::Right,
            right_arm_pose: ArmPose::Empty,
            left_arm_pose: ArmPose::Empty,
            right_hand_kinetic: None,
            left_hand_kinetic: None,
            swing: Swing::Whack,
            attack_time: 0.0,
            attack_arm: Arm::Right,
            swim_amount: 0.0,
            speed_value: 1.0,
            max_crossbow_charge_duration: 0.0,
            ticks_using_item: 0.0,
            use_item_hand: Hand::Main,
            is_crouching: false,
            is_fall_flying: false,
            is_passenger: false,
            is_using_item: false,
            right_hand_held: false,
            left_hand_held: false,
            elytra_rot_x: 0.0,
            elytra_rot_y: 0.0,
            elytra_rot_z: 0.0,
            undead: false,
        }
    }
}

impl Humanoid {
    /// The spear the arm uses (`getUseItemStackForArm`): its own hand's, or for the undead the
    /// main hand's.
    pub fn kinetic_for(&self, arm: Arm) -> Option<Kinetic> {
        let arm = if self.undead { self.main_arm } else { arm };
        match arm {
            Arm::Right => self.right_hand_kinetic,
            Arm::Left => self.left_hand_kinetic,
        }
    }
}

/// `SheepRenderState`: how far into eating grass its head is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sheep {
    pub head_eat_position_scale: f32,
    /// Radians.
    pub head_eat_angle_scale: f32,
}

/// `TurtleRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Turtle {
    /// Walking on land rather than swimming.
    pub is_on_land: bool,
    /// Digging its nest: the front legs paddle faster and wider.
    pub is_laying_egg: bool,
    /// Carrying eggs, shown as a belly.
    pub has_egg: bool,
}

/// `PolarBearRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PolarBear {
    /// How far up on its hind legs it's reared, 0 to 1.
    pub stand_scale: f32,
}

/// `PandaRenderState`: its moods and what it's doing, each eased in by an amount from 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Panda {
    pub is_unhappy: bool,
    pub is_sneezing: bool,
    /// Ticks into the sneeze.
    pub sneeze_time: i32,
    pub is_eating: bool,
    pub is_scared: bool,
    pub sit_amount: f32,
    pub lie_on_back_amount: f32,
    pub roll_amount: f32,
}

/// `GoatRenderState`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Goat {
    pub has_left_horn: bool,
    pub has_right_horn: bool,
    /// The head's pitch while it rams (radians), 0 when it isn't.
    pub ramming_x_head_rot: f32,
}

impl Default for Goat {
    /// As the game makes one: both horns.
    fn default() -> Self {
        Goat {
            has_left_horn: true,
            has_right_horn: true,
            ramming_x_head_rot: 0.0,
        }
    }
}

/// The undead's: zombies (and their villagers, drowned, giants, husks), zombified piglins.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Zombie {
    /// Arms raised, reaching for a target.
    pub is_aggressive: bool,
}

/// `SkeletonRenderState` (and the bogged's).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Skeleton {
    pub is_aggressive: bool,
    pub is_holding_bow: bool,
    /// A bogged's mushrooms cut off.
    pub is_sheared: bool,
}

/// `EndermanRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Enderman {
    /// Holding a block (which block doesn't matter to the pose).
    pub carrying: bool,
    /// Staring, mouth open.
    pub is_creepy: bool,
}

/// `PiglinArmPose`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PiglinArmPose {
    AttackingWithMeleeWeapon,
    CrossbowHold,
    CrossbowCharge,
    AdmiringItem,
    Dancing,
    #[default]
    Default,
}

/// `PiglinRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Piglin {
    pub arm_pose: PiglinArmPose,
    /// The game's own field (`maxCrossbowChageDuration`), apart from the humanoid one.
    pub max_crossbow_charge_duration: f32,
}

/// `ArmorStandRenderState`: each limb's pose (x, y, z in degrees), as set by commands or books.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArmorStand {
    /// The stand's own turn, which its base plate counters.
    pub y_rot: f32,
    pub show_arms: bool,
    pub show_base_plate: bool,
    pub head: [f32; 3],
    pub body: [f32; 3],
    pub left_arm: [f32; 3],
    pub right_arm: [f32; 3],
    pub left_leg: [f32; 3],
    pub right_leg: [f32; 3],
}

impl Default for ArmorStand {
    /// As the game makes one (`ArmorStand.DEFAULT_*_POSE`).
    fn default() -> Self {
        ArmorStand {
            y_rot: 0.0,
            show_arms: false,
            show_base_plate: true,
            head: [0.0, 0.0, 0.0],
            body: [0.0, 0.0, 0.0],
            left_arm: [-10.0, 0.0, -10.0],
            right_arm: [-15.0, 0.0, 10.0],
            left_leg: [-1.0, 0.0, -1.0],
            right_leg: [1.0, 0.0, 1.0],
        }
    }
}

/// `AvatarRenderState`: a player (or mannequin).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Avatar {
    /// Only the head is drawn.
    pub is_spectator: bool,
    /// The skin's outer layers, as chosen in Skin Customization.
    pub show_hat: bool,
    pub show_jacket: bool,
    pub show_left_pants: bool,
    pub show_right_pants: bool,
    pub show_left_sleeve: bool,
    pub show_right_sleeve: bool,
    /// The cape's swing (degrees), from the player's motion.
    pub cape_flap: f32,
    pub cape_lean: f32,
    pub cape_lean2: f32,
}

impl Default for Avatar {
    fn default() -> Self {
        Avatar {
            is_spectator: false,
            show_hat: true,
            show_jacket: true,
            show_left_pants: true,
            show_right_pants: true,
            show_left_sleeve: true,
            show_right_sleeve: true,
            cape_flap: 0.0,
            cape_lean: 0.0,
            cape_lean2: 0.0,
        }
    }
}

// The keyframed families': each animation state as the tick it started on, `None` while it's
// stopped (`AnimationState`).

/// `WardenRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Warden {
    /// How hard the tendrils quiver, 0 to 1 (as it hears something).
    pub tendril_animation: f32,
    pub attack: Option<i32>,
    pub sonic_boom: Option<i32>,
    pub digging: Option<i32>,
    pub emerge: Option<i32>,
    pub roar: Option<i32>,
    pub sniff: Option<i32>,
}

/// `CamelRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Camel {
    pub is_ridden: bool,
    /// Ticks left recovering from a dash (its head raised).
    pub jump_cooldown: f32,
    pub sit: Option<i32>,
    pub sit_pose: Option<i32>,
    pub sit_up: Option<i32>,
    pub idle: Option<i32>,
    pub dash: Option<i32>,
}

/// `SnifferRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sniffer {
    pub is_searching: bool,
    pub digging: Option<i32>,
    pub sniffing: Option<i32>,
    pub rising: Option<i32>,
    pub feeling_happy: Option<i32>,
    pub scenting: Option<i32>,
}

/// `FrogRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frog {
    pub is_swimming: bool,
    pub jump: Option<i32>,
    pub croak: Option<i32>,
    pub tongue: Option<i32>,
    pub swim_idle: Option<i32>,
}

/// `ArmadilloRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Armadillo {
    pub is_hiding_in_shell: bool,
    pub roll_out: Option<i32>,
    pub roll_up: Option<i32>,
    pub peek: Option<i32>,
}

/// `BreezeRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Breeze {
    pub idle: Option<i32>,
    pub shoot: Option<i32>,
    pub slide: Option<i32>,
    pub slide_back: Option<i32>,
    pub inhale: Option<i32>,
    pub long_jump: Option<i32>,
}

/// `CreakingRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Creaking {
    /// Unwatched, so free to move.
    pub can_move: bool,
    pub attack: Option<i32>,
    pub invulnerability: Option<i32>,
    pub death: Option<i32>,
}

/// `BatRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bat {
    pub is_resting: bool,
    pub fly: Option<i32>,
    pub rest: Option<i32>,
}

/// `CopperGolemRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CopperGolem {
    /// Carrying something in either hand.
    pub holding: bool,
    pub idle: Option<i32>,
    pub get_item: Option<i32>,
    pub get_no_item: Option<i32>,
    pub drop_item: Option<i32>,
    pub drop_no_item: Option<i32>,
}

/// `NautilusRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Nautilus {
    pub has_body_armor: bool,
}

/// `EquineRenderState` (and the donkey's): horses, donkeys, mules.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Equine {
    pub is_ridden: bool,
    /// Swishing its tail (a few ticks at a time, at random).
    pub animate_tail: bool,
    /// How far into grazing, rearing and being fed, 0 to 1.
    pub eat_animation: f32,
    pub stand_animation: f32,
    pub feeding_animation: f32,
    /// A donkey's or mule's chests.
    pub has_chest: bool,
}

/// `FelineRenderState`: cats and ocelots.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Feline {
    pub is_crouching: bool,
    pub is_sprinting: bool,
    pub is_sitting: bool,
    /// How far lain down beside a sleeping player, body and tail.
    pub lie_down_amount: f32,
    pub lie_down_amount_tail: f32,
    /// How far into its relaxed head tilt.
    pub relax_state_one_amount: f32,
}

/// `ChickenRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Chicken {
    pub flap: f32,
    pub flap_speed: f32,
}

/// `RabbitRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rabbit {
    /// How far through a hop, 0 to 1.
    pub jump_completion: f32,
}

/// `LlamaRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Llama {
    pub has_chest: bool,
}

/// `WolfRenderState`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wolf {
    pub is_angry: bool,
    pub is_sitting: bool,
    /// The tail's raise (radians): lower as it's hurt, unless tamed... as the game works it out.
    pub tail_angle: f32,
    /// The begging head tilt (radians).
    pub head_roll_angle: f32,
    /// How far through shaking itself dry.
    pub shake_anim: f32,
}

impl Default for Wolf {
    fn default() -> Self {
        Wolf {
            is_angry: false,
            is_sitting: false,
            tail_angle: (std::f64::consts::PI / 5.0) as f32,
            head_roll_angle: 0.0,
            shake_anim: 0.0,
        }
    }
}

impl Wolf {
    /// `getBodyRollAngle`: how far a part `offset` behind the head sways in the shake.
    pub fn body_roll_angle(&self, offset: f32) -> f32 {
        let mut t = (self.shake_anim + offset) / 1.8;
        // Clamped by hand, as the game does it.
        #[allow(clippy::manual_clamp)]
        if t < 0.0 {
            t = 0.0;
        } else if t > 1.0 {
            t = 1.0;
        }
        let pi = std::f64::consts::PI as f32;
        n3dsr_core::mth::sin((t * pi) as f64)
            * n3dsr_core::mth::sin((t * pi * 11.0) as f64)
            * 0.15
            * pi
    }
}

/// `HoglinRenderState` (and the zoglin's).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hoglin {
    /// Ticks left of its attack's head toss (10 to 0).
    pub attack_animation_remaining_ticks: i32,
}

/// `DolphinRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Dolphin {
    pub is_moving: bool,
}

/// `BoatRenderState`: each paddle's rowing time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Boat {
    pub rowing_time_left: f32,
    pub rowing_time_right: f32,
}

/// `ArrowRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Arrow {
    /// How hard it's quivering where it struck, in ticks left.
    pub shake: f32,
}

/// `SlimeRenderState` (and the magma cube's).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Slime {
    pub squish: f32,
}

/// `SquidRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Squid {
    /// Radians.
    pub tentacle_angle: f32,
}

/// `EndCrystalRenderState`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndCrystal {
    /// Its bedrock base (not under the dragon fight's pillars' crystals placed by players).
    pub shows_bottom: bool,
}

impl Default for EndCrystal {
    fn default() -> Self {
        EndCrystal { shows_bottom: true }
    }
}

/// `PhantomRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Phantom {
    pub flap_time: f32,
}

/// `AllayRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Allay {
    pub is_dancing: bool,
    pub is_spinning: bool,
    pub spinning_progress: f32,
    /// How far its arms are out to hold something, 0 to 1.
    pub holding_animation_progress: f32,
}

/// `AxolotlRenderState`: how much it's doing each thing, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axolotl {
    pub playing_dead_factor: f32,
    pub moving_factor: f32,
    pub in_water_factor: f32,
    pub on_ground_factor: f32,
}

impl Default for Axolotl {
    fn default() -> Self {
        Axolotl {
            playing_dead_factor: 0.0,
            moving_factor: 0.0,
            in_water_factor: 1.0,
            on_ground_factor: 0.0,
        }
    }
}

/// `BeeRenderState`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bee {
    pub roll_amount: f32,
    pub has_stinger: bool,
    pub is_on_ground: bool,
    pub is_angry: bool,
}

impl Default for Bee {
    fn default() -> Self {
        Bee {
            roll_amount: 0.0,
            has_stinger: true,
            is_on_ground: false,
            is_angry: false,
        }
    }
}

/// `EvokerFangsRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EvokerFangs {
    /// How far through its bite, 0 to 1.
    pub bite_progress: f32,
}

/// `GuardianRenderState`. Positions in doubles, in the world; the look direction and what it
/// looks at are none until it has a target.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Guardian {
    pub spikes_animation: f32,
    pub tail_animation: f32,
    pub eye_position: [f64; 3],
    pub look_direction: Option<[f64; 3]>,
    pub look_at_position: Option<[f64; 3]>,
}

/// `HappyGhastRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HappyGhast {
    /// Wearing a harness (body item).
    pub has_body_item: bool,
    pub is_ridden: bool,
}

/// `IronGolemRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct IronGolem {
    pub attack_ticks_remaining: f32,
    pub offer_flower_tick: i32,
}

/// `VillagerRenderState` (and the wandering trader's).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Villager {
    pub is_unhappy: bool,
}

/// `WitchRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Witch {
    /// Decides how fast its nose twitches.
    pub entity_id: i32,
    pub is_holding_item: bool,
}

/// `ShulkerRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shulker {
    /// How far open, 0 to 1 (and past, while it peeks wide).
    pub peek_amount: f32,
    pub y_head_rot: f32,
    pub y_body_rot: f32,
}

/// `VexRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vex {
    pub is_charging: bool,
    pub right_hand_held: bool,
    pub left_hand_held: bool,
}

/// `ParrotModel.Pose`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ParrotPose {
    #[default]
    Flying,
    Standing,
    Sitting,
    Party,
    OnShoulder,
}

/// `ParrotRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Parrot {
    pub flap_angle: f32,
    pub pose: ParrotPose,
}

/// `WitherRenderState`: where its two side heads look (degrees), by head.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Wither {
    pub x_head_rots: [f32; 2],
    pub y_head_rots: [f32; 2],
}

/// `DragonFlightHistory`: the last 64 frames' height and turn, in a ring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightHistory {
    samples: [(f64, f32); 64],
    head: i32,
}

impl Default for FlightHistory {
    fn default() -> Self {
        FlightHistory {
            samples: [(0.0, 0.0); 64],
            head: -1,
        }
    }
}

impl FlightHistory {
    /// `record(y, yRot)`: the first fills the ring with itself.
    pub fn record(&mut self, y: f64, y_rot: f32) {
        if self.head < 0 {
            self.samples = [(y, y_rot); 64];
        }
        self.head += 1;
        if self.head == 64 {
            self.head = 0;
        }
        self.samples[self.head as usize] = (y, y_rot);
    }

    pub fn get(&self, i: i32) -> (f64, f32) {
        self.samples[((self.head - i) & 63) as usize]
    }

    /// `get(i, partialTicks)`: between frame `i + 1` and `i`.
    pub fn between(&self, i: i32, partial_ticks: f32) -> (f64, f32) {
        let (y, y_rot) = self.get(i);
        let (y2, y_rot2) = self.get(i + 1);
        // `Mth.lerp(double, double, double)` with the float widened, and `Mth.rotLerp`.
        (
            y2 + partial_ticks as f64 * (y - y2),
            n3dsr_core::mth::rot_lerp(partial_ticks, y_rot2, y_rot),
        )
    }
}

/// `AbstractIllager.IllagerArmPose`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IllagerArmPose {
    Crossed,
    Attacking,
    Spellcasting,
    BowAndArrow,
    CrossbowHold,
    CrossbowCharge,
    Celebrating,
    #[default]
    Neutral,
}

/// `IllagerRenderState`. The illager's own `mainArm`, `maxCrossbowChargeDuration` and
/// `ticksUsingItem` hide the humanoid's of the same names: its model reads these, and the base
/// state's `mainArm` (in `Humanoid`) only for which hand's item counts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Illager {
    pub is_riding: bool,
    pub main_arm: Arm,
    pub arm_pose: IllagerArmPose,
    pub max_crossbow_charge_duration: i32,
    pub ticks_using_item: f32,
    pub attack_anim: f32,
}

/// `RavagerRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ravager {
    pub stunned_ticks_remaining: f32,
    pub attack_ticks_remaining: f32,
    pub roar_animation: f32,
}

/// `StriderRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Strider {
    pub is_ridden: bool,
}

/// `FoxRenderState`, and the model's running counter.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fox {
    pub head_roll_angle: f32,
    pub crouch_amount: f32,
    pub is_crouching: bool,
    pub is_sleeping: bool,
    pub is_sitting: bool,
    pub is_faceplanted: bool,
    /// The model's own `legMotionPos` as it stood before this frame: the faceplant adds 0.67 to
    /// it each frame it's drawn (so the caller keeps it, and adds 0.67 after a faceplanted frame).
    pub leg_motion_pos: f32,
}

/// `EnderDragonRenderState`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EnderDragon {
    pub flap_time: f32,
    pub is_landing_or_taking_off: bool,
    pub is_sitting: bool,
    pub distance_to_egg: f64,
    pub partial_ticks: f32,
    pub flight_history: FlightHistory,
}

/// One entity's render state: what every living entity has, what humanoids have, and its own
/// kind's.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    pub living: Living,
    pub humanoid: Humanoid,
    pub kind: Kind,
}

// The dragon's 64-sample flight history makes one variant large; a `Kind` is made once per entity
// per frame, never stored in bulk.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Kind {
    #[default]
    Plain,
    Sheep(Sheep),
    Turtle(Turtle),
    PolarBear(PolarBear),
    Panda(Panda),
    Goat(Goat),
    Zombie(Zombie),
    Skeleton(Skeleton),
    Enderman(Enderman),
    Piglin(Piglin),
    ArmorStand(ArmorStand),
    Avatar(Avatar),
    Warden(Warden),
    Camel(Camel),
    Sniffer(Sniffer),
    Frog(Frog),
    Armadillo(Armadillo),
    Breeze(Breeze),
    Creaking(Creaking),
    Bat(Bat),
    CopperGolem(CopperGolem),
    Nautilus(Nautilus),
    Equine(Equine),
    Feline(Feline),
    Chicken(Chicken),
    Rabbit(Rabbit),
    Llama(Llama),
    Wolf(Wolf),
    Hoglin(Hoglin),
    Dolphin(Dolphin),
    Boat(Boat),
    Arrow(Arrow),
    Slime(Slime),
    Squid(Squid),
    EndCrystal(EndCrystal),
    Phantom(Phantom),
    Allay(Allay),
    Axolotl(Axolotl),
    Bee(Bee),
    EvokerFangs(EvokerFangs),
    Guardian(Guardian),
    HappyGhast(HappyGhast),
    IronGolem(IronGolem),
    Villager(Villager),
    Witch(Witch),
    Shulker(Shulker),
    Vex(Vex),
    Parrot(Parrot),
    Wither(Wither),
    Illager(Illager),
    Ravager(Ravager),
    Strider(Strider),
    Fox(Fox),
    EnderDragon(EnderDragon),
}

/// The kind's own fields, or its defaults if the state is of another kind (as for a layer drawn
/// with another entity's state).
macro_rules! kind_of {
    ($($name:ident: $variant:ident => $ty:ty),* $(,)?) => {
        impl Kind {
            $(pub fn $name(&self) -> $ty {
                match self {
                    Kind::$variant(kind) => *kind,
                    _ => Default::default(),
                }
            })*
        }
    };
}

kind_of! {
    sheep: Sheep => Sheep,
    turtle: Turtle => Turtle,
    polar_bear: PolarBear => PolarBear,
    panda: Panda => Panda,
    goat: Goat => Goat,
    zombie: Zombie => Zombie,
    skeleton: Skeleton => Skeleton,
    enderman: Enderman => Enderman,
    piglin: Piglin => Piglin,
    armor_stand: ArmorStand => ArmorStand,
    avatar: Avatar => Avatar,
    warden: Warden => Warden,
    camel: Camel => Camel,
    sniffer: Sniffer => Sniffer,
    frog: Frog => Frog,
    armadillo: Armadillo => Armadillo,
    breeze: Breeze => Breeze,
    creaking: Creaking => Creaking,
    bat: Bat => Bat,
    copper_golem: CopperGolem => CopperGolem,
    nautilus: Nautilus => Nautilus,
    equine: Equine => Equine,
    feline: Feline => Feline,
    chicken: Chicken => Chicken,
    rabbit: Rabbit => Rabbit,
    llama: Llama => Llama,
    wolf: Wolf => Wolf,
    hoglin: Hoglin => Hoglin,
    dolphin: Dolphin => Dolphin,
    boat: Boat => Boat,
    arrow: Arrow => Arrow,
    slime: Slime => Slime,
    squid: Squid => Squid,
    end_crystal: EndCrystal => EndCrystal,
    phantom: Phantom => Phantom,
    allay: Allay => Allay,
    axolotl: Axolotl => Axolotl,
    bee: Bee => Bee,
    evoker_fangs: EvokerFangs => EvokerFangs,
    guardian: Guardian => Guardian,
    happy_ghast: HappyGhast => HappyGhast,
    iron_golem: IronGolem => IronGolem,
    villager: Villager => Villager,
    witch: Witch => Witch,
    shulker: Shulker => Shulker,
    vex: Vex => Vex,
    parrot: Parrot => Parrot,
    wither: Wither => Wither,
    illager: Illager => Illager,
    ravager: Ravager => Ravager,
    strider: Strider => Strider,
    fox: Fox => Fox,
    ender_dragon: EnderDragon => EnderDragon,
}
