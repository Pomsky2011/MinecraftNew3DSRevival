//! More mobs with a few lines of their own: iron and snow golems, parrots, shulkers,
//! silverfish, spiders, vexes, villagers (and the wandering trader), witches, the wither.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth::triangle_wave;

use super::humanoid::{DEGREES, PI, QUARTER_TURN, cos, sin};
use crate::state::{Parrot, ParrotPose, State};
use crate::{PartPose, child};

/// `(float) (Math.PI / n)`.
fn pi_over(n: f64) -> f32 {
    (std::f64::consts::PI / n) as f32
}

/// Children `<prefix>0`.. of the root.
fn numbered(layer: &Layer, prefix: &str, count: usize) -> Option<Vec<usize>> {
    (0..count)
        .map(|i| child(layer, 0, &format!("{prefix}{i}")))
        .collect()
}

/// The two legs, and the head, that most of these share.
#[derive(Debug, Clone, PartialEq)]
pub struct Biped {
    head: usize,
    right_arm: usize,
    left_arm: usize,
    right_leg: usize,
    left_leg: usize,
}

impl Biped {
    pub(super) fn find(layer: &Layer, arms: bool) -> Option<Biped> {
        let at = |name| child(layer, 0, name);
        Some(Biped {
            head: at("head")?,
            right_arm: if arms { at("right_arm")? } else { 0 },
            left_arm: if arms { at("left_arm")? } else { 0 },
            right_leg: at("right_leg")?,
            left_leg: at("left_leg")?,
        })
    }
}

/// `IronGolemModel`: arms up as it attacks, one out offering a flower, otherwise swung with the
/// stride; the legs stiff.
pub(super) fn iron_golem(b: &Biped, s: &State, p: &mut [PartPose]) {
    let living = &s.living;
    let g = s.kind.iron_golem();
    let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
    if g.attack_ticks_remaining > 0.0 {
        p[b.right_arm].rotation[0] = -2.0 + 1.5 * triangle_wave(g.attack_ticks_remaining, 10.0);
        p[b.left_arm].rotation[0] = -2.0 + 1.5 * triangle_wave(g.attack_ticks_remaining, 10.0);
    } else if g.offer_flower_tick > 0 {
        p[b.right_arm].rotation[0] = -0.8 + 0.025 * triangle_wave(g.offer_flower_tick as f32, 70.0);
        p[b.left_arm].rotation[0] = 0.0;
    } else {
        p[b.right_arm].rotation[0] = (-0.2 + 1.5 * triangle_wave(walked, 13.0)) * speed;
        p[b.left_arm].rotation[0] = (-0.2 - 1.5 * triangle_wave(walked, 13.0)) * speed;
    }
    p[b.head].rotation[1] = living.y_rot * DEGREES;
    p[b.head].rotation[0] = living.x_rot * DEGREES;
    p[b.right_leg].rotation[0] = -1.5 * triangle_wave(walked, 13.0) * speed;
    p[b.left_leg].rotation[0] = 1.5 * triangle_wave(walked, 13.0) * speed;
    p[b.right_leg].rotation[1] = 0.0;
    p[b.left_leg].rotation[1] = 0.0;
}

