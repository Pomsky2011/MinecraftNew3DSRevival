//! What a model's code reads of its entity: the game's render state (`EntityRenderState` and its
//! kinds), with only the fields some model reads. Angles in degrees, as the game keeps them.

/// `LivingEntityRenderState` (with `EntityRenderState` under it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Living {
    /// The head's pitch, and its yaw relative to the body.
    pub x_rot: f32,
    pub y_rot: f32,
    /// How far the legs have walked, and how fast they're walking now (0 standing, about 1 at
    /// full speed): `WalkAnimationState`'s position and speed.
    pub walk_animation_pos: f32,
    pub walk_animation_speed: f32,
    /// 1 for adults, less for babies.
    pub age_scale: f32,
}

impl Default for Living {
    /// As the game makes one.
    fn default() -> Self {
        Living {
            x_rot: 0.0,
            y_rot: 0.0,
            walk_animation_pos: 0.0,
            walk_animation_speed: 0.0,
            age_scale: 1.0,
        }
    }
}

/// `SheepRenderState`: how far into eating grass its head is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sheep {
    pub head_eat_position_scale: f32,
    /// Radians, unlike the other angles.
    pub head_eat_angle_scale: f32,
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
}
