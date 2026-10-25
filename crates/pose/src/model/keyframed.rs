//! The families animated mostly by keyframes, played from their entities' animation states:
//! the warden, camel, sniffer, frog, armadillo, breeze, creaking, bat, copper golem, nautilus.

use n3dsr_assets::entitymodel::{EntityModels, Layer};
use n3dsr_core::mth::{self, clamp, java_max, java_min};

use super::humanoid::{DEGREES, PI, QUARTER_TURN, cos, sin};
use crate::keyframe;
use crate::state::State;
use crate::{PartPose, child};

/// A family's keyframe animations, found by label once.
#[derive(Debug, Clone, PartialEq)]
struct Played {
    layer: usize,
    animations: Vec<usize>,
}

impl Played {
    fn find(models: &EntityModels, layer: usize, labels: &[&str]) -> Option<Played> {
        let animations = labels
            .iter()
            .map(|label| models.animations.iter().position(|a| a.label == *label))
            .collect::<Option<Vec<usize>>>()?;
        Some(Played { layer, animations })
    }

    fn layer<'m>(&self, models: &'m EntityModels) -> &'m Layer {
        &models.layers[self.layer]
    }

    /// The `i`th animation, from its animation state (`start` tick, or `None` stopped).
    fn play(
        &self,
        models: &EntityModels,
        i: usize,
        start: Option<i32>,
        age: f32,
        p: &mut [PartPose],
    ) {
        keyframe::play(
            &models.animations[self.animations[i]],
            self.layer(models),
            start,
            age,
            1.0,
            p,
        );
    }

    /// The `i`th animation along the walk (`walk`: how far and how fast).
    fn walk(
        &self,
        models: &EntityModels,
        i: usize,
        (walked, speed): (f32, f32),
        rate: f32,
        strength: f32,
        p: &mut [PartPose],
    ) {
        keyframe::walk(
            &models.animations[self.animations[i]],
            self.layer(models),
            walked,
            speed,
            rate,
            strength,
            p,
        );
    }

    /// The `i`th animation's first frame.
    fn hold(&self, models: &EntityModels, i: usize, p: &mut [PartPose]) {
        keyframe::hold(
            &models.animations[self.animations[i]],
            self.layer(models),
            p,
        );
    }
}

/// A path of children from the layer's root, as `getChild(...).getChild(...)`.
fn path(layer: &Layer, names: &[&str]) -> Option<usize> {
    names
        .iter()
        .try_fold(0, |part, name| child(layer, part, name))
}

/// `WardenModel`: the look, a heavy lumbering walk, breathing, tendrils that quiver as it
/// listens, then its keyframe moves (attack, sonic boom, digging, emerging, roaring, sniffing).
#[derive(Debug, Clone, PartialEq)]
pub struct Warden {
    played: Played,
    body: usize,
    head: usize,
    right_leg: usize,
    left_leg: usize,
    right_arm: usize,
    left_arm: usize,
    right_tendril: usize,
    left_tendril: usize,
}