/// `VillagerModel` (and the wandering trader): the look, a shake of the head when unhappy, a
/// slow walk.
pub(super) fn villager(b: &Biped, s: &State, p: &mut [PartPose]) {
    let living = &s.living;
    p[b.head].rotation[1] = living.y_rot * DEGREES;
    p[b.head].rotation[0] = living.x_rot * DEGREES;
    if s.kind.villager().is_unhappy {
        p[b.head].rotation[2] = 0.3 * sin(0.45 * living.age_in_ticks);
        p[b.head].rotation[0] = 0.4;
    } else {
        p[b.head].rotation[2] = 0.0;
    }
    let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
    p[b.right_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed * 0.5;
    p[b.left_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed * 0.5;
    p[b.right_leg].rotation[1] = 0.0;
    p[b.left_leg].rotation[1] = 0.0;
}

/// `WitchModel`: villager legs, and a twitching nose (by entity), lifted when it holds a potion.
#[derive(Debug, Clone, PartialEq)]
pub struct Witch {
    legs: Biped,
    nose: usize,
}

impl Witch {
    pub(super) fn find(layer: &Layer) -> Option<Witch> {
        let legs = Biped::find(layer, false)?;
        Some(Witch {
            nose: child(layer, legs.head, "nose")?,
            legs,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let w = s.kind.witch();
        let b = &self.legs;
        p[b.head].rotation[1] = living.y_rot * DEGREES;
        p[b.head].rotation[0] = living.x_rot * DEGREES;
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        p[b.right_leg].rotation[0] = cos(walked * 0.6662) * 1.4 * speed * 0.5;
        p[b.left_leg].rotation[0] = cos(walked * 0.6662 + PI) * 1.4 * speed * 0.5;
        let twitch = 0.01 * (w.entity_id % 10) as f32;
        p[self.nose].rotation[0] = sin(living.age_in_ticks * twitch) * 4.5 * DEGREES;
        p[self.nose].rotation[2] = cos(living.age_in_ticks * twitch) * 2.5 * DEGREES;
        if w.is_holding_item {
            p[self.nose].position = [0.0, 1.0, -1.5];
            p[self.nose].rotation[0] = -0.9;
        }
    }
}

/// `SnowGolemModel`: the look, the upper body following a quarter of it, the arms swung out
/// around that.
pub(super) fn snow_golem(
    [head, left_arm, right_arm, upper_body]: [usize; 4],
    s: &State,
    p: &mut [PartPose],
) {
    let living = &s.living;
    p[head].rotation[1] = living.y_rot * DEGREES;
    p[head].rotation[0] = living.x_rot * DEGREES;
    p[upper_body].rotation[1] = living.y_rot * DEGREES * 0.25;
    let turn = p[upper_body].rotation[1];
    let (sn, cs) = (sin(turn), cos(turn));
    p[left_arm].rotation[1] = turn;
    p[right_arm].rotation[1] = turn + PI;
    p[left_arm].position[0] = cs * 5.0;
    p[left_arm].position[2] = -sn * 5.0;
    p[right_arm].position[0] = -cs * 5.0;
    p[right_arm].position[2] = sn * 5.0;
}

/// `SpiderModel`: the look, eight legs scuttling in pairs of opposite phase.
#[derive(Debug, Clone, PartialEq)]
pub struct Spider {
    head: usize,
    /// hind, middle hind, middle front, front; right then left.
    right: [usize; 4],
    left: [usize; 4],
}

impl Spider {
    pub(super) fn find(layer: &Layer) -> Option<Spider> {
        let at = |name| child(layer, 0, name);
        Some(Spider {
            head: at("head")?,
            right: [
                at("right_hind_leg")?,
                at("right_middle_hind_leg")?,
                at("right_middle_front_leg")?,
                at("right_front_leg")?,
            ],
            left: [
                at("left_hind_leg")?,
                at("left_middle_hind_leg")?,
                at("left_middle_front_leg")?,
                at("left_front_leg")?,
            ],
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        let t = living.walk_animation_pos * 0.6662;
        let speed = living.walk_animation_speed;
        let quarter = pi_over(2.0);
        let three_quarters = (std::f64::consts::PI * 3.0 / 2.0) as f32;
        // Each leg pair sways (yaw) and lifts (roll) a quarter-turn after the last.
        let phases = [0.0, PI, quarter, three_quarters];
        for (i, &phase) in phases.iter().enumerate() {
            let sway = -(cos(t * 2.0 + phase) * 0.4) * speed;
            let lift = (sin(t + phase) * 0.4).abs() * speed;
            p[self.right[i]].rotation[1] += sway;
            p[self.left[i]].rotation[1] -= sway;
            p[self.right[i]].rotation[2] += lift;
            p[self.left[i]].rotation[2] -= lift;
        }
    }
}

/// `SilverfishModel`: the segments wriggling, the armour layers following three of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Silverfish {
    segments: Vec<usize>,
    layers: [usize; 3],
}

impl Silverfish {
    pub(super) fn find(layer: &Layer) -> Option<Silverfish> {
        let layers = numbered(layer, "layer", 3)?;
        Some(Silverfish {
            segments: numbered(layer, "segment", 7)?,
            layers: [layers[0], layers[1], layers[2]],
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let age = s.living.age_in_ticks;
        for (i, &segment) in self.segments.iter().enumerate() {
            let phase = age * 0.9 + i as f32 * 0.15 * PI;
            let off_middle = (i as i32 - 2).wrapping_abs();
            p[segment].rotation[1] = cos(phase) * PI * 0.05 * (1 + off_middle) as f32;
            p[segment].position[0] = sin(phase) * PI * 0.2 * off_middle as f32;
        }
        let seg = &self.segments;
        p[self.layers[0]].rotation[1] = p[seg[2]].rotation[1];
        p[self.layers[1]].rotation[1] = p[seg[4]].rotation[1];
        p[self.layers[1]].position[0] = p[seg[4]].position[0];
        p[self.layers[2]].rotation[1] = p[seg[1]].rotation[1];
        p[self.layers[2]].position[0] = p[seg[1]].position[0];
    }
}

/// `ShulkerModel`: the lid rising as it peeks, swaying when it's well open; the head looking
/// out of the shell.
#[derive(Debug, Clone, PartialEq)]
pub struct Shulker {
    lid: usize,
    head: usize,
}

impl Shulker {
    pub(super) fn find(layer: &Layer) -> Option<Shulker> {
        Some(Shulker {
            lid: child(layer, 0, "lid")?,
            head: child(layer, 0, "head")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let sh = s.kind.shulker();
        let open = (0.5 + sh.peek_amount) * PI;
        let g = -1.0 + sin(open);
        let mut sway = 0.0;
        if open > PI {
            sway = sin(living.age_in_ticks * 0.1) * 0.7;
        }
        p[self.lid].position = [0.0, 16.0 + sin(open) * 8.0 + sway, 0.0];
        p[self.lid].rotation[1] = if sh.peek_amount > 0.3 {
            g * g * g * g * PI * 0.125
        } else {
            0.0
        };
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = (sh.y_head_rot - 180.0 - sh.y_body_rot) * DEGREES;
    }
}

/// `VexModel`: arms and wings beating; thrust out when charging (a held item keeping its arm
/// up).
#[derive(Debug, Clone, PartialEq)]
pub struct Vex {
    body: usize,
    head: usize,
    right_arm: usize,
    left_arm: usize,
    right_wing: usize,
    left_wing: usize,
}

impl Vex {
    pub(super) fn find(layer: &Layer) -> Option<Vex> {
        let root = child(layer, 0, "root")?;
        let body = child(layer, root, "body")?;
        Some(Vex {
            head: child(layer, root, "head")?,
            right_arm: child(layer, body, "right_arm")?,
            left_arm: child(layer, body, "left_arm")?,
            right_wing: child(layer, body, "right_wing")?,
            left_wing: child(layer, body, "left_wing")?,
            body,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let v = s.kind.vex();
        let age = living.age_in_ticks;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        let beat = cos(age * 5.5 * DEGREES) * 0.1;
        let fifth = pi_over(5.0);
        p[self.right_arm].rotation[2] = fifth + beat;
        p[self.left_arm].rotation[2] = -(fifth + beat);
        if v.is_charging {
            p[self.body].rotation[0] = 0.0;
            let (right, left) = (v.right_hand_held, v.left_hand_held);
            let twelfth = pi_over(12.0);
            if !right && !left {
                p[self.right_arm].rotation = [-1.2217305, twelfth, -0.47123888 - beat];
                p[self.left_arm].rotation = [-1.2217305, -twelfth, 0.47123888 + beat];
            } else {
                let seven_sixths = (std::f64::consts::PI * 7.0 / 6.0) as f32;
                if right {
                    p[self.right_arm].rotation = [seven_sixths, twelfth, -0.47123888 - beat];
                }
                if left {
                    p[self.left_arm].rotation = [seven_sixths, -twelfth, 0.47123888 + beat];
                }
            }
        } else {
            p[self.body].rotation[0] = pi_over(20.0);
        }
        p[self.left_wing].rotation[1] = 1.0995574 + cos(age * 45.836624 * DEGREES) * DEGREES * 16.2;
        p[self.right_wing].rotation[1] = -p[self.left_wing].rotation[1];
        p[self.left_wing].rotation[0] = 0.47123888;
        p[self.left_wing].rotation[2] = -0.47123888;
        p[self.right_wing].rotation[0] = 0.47123888;
        p[self.right_wing].rotation[2] = 0.47123888;
    }
}

/// `ParrotModel`: by pose — flying, standing (walking), sitting, partying, on a shoulder — each
/// folding into the next as the game's `switch` falls through.
#[derive(Debug, Clone, PartialEq)]
pub struct ParrotParts {
    body: usize,
    tail: usize,
    left_wing: usize,
    right_wing: usize,
    head: usize,
    left_leg: usize,
    right_leg: usize,
}

impl ParrotParts {
    pub(super) fn find(layer: &Layer) -> Option<ParrotParts> {
        let at = |name| child(layer, 0, name);
        Some(ParrotParts {
            body: at("body")?,
            tail: at("tail")?,
            left_wing: at("left_wing")?,
            right_wing: at("right_wing")?,
            head: at("head")?,
            left_leg: at("left_leg")?,
            right_leg: at("right_leg")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let k: Parrot = s.kind.parrot();
        let (head, body, tail) = (self.head, self.body, self.tail);
        let (lw, rw, ll, rl) = (
            self.left_wing,
            self.right_wing,
            self.left_leg,
            self.right_leg,
        );
        // `prepare`
        match k.pose {
            ParrotPose::Flying => {
                let tilt = (std::f64::consts::PI * 2.0 / 9.0) as f32;
                p[ll].rotation[0] += tilt;
                p[rl].rotation[0] += tilt;
            }
            ParrotPose::Sitting => {
                for part in [head, tail, body, lw, rw, ll, rl] {
                    p[part].position[1] += 1.9;
                }
                p[tail].rotation[0] += pi_over(6.0);
                p[lw].rotation[2] = -0.0873;
                p[rw].rotation[2] = 0.0873;
                p[ll].rotation[0] += QUARTER_TURN;
                p[rl].rotation[0] += QUARTER_TURN;
            }
            ParrotPose::Party => {
                p[ll].rotation[2] = -pi_over(9.0);
                p[rl].rotation[2] = pi_over(9.0);
            }
            ParrotPose::Standing | ParrotPose::OnShoulder => {}
        }
        p[head].rotation[0] = living.x_rot * DEGREES;
        p[head].rotation[1] = living.y_rot * DEGREES;
        let (speed, walked) = (living.walk_animation_speed, living.walk_animation_pos);
        // Standing walks, then does what flying and the shoulder do.
        if k.pose == ParrotPose::Standing {
            p[ll].rotation[0] += cos(walked * 0.6662) * 1.4 * speed;
            p[rl].rotation[0] += cos(walked * 0.6662 + PI) * 1.4 * speed;
        }
        if matches!(
            k.pose,
            ParrotPose::Standing | ParrotPose::Flying | ParrotPose::OnShoulder
        ) {
            let flap = k.flap_angle * 0.3;
            p[head].position[1] += flap;
            p[tail].rotation[0] += cos(walked * 0.6662) * 0.3 * speed;
            p[tail].position[1] += flap;
            p[body].position[1] += flap;
            p[lw].rotation[2] = -0.0873 - k.flap_angle;
            p[lw].position[1] += flap;
            p[rw].rotation[2] = 0.0873 + k.flap_angle;
            p[rw].position[1] += flap;
            p[ll].position[1] += flap;
            p[rl].position[1] += flap;
        }
        if k.pose == ParrotPose::Party {
            let age = living.age_in_ticks;
            let (c, sn) = (cos(age), sin(age));
            p[head].position[0] += c;
            p[head].position[1] += sn;
            p[head].rotation[0] = 0.0;
            p[head].rotation[1] = 0.0;
            p[head].rotation[2] = sin(age) * 0.4;
            p[body].position[0] += c;
            p[body].position[1] += sn;
            p[lw].rotation[2] = -0.0873 - k.flap_angle;
            p[lw].position[0] += c;
            p[lw].position[1] += sn;
            p[rw].rotation[2] = 0.0873 + k.flap_angle;
            p[rw].position[0] += c;
            p[rw].position[1] += sn;
            p[tail].position[0] += c;
            p[tail].position[1] += sn;
        }
    }
}

/// `WitherBossModel`: the ribcage breathing, the tail hung from it, the side heads looking
/// where they will, the centre head where the wither does.
#[derive(Debug, Clone, PartialEq)]
pub struct Wither {
    ribcage: usize,
    tail: usize,
    center_head: usize,
    right_head: usize,
    left_head: usize,
}

impl Wither {
    pub(super) fn find(layer: &Layer) -> Option<Wither> {
        let at = |name| child(layer, 0, name);
        Some(Wither {
            ribcage: at("ribcage")?,
            tail: at("tail")?,
            center_head: at("center_head")?,
            right_head: at("right_head")?,
            left_head: at("left_head")?,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let w = s.kind.wither();
        for (head, i) in [(self.right_head, 0), (self.left_head, 1)] {
            p[head].rotation[1] = (w.y_head_rots[i] - living.body_rot) * DEGREES;
            p[head].rotation[0] = w.x_head_rots[i] * DEGREES;
        }
        let breath = cos(living.age_in_ticks * 0.1);
        p[self.ribcage].rotation[0] = (0.065 + 0.05 * breath) * PI;
        let ribs = p[self.ribcage].rotation[0];
        p[self.tail].position = [-2.0, 6.9 + cos(ribs) * 10.0, -0.5 + sin(ribs) * 10.0];
        p[self.tail].rotation[0] = (0.265 + 0.1 * breath) * PI;
        p[self.center_head].rotation[1] = living.y_rot * DEGREES;
        p[self.center_head].rotation[0] = living.x_rot * DEGREES;
    }
}

/// The parts these families move.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Mob {
    IronGolem(Biped),
    Villager(Biped),
    Witch(Witch),
    SnowGolem([usize; 4]),
    Spider(Spider),
    Silverfish(Silverfish),
    Shulker(Shulker),
    Vex(Vex),
    Parrot(ParrotParts),
    Wither(Wither),
}

impl Mob {
    pub(super) fn find(layer: &Layer, entity: &str, part: &str) -> Option<Option<Mob>> {
        Some(match (entity, part) {
            ("iron_golem", "main") => Biped::find(layer, true).map(Mob::IronGolem),
            ("villager" | "wandering_trader", "main") => {
                Biped::find(layer, false).map(Mob::Villager)
            }
            ("witch", "main") => Witch::find(layer).map(Mob::Witch),
            ("snow_golem", "main") => (|| {
                let at = |name| child(layer, 0, name);
                Some(Mob::SnowGolem([
                    at("head")?,
                    at("left_arm")?,
                    at("right_arm")?,
                    at("upper_body")?,
                ]))
            })(),
            ("spider" | "cave_spider", "main") => Spider::find(layer).map(Mob::Spider),
            ("silverfish", "main") => Silverfish::find(layer).map(Mob::Silverfish),
            ("shulker", "main") => Shulker::find(layer).map(Mob::Shulker),
            ("vex", "main") => Vex::find(layer).map(Mob::Vex),
            ("parrot", "main") => ParrotParts::find(layer).map(Mob::Parrot),
            ("wither", "main" | "armor") => Wither::find(layer).map(Mob::Wither),
            _ => return None,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        match self {
            Mob::IronGolem(b) => iron_golem(b, s, p),
            Mob::Villager(b) => villager(b, s, p),
            Mob::Witch(f) => f.setup(s, p),
            Mob::SnowGolem(parts) => snow_golem(*parts, s, p),
            Mob::Spider(f) => f.setup(s, p),
            Mob::Silverfish(f) => f.setup(s, p),
            Mob::Shulker(f) => f.setup(s, p),
            Mob::Vex(f) => f.setup(s, p),
            Mob::Parrot(f) => f.setup(s, p),
            Mob::Wither(f) => f.setup(s, p),
        }
    }
}
