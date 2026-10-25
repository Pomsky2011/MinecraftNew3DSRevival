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
    pub is_baby: bool,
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
            is_baby: false,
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

/// One entity's render state: what every living entity has, and its own kind's.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    pub living: Living,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Kind {
    #[default]
    Plain,
    Sheep(Sheep),
    Turtle(Turtle),
    PolarBear(PolarBear),
    Panda(Panda),
    Goat(Goat),
}
