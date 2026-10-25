//! Four-legged walkers (`QuadrupedModel`): the head follows the look, and the legs swing in
//! diagonal pairs as the entity walks. Sheep, turtles, polar bears, pandas and goats build on it.
//!
//! The arithmetic keeps the game's: `float` throughout, each product in its order, angles
//! widened to `double` only where `Mth.sin`/`cos` take them. `pose_vanilla.rs` checks it bit for
//! bit.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth;

use crate::state::{Goat as GoatState, Living, Panda, PolarBear, Sheep, Turtle as TurtleState};
use crate::{PartPose, child};

/// `(float) Math.PI`.
const PI: f32 = std::f64::consts::PI as f32;
/// Degrees to radians as the game converts, `(float) (Math.PI / 180.0)`.
const DEGREES: f32 = (std::f64::consts::PI / 180.0) as f32;
/// `(float) (Math.PI / 2)` and `(float) (Math.PI / 4)`.
const QUARTER_TURN: f32 = std::f64::consts::FRAC_PI_2 as f32;
const EIGHTH_TURN: f32 = std::f64::consts::FRAC_PI_4 as f32;

fn sin(x: f32) -> f32 {
    mth::sin(x as f64)
}

fn cos(x: f32) -> f32 {
    mth::cos(x as f64)
}

/// The parts a quadruped moves, by index in its layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Quadruped {
    head: usize,
    body: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
}

impl Quadruped {
    pub(super) fn find(layer: &Layer) -> Option<Quadruped> {
        Some(Quadruped {
            head: child(layer, 0, "head")?,
            body: child(layer, 0, "body")?,
            right_hind_leg: child(layer, 0, "right_hind_leg")?,
            left_hind_leg: child(layer, 0, "left_hind_leg")?,
            right_front_leg: child(layer, 0, "right_front_leg")?,
            left_front_leg: child(layer, 0, "left_front_leg")?,
        })
    }

    pub(super) fn setup(&self, living: &Living, poses: &mut [PartPose]) {
        poses[self.head].rotation[0] = living.x_rot * DEGREES;
        poses[self.head].rotation[1] = living.y_rot * DEGREES;
        // Each leg swings 1.4 rad either way at full speed, a pair's legs a half-turn apart.
        let walked = living.walk_animation_pos * 0.6662;
        let speed = living.walk_animation_speed;
        let swing = |phase: f32| cos(phase) * 1.4 * speed;
        poses[self.right_hind_leg].rotation[0] = swing(walked);
        poses[self.left_hind_leg].rotation[0] = swing(walked + PI);
        poses[self.right_front_leg].rotation[0] = swing(walked + PI);
        poses[self.left_front_leg].rotation[0] = swing(walked);
    }

    /// A sheep's head drops as it eats (9 pixels at most, less for lambs), and tips down, in
    /// place of the look's pitch.
    pub(super) fn sheep(&self, living: &Living, sheep: &Sheep, poses: &mut [PartPose]) {
        self.setup(living, poses);
        let head = &mut poses[self.head];
        head.position[1] += sheep.head_eat_position_scale * 9.0 * living.age_scale;
        head.rotation[0] = sheep.head_eat_angle_scale;
    }

    /// A polar bear rears up on its hind legs: the body tips back, the front legs rise and
    /// reach, the head rises (by its own amount for cubs, whose head is drawn larger).
    pub(super) fn polar_bear(&self, living: &Living, bear: &PolarBear, poses: &mut [PartPose]) {
        self.setup(living, poses);
        let up = bear.stand_scale * bear.stand_scale;
        let age = living.age_scale;
        let cub = if living.is_baby { 0.44444445 } else { 1.0 };

        let body = &mut poses[self.body];
        body.rotation[0] -= up * PI * 0.35;
        body.position[1] += up * age * 2.0;

        let right = &mut poses[self.right_front_leg];
        right.position[1] -= up * age * 20.0;
        right.position[2] += up * age * 4.0;
        right.rotation[0] -= up * PI * 0.45;
        let [_, y, z] = right.position;
        let left = &mut poses[self.left_front_leg];
        left.position[1] = y;
        left.position[2] = z;
        left.rotation[0] -= up * PI * 0.45;

        let head = &mut poses[self.head];
        head.position[1] -= up * cub * 24.0;
        head.position[2] += up * cub * 13.0;
        head.rotation[0] += up * PI * 0.15;
    }