impl Warden {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Warden> {
        let l = &models.layers[layer];
        let body = path(l, &["bone", "body"])?;
        let head = child(l, body, "head")?;
        Some(Warden {
            played: Played::find(
                models,
                layer,
                &[
                    "warden.attack",
                    "warden.sonic_boom",
                    "warden.dig",
                    "warden.emerge",
                    "warden.roar",
                    "warden.sniff",
                ],
            )?,
            right_leg: path(l, &["bone", "right_leg"])?,
            left_leg: path(l, &["bone", "left_leg"])?,
            right_arm: child(l, body, "right_arm")?,
            left_arm: child(l, body, "left_arm")?,
            right_tendril: child(l, head, "right_tendril")?,
            left_tendril: child(l, head, "left_tendril")?,
            body,
            head,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let w = s.kind.warden();
        let (head, body) = (self.head, self.body);
        p[head].rotation[0] = living.x_rot * DEGREES;
        p[head].rotation[1] = living.y_rot * DEGREES;

        // The walk: the body rolls and pitches, the arms swing, slowly, and no wider than half
        // a radian however fast it goes.
        let stride = java_min(0.5, 3.0 * living.walk_animation_speed);
        let phase = living.walk_animation_pos * 0.8662;
        let (c, sn) = (cos(phase), sin(phase));
        let nod = java_min(0.35, stride);
        p[head].rotation[2] += 0.3 * sn * stride;
        p[head].rotation[0] += 1.2 * cos(phase + QUARTER_TURN) * nod;
        p[body].rotation[2] = 0.1 * sn * stride;
        p[body].rotation[0] = 1.0 * c * nod;
        p[self.left_leg].rotation[0] = 1.0 * c * stride;
        p[self.right_leg].rotation[0] = 1.0 * cos(phase + PI) * stride;
        p[self.left_arm].rotation[0] = -(0.8 * c * stride);
        p[self.left_arm].rotation[2] = 0.0;
        p[self.right_arm].rotation[0] = -(0.8 * sn * stride);
        p[self.right_arm].rotation[2] = 0.0;
        // The arms back where they hang.
        p[self.left_arm].rotation[1] = 0.0;
        p[self.left_arm].position = [13.0, -13.0, 1.0];
        p[self.right_arm].rotation[1] = 0.0;
        p[self.right_arm].position = [-13.0, -13.0, 1.0];

        // Breathing.
        let breath = living.age_in_ticks * 0.1;
        let (c, sn) = (cos(breath), sin(breath));
        p[head].rotation[2] += 0.06 * c;
        p[head].rotation[0] += 0.06 * sn;
        p[body].rotation[2] += 0.025 * sn;
        p[body].rotation[0] += 0.025 * c;

        // The tendrils, with the real cosine (not the table), as the game has it here.
        let quiver = (mth::real_cos(living.age_in_ticks as f64 * 2.25)
            * std::f64::consts::PI
            * 0.1f32 as f64) as f32;
        let tendril = w.tendril_animation * quiver;
        p[self.left_tendril].rotation[0] = tendril;
        p[self.right_tendril].rotation[0] = -tendril;

        let age = living.age_in_ticks;
        for (i, start) in [w.attack, w.sonic_boom, w.digging, w.emerge, w.roar, w.sniff]
            .into_iter()
            .enumerate()
        {
            self.played.play(models, i, start, age, p);
        }
    }
}

/// `CamelModel`: a look held to what its neck allows (raised as it recovers from a dash), then
/// walking, sitting, standing up, idling and dashing by keyframes.
#[derive(Debug, Clone, PartialEq)]
pub struct Camel {
    played: Played,
    head: usize,
    /// `CamelSaddleModel`'s reins, shown while ridden.
    reins: Option<usize>,
}

impl Camel {
    pub(super) fn find(models: &EntityModels, layer: usize, saddle: bool) -> Option<Camel> {
        let l = &models.layers[layer];
        let head = path(l, &["body", "head"])?;
        Some(Camel {
            played: Played::find(
                models,
                layer,
                &[
                    "camel.walk",
                    "camel.sit",
                    "camel.sit_pose",
                    "camel.standup",
                    "camel.idle",
                    "camel.dash",
                ],
            )?,
            reins: if saddle {
                Some(child(l, head, "reins")?)
            } else {
                None
            },
            head,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let c = s.kind.camel();
        let yaw = clamp(living.y_rot, -30.0, 30.0);
        let mut pitch = clamp(living.x_rot, -25.0, 45.0);
        if c.jump_cooldown > 0.0 {
            let raised = 45.0 * c.jump_cooldown / 55.0;
            pitch = clamp(pitch + raised, -25.0, 70.0);
        }
        p[self.head].rotation[1] = yaw * DEGREES;
        p[self.head].rotation[0] = pitch * DEGREES;
        self.played.walk(
            models,
            0,
            (living.walk_animation_pos, living.walk_animation_speed),
            2.0,
            2.5,
            p,
        );
        let age = living.age_in_ticks;
        for (i, start) in [c.sit, c.sit_pose, c.sit_up, c.idle, c.dash]
            .into_iter()
            .enumerate()
        {
            self.played.play(models, i + 1, start, age, p);
        }
        if let Some(reins) = self.reins {
            p[reins].visible = c.is_ridden;
        }
    }
}

/// `SnifferModel`: the look, walking (or nose-down searching), digging, sniffing, standing up,
/// happiness; a snifflet held in its baby shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Sniffer {
    played: Played,
    head: usize,
}

impl Sniffer {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Sniffer> {
        Some(Sniffer {
            played: Played::find(
                models,
                layer,
                &[
                    "sniffer.sniff_search",
                    "sniffer.walk",
                    "sniffer.dig",
                    "sniffer.longsniff",
                    "sniffer.stand_up",
                    "sniffer.happy",
                    "sniffer.sniffsniff",
                    "sniffer.baby_transform",
                ],
            )?,
            head: path(&models.layers[layer], &["bone", "body", "head"])?,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let sn = s.kind.sniffer();
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        let walk = if sn.is_searching { 0 } else { 1 };
        self.played.walk(
            models,
            walk,
            (living.walk_animation_pos, living.walk_animation_speed),
            9.0,
            100.0,
            p,
        );
        let age = living.age_in_ticks;
        for (i, start) in [
            sn.digging,
            sn.sniffing,
            sn.rising,
            sn.feeling_happy,
            sn.scenting,
        ]
        .into_iter()
        .enumerate()
        {
            self.played.play(models, i + 2, start, age, p);
        }
        if living.is_baby {
            self.played.hold(models, 7, p);
        }
    }
}

/// `FrogModel`: jumping, croaking (its throat puffed out), its tongue, walking or swimming,
/// idling in water.
#[derive(Debug, Clone, PartialEq)]
pub struct Frog {
    played: Played,
    croaking_body: usize,
}

impl Frog {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Frog> {
        Some(Frog {
            played: Played::find(
                models,
                layer,
                &[
                    "frog.jump",
                    "frog.croak",
                    "frog.tongue",
                    "frog.swim",
                    "frog.walk",
                    "frog.idle_water",
                ],
            )?,
            croaking_body: path(&models.layers[layer], &["root", "body", "croaking_body"])?,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let f = s.kind.frog();
        let age = living.age_in_ticks;
        self.played.play(models, 0, f.jump, age, p);
        self.played.play(models, 1, f.croak, age, p);
        self.played.play(models, 2, f.tongue, age, p);
        let (walk, rate) = if f.is_swimming { (3, 1.0) } else { (4, 1.5) };
        self.played.walk(
            models,
            walk,
            (living.walk_animation_pos, living.walk_animation_speed),
            rate,
            2.5,
            p,
        );
        self.played.play(models, 5, f.swim_idle, age, p);
        p[self.croaking_body].visible = f.croak.is_some();
    }
}

/// `ArmadilloModel`: rolled into its shell (only the shell drawn) or out, looking; walking,
/// rolling up and out, peeking by keyframes.
#[derive(Debug, Clone, PartialEq)]
pub struct Armadillo {
    played: Played,
    body: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    head: usize,
    tail: usize,
    cube: usize,
}

impl Armadillo {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Armadillo> {
        let l = &models.layers[layer];
        let body = child(l, 0, "body")?;
        Some(Armadillo {
            played: Played::find(
                models,
                layer,
                &[
                    "armadillo.walk",
                    "armadillo.roll_out",
                    "armadillo.roll_up",
                    "armadillo.peek",
                ],
            )?,
            right_hind_leg: child(l, 0, "right_hind_leg")?,
            left_hind_leg: child(l, 0, "left_hind_leg")?,
            head: child(l, body, "head")?,
            tail: child(l, body, "tail")?,
            cube: child(l, 0, "cube")?,
            body,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let a = s.kind.armadillo();
        let out = !a.is_hiding_in_shell;
        p[self.body].skip_draw = !out;
        p[self.left_hind_leg].visible = out;
        p[self.right_hind_leg].visible = out;
        p[self.tail].visible = out;
        p[self.cube].visible = !out;
        if out {
            p[self.head].rotation[0] = clamp(living.x_rot, -22.5, 25.0) * DEGREES;
            p[self.head].rotation[1] = clamp(living.y_rot, -32.5, 32.5) * DEGREES;
        }
        self.played.walk(
            models,
            0,
            (living.walk_animation_pos, living.walk_animation_speed),
            16.5,
            2.5,
            p,
        );
        let age = living.age_in_ticks;
        for (i, start) in [a.roll_out, a.roll_up, a.peek].into_iter().enumerate() {
            self.played.play(models, i + 1, start, age, p);
        }
    }
}

/// `BreezeModel`: keyframes only (idling, shooting, sliding, inhaling, jumping).
#[derive(Debug, Clone, PartialEq)]
pub struct Breeze {
    played: Played,
}

impl Breeze {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Breeze> {
        Some(Breeze {
            played: Played::find(
                models,
                layer,
                &[
                    "breeze.idle",
                    "breeze.shoot",
                    "breeze.slide",
                    "breeze.slide_back",
                    "breeze.inhale",
                    "breeze.jump",
                ],
            )?,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let b = s.kind.breeze();
        let age = s.living.age_in_ticks;
        for (i, start) in [
            b.idle,
            b.shoot,
            b.slide,
            b.slide_back,
            b.inhale,
            b.long_jump,
        ]
        .into_iter()
        .enumerate()
        {
            self.played.play(models, i, start, age, p);
        }
    }
}

/// `CreakingModel`: the look; walking only while it may move; attacking, flinching, dying.
#[derive(Debug, Clone, PartialEq)]
pub struct Creaking {
    played: Played,
    head: usize,
}

impl Creaking {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Creaking> {
        Some(Creaking {
            played: Played::find(
                models,
                layer,
                &[
                    "creaking.walk",
                    "creaking.attack",
                    "creaking.invulnerable",
                    "creaking.death",
                ],
            )?,
            head: path(&models.layers[layer], &["root", "upper_body", "head"])?,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let c = s.kind.creaking();
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        if c.can_move {
            self.played.walk(
                models,
                0,
                (living.walk_animation_pos, living.walk_animation_speed),
                1.0,
                1.0,
                p,
            );
        }
        let age = living.age_in_ticks;
        for (i, start) in [c.attack, c.invulnerability, c.death]
            .into_iter()
            .enumerate()
        {
            self.played.play(models, i + 1, start, age, p);
        }
    }
}

/// `BatModel`: flying or hanging (its head turning while it hangs).
#[derive(Debug, Clone, PartialEq)]
pub struct Bat {
    played: Played,
    head: usize,
}

impl Bat {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<Bat> {
        Some(Bat {
            played: Played::find(models, layer, &["bat.flying", "bat.resting"])?,
            head: child(&models.layers[layer], 0, "head")?,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let b = s.kind.bat();
        if b.is_resting {
            p[self.head].rotation[1] = s.living.y_rot * DEGREES;
        }
        self.played.play(models, 0, b.fly, s.living.age_in_ticks, p);
        self.played
            .play(models, 1, b.rest, s.living.age_in_ticks, p);
    }
}

/// `CopperGolemModel`: the look; walking (its arms kept up and out while it carries something);
/// idling and its chest work by keyframes.
#[derive(Debug, Clone, PartialEq)]
pub struct CopperGolem {
    played: Played,
    head: usize,
    right_arm: usize,
    left_arm: usize,
}

impl CopperGolem {
    pub(super) fn find(models: &EntityModels, layer: usize) -> Option<CopperGolem> {
        let l = &models.layers[layer];
        let body = child(l, 0, "body")?;
        Some(CopperGolem {
            played: Played::find(
                models,
                layer,
                &[
                    "copper_golem.walk",
                    "copper_golem.walk_item",
                    "copper_golem.idle",
                    "copper_golem.chest_noitem_get",
                    "copper_golem.chest_noitem_noget",
                    "copper_golem.chest_item_drop",
                    "copper_golem.chest_item_nodrop",
                ],
            )?,
            head: child(l, body, "head")?,
            right_arm: child(l, body, "right_arm")?,
            left_arm: child(l, body, "left_arm")?,
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let g = s.kind.copper_golem();
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        let (walked, speed) = (living.walk_animation_pos, living.walk_animation_speed);
        if !g.holding {
            self.played.walk(models, 0, (walked, speed), 2.0, 2.5, p);
        } else {
            self.played.walk(models, 1, (walked, speed), 2.0, 2.5, p);
            let (r, l) = (self.right_arm, self.left_arm);
            p[r].rotation[0] = java_min(p[r].rotation[0], -0.87266463);
            p[l].rotation[0] = java_min(p[l].rotation[0], -0.87266463);
            p[r].rotation[1] = java_min(p[r].rotation[1], -0.1134464);
            p[l].rotation[1] = java_max(p[l].rotation[1], 0.1134464);
            p[r].rotation[2] = java_min(p[r].rotation[2], -0.064577185);
            p[l].rotation[2] = java_max(p[l].rotation[2], 0.064577185);
        }
        let age = living.age_in_ticks;
        for (i, start) in [
            g.idle,
            g.get_item,
            g.get_no_item,
            g.drop_item,
            g.drop_no_item,
        ]
        .into_iter()
        .enumerate()
        {
            self.played.play(models, i + 2, start, age, p);
        }
    }
}

/// `NautilusModel` (and its armor, saddle and the zombie nautilus's corals): the body turned a
/// little toward the look, always swimming.
#[derive(Debug, Clone, PartialEq)]
pub struct Nautilus {
    played: Played,
    body: usize,
    /// `ZombieNautilusCoralModel`'s corals, hidden under body armor.
    corals: Option<usize>,
}

impl Nautilus {
    pub(super) fn find(models: &EntityModels, layer: usize, coral: bool) -> Option<Nautilus> {
        let l = &models.layers[layer];
        Some(Nautilus {
            played: Played::find(models, layer, &["nautilus.swimming"])?,
            body: path(l, &["root", "body"])?,
            corals: if coral {
                Some(path(l, &["root", "shell", "corals"])?)
            } else {
                None
            },
        })
    }

    pub(super) fn setup(&self, models: &EntityModels, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        p[self.body].rotation[1] = clamp(living.y_rot, -10.0, 10.0) * DEGREES;
        p[self.body].rotation[0] = clamp(living.x_rot, -10.0, 10.0) * DEGREES;
        let walked = living.walk_animation_pos + living.age_in_ticks / 5.0;
        self.played.walk(
            models,
            0,
            (walked, living.walk_animation_speed + 0.2),
            2.0,
            3.0,
            p,
        );
        if let Some(corals) = self.corals {
            p[corals].visible = !s.kind.nautilus().has_body_armor;
        }
    }
}
