//! Four-legged walkers (`QuadrupedModel`): the head follows the look, and the legs swing in
//! diagonal pairs as the entity walks. Sheep add their grazing.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth;

use crate::state::{Living, Sheep};
use crate::{PartPose, find};

/// Degrees to radians as the game converts, `(float) (Math.PI / 180.0)`.
const DEGREES: f32 = (std::f64::consts::PI / 180.0) as f32;
/// `(float) Math.PI`, the half-turn between a pair of legs.
const HALF_TURN: f32 = std::f64::consts::PI as f32;

/// The parts a quadruped moves, by index in its layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Quadruped {
    head: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
}

impl Quadruped {
    pub(super) fn find(layer: &Layer) -> Option<Quadruped> {
        Some(Quadruped {
            head: find(layer, "head")?,
            right_hind_leg: find(layer, "right_hind_leg")?,
            left_hind_leg: find(layer, "left_hind_leg")?,
            right_front_leg: find(layer, "right_front_leg")?,
            left_front_leg: find(layer, "left_front_leg")?,
        })
    }

    pub(super) fn setup(&self, living: &Living, poses: &mut [PartPose]) {
        poses[self.head].rotation[0] = living.x_rot * DEGREES;
        poses[self.head].rotation[1] = living.y_rot * DEGREES;
        // Each leg swings 1.4 rad either way at full speed, a pair's legs a half-turn apart. The
        // phase is a float, widened for `Mth.cos`.
        let walked = living.walk_animation_pos * 0.6662;
        let speed = living.walk_animation_speed;
        let swing = |phase: f32| mth::cos(phase as f64) * 1.4 * speed;
        poses[self.right_hind_leg].rotation[0] = swing(walked);
        poses[self.left_hind_leg].rotation[0] = swing(walked + HALF_TURN);
        poses[self.right_front_leg].rotation[0] = swing(walked + HALF_TURN);
        poses[self.left_front_leg].rotation[0] = swing(walked);
    }

    /// A sheep's head drops as it eats (9 pixels at most, less for lambs), and tips down, in
    /// place of the look's pitch.
    pub(super) fn setup_sheep(&self, living: &Living, sheep: &Sheep, poses: &mut [PartPose]) {
        self.setup(living, poses);
        let head = &mut poses[self.head];
        head.position[1] += sheep.head_eat_position_scale * 9.0 * living.age_scale;
        head.rotation[0] = sheep.head_eat_angle_scale;
    }
}