    /// A panda's moods and pastimes, each overriding what came before it: the unhappy head
    /// shake, the sneeze, sitting (and eating or cowering while it sits), lying on its back,
    /// rolling.
    pub(super) fn panda(&self, living: &Living, panda: &Panda, poses: &mut [PartPose]) {
        self.setup(living, poses);
        let age = living.age_in_ticks;
        let legs = [
            self.right_hind_leg,
            self.left_hind_leg,
            self.right_front_leg,
            self.left_front_leg,
        ];
        let [right_hind, left_hind, right_front, left_front] = legs;

        if panda.is_unhappy {
            poses[self.head].rotation[1] = 0.35 * sin(0.6 * age);
            poses[self.head].rotation[2] = 0.35 * sin(0.6 * age);
            poses[right_front].rotation[0] = -0.75 * sin(0.3 * age);
            poses[left_front].rotation[0] = 0.75 * sin(0.3 * age);
        } else {
            poses[self.head].rotation[2] = 0.0;
        }

        if panda.is_sneezing {
            let time = panda.sneeze_time;
            if time < 15 {
                // Down over 14 ticks...
                poses[self.head].rotation[0] = -EIGHTH_TURN * time as f32 / 14.0;
            } else if time < 20 {
                // ...then back up over 5. The game divides in integers here, so its head stays
                // down instead; fixed (PARITY.md).
                let back = (time - 15) as f32 / 5.0;
                poses[self.head].rotation[0] = -EIGHTH_TURN + EIGHTH_TURN * back;
            }
        }

        if panda.sit_amount > 0.0 {
            let sit = panda.sit_amount;
            let body = &mut poses[self.body].rotation[0];
            *body = mth::rot_lerp_rad(sit, *body, 1.7407963);
            let head = &mut poses[self.head].rotation[0];
            *head = mth::rot_lerp_rad(sit, *head, QUARTER_TURN);
            poses[right_front].rotation[2] = -0.27079642;
            poses[left_front].rotation[2] = 0.27079642;
            poses[right_hind].rotation[2] = 0.5707964;
            poses[left_hind].rotation[2] = -0.5707964;
            if panda.is_eating {
                poses[self.head].rotation[0] = QUARTER_TURN + 0.2 * sin(age * 0.6);
                poses[right_front].rotation[0] = -0.4 - 0.2 * sin(age * 0.6);
                poses[left_front].rotation[0] = -0.4 - 0.2 * sin(age * 0.6);
            }
            if panda.is_scared {
                poses[self.head].rotation[0] = 2.1707964;
                poses[right_front].rotation[0] = -0.9;
                poses[left_front].rotation[0] = -0.9;
            }
        } else {
            for leg in legs {
                poses[leg].rotation[2] = 0.0;
            }
        }

        if panda.lie_on_back_amount > 0.0 {
            poses[right_hind].rotation[0] = -0.6 * sin(age * 0.15);
            poses[left_hind].rotation[0] = 0.6 * sin(age * 0.15);
            poses[right_front].rotation[0] = 0.3 * sin(age * 0.25);
            poses[left_front].rotation[0] = -0.3 * sin(age * 0.25);
            let head = &mut poses[self.head].rotation[0];
            *head = mth::rot_lerp_rad(panda.lie_on_back_amount, *head, QUARTER_TURN);
        }

        if panda.roll_amount > 0.0 {
            let head = &mut poses[self.head].rotation[0];
            *head = mth::rot_lerp_rad(panda.roll_amount, *head, 2.0561945);
            poses[right_hind].rotation[0] = -0.5 * sin(age * 0.5);
            poses[left_hind].rotation[0] = 0.5 * sin(age * 0.5);
            poses[right_front].rotation[0] = 0.5 * sin(age * 0.5);
            poses[left_front].rotation[0] = -0.5 * sin(age * 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use n3dsr_assets::entitymodel::EntityModels;

    use super::*;
    use crate::model::Model;
    use crate::state::{Kind, State};

    #[test]
    fn a_sneezing_panda_lifts_its_head_back_up() {
        fn part(path: &str) -> String {
            format!("part {path} 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n")
        }
        let mut text = String::from("layer minecraft:panda#main\n") + &part("-");
        for name in [
            "head",
            "body",
            "right_hind_leg",
            "left_hind_leg",
            "right_front_leg",
            "left_front_leg",
        ] {
            text += &part(&format!("/{name}"));
        }
        let models = EntityModels::parse(&text).unwrap();
        let layer = &models.layers[0];
        let model = Model::for_layer(layer).unwrap();
        let pitch = |time| {
            let state = State {
                kind: Kind::Panda(Panda {
                    is_sneezing: true,
                    sneeze_time: time,
                    ..Default::default()
                }),
                ..Default::default()
            };
            model.pose(layer, &state)[1].rotation[0]
        };
        let pitches: Vec<f32> = (14..20).map(pitch).collect();
        // All the way down at tick 14, still at 15, then up a fifth each tick.
        assert_eq!(pitches[..2], [-EIGHTH_TURN; 2]);
        assert!(pitches[1..].windows(2).all(|w| w[1] > w[0]), "{pitches:?}");
    }
}

/// A turtle: a quadruped whose legs paddle sideways on land and row in water, and which shows
/// its eggs.
#[derive(Debug, Clone, PartialEq)]
pub struct Turtle {
    legs: Quadruped,
    egg_belly: usize,
}

impl Turtle {
    pub(super) fn find(layer: &Layer) -> Option<Turtle> {
        Some(Turtle {
            legs: Quadruped::find(layer)?,
            egg_belly: child(layer, 0, "egg_belly")?,
        })
    }

    pub(super) fn setup(&self, living: &Living, turtle: &TurtleState, poses: &mut [PartPose]) {
        let q = &self.legs;
        q.setup(living, poses);
        let walked = living.walk_animation_pos;
        let speed = living.walk_animation_speed;
        if turtle.is_on_land {
            // Sideways strokes (about y); digging a nest, the front legs go four times as fast
            // and twice as wide.
            let (fast, wide) = if turtle.is_laying_egg {
                (4.0, 2.0)
            } else {
                (1.0, 1.0)
            };
            let stroke = walked * 5.0;
            let front = cos(fast * stroke);
            let hind = cos(stroke);
            poses[q.right_front_leg].rotation[1] = -front * 8.0 * speed * wide;
            poses[q.left_front_leg].rotation[1] = front * 8.0 * speed * wide;
            poses[q.right_hind_leg].rotation[1] = -hind * 3.0 * speed;
            poses[q.left_hind_leg].rotation[1] = hind * 3.0 * speed;
        } else {
            // Swimming: the hind legs kick, the front flippers sweep, slower than walking.
            let reach = 0.5 * speed;
            let row = cos(walked * 0.6662 * 0.6) * reach;
            poses[q.right_hind_leg].rotation[0] = row;
            poses[q.left_hind_leg].rotation[0] = -row;
            poses[q.right_front_leg].rotation[2] = -row;
            poses[q.left_front_leg].rotation[2] = row;
        }
        poses[self.egg_belly].visible = turtle.has_egg;
        if turtle.has_egg {
            // The belly would poke through the ground: the whole turtle rides a pixel higher.
            poses[0].position[1] -= 1.0;
        }
    }
}

/// A goat: a quadruped with horns it can lose, which lowers its head to ram.
#[derive(Debug, Clone, PartialEq)]
pub struct Goat {
    legs: Quadruped,
    left_horn: usize,
    right_horn: usize,
}

impl Goat {
    pub(super) fn find(layer: &Layer) -> Option<Goat> {
        let legs = Quadruped::find(layer)?;
        Some(Goat {
            left_horn: child(layer, legs.head, "left_horn")?,
            right_horn: child(layer, legs.head, "right_horn")?,
            legs,
        })
    }

    pub(super) fn setup(&self, living: &Living, goat: &GoatState, poses: &mut [PartPose]) {
        self.legs.setup(living, poses);
        poses[self.left_horn].visible = goat.has_left_horn;
        poses[self.right_horn].visible = goat.has_right_horn;
        if goat.ramming_x_head_rot != 0.0 {
            poses[self.legs.head].rotation[0] = goat.ramming_x_head_rot;
        }
    }
}
