//! Creatures with code of their own: allays, axolotls, bees, blazes, elytra, evoker fangs,
//! guardians, happy ghasts.

use n3dsr_assets::entitymodel::Layer;
use n3dsr_core::mth::{self, java_min, lerp, rot_lerp_rad};

use super::humanoid::{DEGREES, PI, QUARTER_TURN, cos, sin};
use crate::state::State;
use crate::{PartPose, child};

const EIGHTH_TURN: f32 = std::f64::consts::FRAC_PI_4 as f32;

/// `(float) (Math.PI / n)`.
fn pi_over(n: f64) -> f32 {
    (std::f64::consts::PI / n) as f32
}

/// `AllayModel`: hovering with its wings beating faster as it flies, dancing (and spinning) to a
/// jukebox, its arms out to hold an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Allay {
    root: usize,
    head: usize,
    body: usize,
    right_arm: usize,
    left_arm: usize,
    right_wing: usize,
    left_wing: usize,
}

impl Allay {
    pub(super) fn find(layer: &Layer) -> Option<Allay> {
        let root = child(layer, 0, "root")?;
        let body = child(layer, root, "body")?;
        Some(Allay {
            head: child(layer, root, "head")?,
            right_arm: child(layer, body, "right_arm")?,
            left_arm: child(layer, body, "left_arm")?,
            right_wing: child(layer, body, "right_wing")?,
            left_wing: child(layer, body, "left_wing")?,
            root,
            body,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let a = s.kind.allay();
        let (speed, walked, age) = (
            living.walk_animation_speed,
            living.walk_animation_pos,
            living.age_in_ticks,
        );
        let beat = age * 20.0 * DEGREES + walked;
        let wing = cos(beat) * PI * 0.15 + speed;
        let bob = age * 9.0 * DEGREES;
        let flying = java_min(speed / 0.3, 1.0);
        let still = 1.0 - flying;
        let holding = a.holding_animation_progress;
        if a.is_dancing {
            let step = age * 8.0 * DEGREES + speed;
            let sway = cos(step) * 16.0 * DEGREES;
            let spin = a.spinning_progress;
            let tilt = cos(step) * 14.0 * DEGREES;
            let turn = cos(step) * 30.0 * DEGREES;
            if a.is_spinning {
                p[self.root].rotation[1] = (std::f64::consts::PI * 4.0) as f32 * spin;
            }
            p[self.root].rotation[2] = sway * (1.0 - spin);
            p[self.head].rotation[1] = turn * (1.0 - spin);
            p[self.head].rotation[2] = tilt * (1.0 - spin);
        } else {
            p[self.head].rotation[0] = living.x_rot * DEGREES;
            p[self.head].rotation[1] = living.y_rot * DEGREES;
        }
        p[self.right_wing].rotation[0] = 0.43633232 * (1.0 - flying);
        p[self.right_wing].rotation[1] = -EIGHTH_TURN + wing;
        p[self.left_wing].rotation[0] = 0.43633232 * (1.0 - flying);
        p[self.left_wing].rotation[1] = EIGHTH_TURN - wing;
        p[self.body].rotation[0] = flying * EIGHTH_TURN;
        let arms = holding * lerp(flying, -pi_over(3.0), -1.134464);
        // The bob, on the real cosine, as the game has it here.
        p[self.root].position[1] += mth::real_cos(bob as f64) as f32 * 0.25 * still;
        p[self.right_arm].rotation[0] = arms;
        p[self.left_arm].rotation[0] = arms;
        let hanging = still * (1.0 - holding);
        let out = 0.43633232
            - cos(bob + (std::f64::consts::PI * 3.0 / 2.0) as f32) * PI * 0.075 * hanging;
        p[self.left_arm].rotation[2] = -out;
        p[self.right_arm].rotation[2] = out;
        p[self.right_arm].rotation[1] = 0.27925268 * holding;
        p[self.left_arm].rotation[1] = -0.27925268 * holding;
    }
}

/// `AxolotlModel`: swimming, hovering, crawling, lying still, playing dead, each eased in by
/// how much it's doing so; the right legs mirroring the left.
#[derive(Debug, Clone, PartialEq)]
pub struct Axolotl {
    body: usize,
    head: usize,
    right_hind_leg: usize,
    left_hind_leg: usize,
    right_front_leg: usize,
    left_front_leg: usize,
    tail: usize,
    top_gills: usize,
    left_gills: usize,
    right_gills: usize,
}

/// Below this, a pose isn't applied at all.
const FAINT: f32 = 1.0E-5;

impl Axolotl {
    pub(super) fn find(layer: &Layer) -> Option<Axolotl> {
        let body = child(layer, 0, "body")?;
        let head = child(layer, body, "head")?;
        let at = |name| child(layer, body, name);
        Some(Axolotl {
            right_hind_leg: at("right_hind_leg")?,
            left_hind_leg: at("left_hind_leg")?,
            right_front_leg: at("right_front_leg")?,
            left_front_leg: at("left_front_leg")?,
            tail: at("tail")?,
            top_gills: child(layer, head, "top_gills")?,
            left_gills: child(layer, head, "left_gills")?,
            right_gills: child(layer, head, "right_gills")?,
            body,
            head,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let a = s.kind.axolotl();
        let (in_water, on_ground, moving) =
            (a.in_water_factor, a.on_ground_factor, a.moving_factor);
        let resting = 1.0 - moving;
        let mirrored = 1.0 - java_min(on_ground, moving);
        p[self.body].rotation[1] += living.y_rot * DEGREES;
        let age = living.age_in_ticks;
        self.swim(age, living.x_rot, java_min(moving, in_water), p);
        self.hover(age, java_min(resting, in_water), p);
        self.crawl(age, java_min(moving, on_ground), p);
        self.lie_still(age, java_min(resting, on_ground), p);
        self.play_dead(a.playing_dead_factor, p);
        self.mirror_legs(mirrored, p);
    }

    fn lie_still(&self, age: f32, g: f32, p: &mut [PartPose]) {
        if g <= FAINT {
            return;
        }
        let t = age * 0.09;
        let (sn, cs) = (sin(t), cos(t));
        let k = sn * sn - 2.0 * sn;
        let l = cs * cs - 3.0 * sn;
        p[self.head].rotation[0] += -0.09 * k * g;
        p[self.head].rotation[2] += -0.2 * g;
        p[self.tail].rotation[1] += (-0.1 + 0.1 * k) * g;
        let gills = (0.6 + 0.05 * l) * g;
        p[self.top_gills].rotation[0] += gills;
        p[self.left_gills].rotation[1] -= gills;
        p[self.right_gills].rotation[1] += gills;
        p[self.left_hind_leg].rotation[0] += 1.1 * g;
        p[self.left_hind_leg].rotation[1] += 1.0 * g;
        p[self.left_front_leg].rotation[0] += 0.8 * g;
        p[self.left_front_leg].rotation[1] += 2.3 * g;
        p[self.left_front_leg].rotation[2] -= 0.5 * g;
    }

    fn crawl(&self, age: f32, g: f32, p: &mut [PartPose]) {
        if g <= FAINT {
            return;
        }
        let t = age * 0.11;
        let cs = cos(t);
        let j = (cs * cs - 2.0 * cs) / 5.0;
        let k = 0.7 * cs;
        let l = 0.09 * cs * g;
        p[self.head].rotation[1] += l;
        p[self.tail].rotation[1] += l;
        let gills = (0.6 - 0.08 * (cs * cs + 2.0 * sin(t))) * g;
        p[self.top_gills].rotation[0] += gills;
        p[self.left_gills].rotation[1] -= gills;
        p[self.right_gills].rotation[1] += gills;
        let hind = 0.9424779 * g;
        let front = 1.0995574 * g;
        p[self.left_hind_leg].rotation[0] += hind;
        p[self.left_hind_leg].rotation[1] += (1.5 - j) * g;
        p[self.left_hind_leg].rotation[2] += -0.1 * g;
        p[self.left_front_leg].rotation[0] += front;
        p[self.left_front_leg].rotation[1] += (QUARTER_TURN - k) * g;
        p[self.right_hind_leg].rotation[0] += hind;
        p[self.right_hind_leg].rotation[1] += (-1.0 - j) * g;
        p[self.right_front_leg].rotation[0] += front;
        p[self.right_front_leg].rotation[1] += (-QUARTER_TURN - k) * g;
    }

    fn hover(&self, age: f32, g: f32, p: &mut [PartPose]) {
        if g <= FAINT {
            return;
        }
        let t = age * 0.075;
        let cs = cos(t);
        let j = sin(t) * 0.15;
        let k = (-0.15 + 0.075 * cs) * g;
        p[self.body].rotation[0] += k;
        p[self.body].position[1] -= j * g;
        p[self.head].rotation[0] -= k;
        p[self.top_gills].rotation[0] += 0.2 * cs * g;
        let l = (-0.3 * cs - 0.19) * g;
        p[self.left_gills].rotation[1] += l;
        p[self.right_gills].rotation[1] -= l;
        p[self.left_hind_leg].rotation[0] +=
            ((std::f64::consts::PI * 3.0 / 4.0) as f32 - cs * 0.11) * g;
        p[self.left_hind_leg].rotation[1] += 0.47123894 * g;
        p[self.left_hind_leg].rotation[2] += 1.7278761 * g;
        p[self.left_front_leg].rotation[0] += (EIGHTH_TURN - cs * 0.2) * g;
        p[self.left_front_leg].rotation[1] += 2.042035 * g;
        p[self.tail].rotation[1] += 0.5 * cs * g;
    }

    fn swim(&self, age: f32, x_rot: f32, h: f32, p: &mut [PartPose]) {
        if h <= FAINT {
            return;
        }
        let t = age * 0.33;
        let (sn, cs) = (sin(t), cos(t));
        let l = 0.13 * sn;
        p[self.body].rotation[0] += (x_rot * DEGREES + l) * h;
        p[self.head].rotation[0] -= l * 1.8 * h;
        p[self.body].position[1] -= 0.45 * cs * h;
        p[self.top_gills].rotation[0] += (-0.5 * sn - 0.8) * h;
        let gills = (0.3 * sn + 0.9) * h;
        p[self.left_gills].rotation[1] += gills;
        p[self.right_gills].rotation[1] -= gills;
        p[self.tail].rotation[1] += 0.3 * cos(t * 0.9) * h;
        p[self.left_hind_leg].rotation[0] += 1.8849558 * h;
        p[self.left_hind_leg].rotation[1] += -0.4 * sn * h;
        p[self.left_hind_leg].rotation[2] += QUARTER_TURN * h;
        p[self.left_front_leg].rotation[0] += 1.8849558 * h;
        p[self.left_front_leg].rotation[1] += (-0.2 * cs - 0.1) * h;
        p[self.left_front_leg].rotation[2] += QUARTER_TURN * h;
    }

    fn play_dead(&self, f: f32, p: &mut [PartPose]) {
        if f <= FAINT {
            return;
        }
        p[self.left_hind_leg].rotation[0] += 1.4137167 * f;
        p[self.left_hind_leg].rotation[1] += 1.0995574 * f;
        p[self.left_hind_leg].rotation[2] += EIGHTH_TURN * f;
        p[self.left_front_leg].rotation[0] += EIGHTH_TURN * f;
        p[self.left_front_leg].rotation[1] += 2.042035 * f;
        p[self.body].rotation[0] += -0.15 * f;
        p[self.body].rotation[2] += 0.35 * f;
    }

    /// The right legs take on the left's pose, mirrored, as far as `f`.
    fn mirror_legs(&self, f: f32, p: &mut [PartPose]) {
        if f <= FAINT {
            return;
        }
        for (right, left) in [
            (self.right_hind_leg, self.left_hind_leg),
            (self.right_front_leg, self.left_front_leg),
        ] {
            let [lx, ly, lz] = p[left].rotation;
            p[right].rotation[0] += lx * f;
            p[right].rotation[1] += -ly * f;
            p[right].rotation[2] += -lz * f;
        }
    }
}

/// `BeeModel`: wings buzzing in flight, bobbing (unless angry), rolling over as it dies; its
/// stinger gone once it's stung.
#[derive(Debug, Clone, PartialEq)]
pub struct Bee {
    bone: usize,
    stinger: usize,
    left_antenna: usize,
    right_antenna: usize,
    right_wing: usize,
    left_wing: usize,
    front_legs: usize,
    middle_legs: usize,
    back_legs: usize,
}

impl Bee {
    pub(super) fn find(layer: &Layer) -> Option<Bee> {
        let bone = child(layer, 0, "bone")?;
        let body = child(layer, bone, "body")?;
        let at = |name| child(layer, bone, name);
        Some(Bee {
            stinger: child(layer, body, "stinger")?,
            left_antenna: child(layer, body, "left_antenna")?,
            right_antenna: child(layer, body, "right_antenna")?,
            right_wing: at("right_wing")?,
            left_wing: at("left_wing")?,
            front_legs: at("front_legs")?,
            middle_legs: at("middle_legs")?,
            back_legs: at("back_legs")?,
            bone,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let b = s.kind.bee();
        let age = s.living.age_in_ticks;
        p[self.stinger].visible = b.has_stinger;
        if !b.is_on_ground {
            let buzz = age * 120.32113 * DEGREES;
            p[self.right_wing].rotation[1] = 0.0;
            p[self.right_wing].rotation[2] = cos(buzz) * PI * 0.15;
            let [x, y, z] = p[self.right_wing].rotation;
            p[self.left_wing].rotation = [x, y, -z];
            for legs in [self.front_legs, self.middle_legs, self.back_legs] {
                p[legs].rotation[0] = EIGHTH_TURN;
            }
        }
        if !b.is_angry && !b.is_on_ground {
            let bob = cos(age * 0.18);
            p[self.bone].rotation[0] = 0.1 + bob * PI * 0.025;
            p[self.left_antenna].rotation[0] = bob * PI * 0.03;
            p[self.right_antenna].rotation[0] = bob * PI * 0.03;
            p[self.front_legs].rotation[0] = -bob * PI * 0.1 + pi_over(8.0);
            p[self.back_legs].rotation[0] = -bob * PI * 0.05 + EIGHTH_TURN;
            p[self.bone].position[1] -= cos(age * 0.18) * 0.9;
        }
        if b.roll_amount > 0.0 {
            let x = p[self.bone].rotation[0];
            p[self.bone].rotation[0] = rot_lerp_rad(b.roll_amount, x, 3.0915928);
        }
    }
}

/// `BlazeModel`: three rings of rods circling at their own speeds and bobbing.
pub(super) fn blaze(head: usize, rods: &[usize], s: &State, p: &mut [PartPose]) {
    let living = &s.living;
    let age = living.age_in_ticks;
    let mut angle = age * PI * -0.1;
    for i in 0..4 {
        p[rods[i]].position = [
            cos(angle) * 9.0,
            -2.0 + cos(((i * 2) as f32 + age) * 0.25),
            sin(angle) * 9.0,
        ];
        angle += QUARTER_TURN;
    }
    let mut angle = EIGHTH_TURN + age * PI * 0.03;
    for i in 4..8 {
        p[rods[i]].position = [
            cos(angle) * 7.0,
            2.0 + cos(((i * 2) as f32 + age) * 0.25),
            sin(angle) * 7.0,
        ];
        angle += QUARTER_TURN;
    }
    let mut angle = 0.47123894 + age * PI * -0.05;
    for i in 8..12 {
        p[rods[i]].position = [
            cos(angle) * 5.0,
            11.0 + cos((i as f32 * 1.5 + age) * 0.5),
            sin(angle) * 5.0,
        ];
        angle += QUARTER_TURN;
    }
    p[head].rotation[1] = living.y_rot * DEGREES;
    p[head].rotation[0] = living.x_rot * DEGREES;
}

/// `ElytraModel`: the wings as the wearer's flight sets them, mirrored.
pub(super) fn elytra([left, right]: [usize; 2], s: &State, p: &mut [PartPose]) {
    let h = &s.humanoid;
    p[left].position[1] = if h.is_crouching { 3.0 } else { 0.0 };
    p[left].rotation[0] = h.elytra_rot_x;
    p[left].rotation[2] = h.elytra_rot_z;
    p[left].rotation[1] = h.elytra_rot_y;
    p[right].rotation[1] = -p[left].rotation[1];
    p[right].position[1] = p[left].position[1];
    p[right].rotation[0] = p[left].rotation[0];
    p[right].rotation[2] = -p[left].rotation[2];
}

/// `EvokerFangsModel`: rising out of the ground, snapping shut, sinking away.
pub(super) fn evoker_fangs(
    [base, upper_jaw, lower_jaw]: [usize; 3],
    s: &State,
    p: &mut [PartPose],
) {
    let bite = s.kind.evoker_fangs().bite_progress;
    let mut open = java_min(bite * 2.0, 1.0);
    open = 1.0 - open * open * open;
    p[upper_jaw].rotation[2] = PI - open * 0.35 * PI;
    p[lower_jaw].rotation[2] = PI + open * 0.35 * PI;
    p[base].position[1] -= (bite + sin(bite * 2.7)) * 7.2;
    let mut size = 1.0;
    if bite > 0.9 {
        size *= (1.0 - bite) / 0.1;
    }
    p[0].position[1] = 24.0 - 20.0 * size;
    p[0].scale = [size, size, size];
}

/// Where a guardian's spikes stand out from its body, by spike.
const SPIKE_X: [f32; 12] = [
    0.0, 0.0, 8.0, -8.0, -8.0, 8.0, 8.0, -8.0, 0.0, 0.0, 8.0, -8.0,
];
const SPIKE_Y: [f32; 12] = [
    -8.0, -8.0, -8.0, -8.0, 0.0, 0.0, 0.0, 0.0, 8.0, 8.0, 8.0, 8.0,
];
const SPIKE_Z: [f32; 12] = [
    8.0, -8.0, 0.0, 0.0, -8.0, -8.0, 8.0, 8.0, 8.0, -8.0, 0.0, 0.0,
];

/// `GuardianModel`: the look, spikes drawing in and out, the eye following its target, the tail
/// beating.
#[derive(Debug, Clone, PartialEq)]
pub struct Guardian {
    head: usize,
    eye: usize,
    spikes: Vec<usize>,
    tail: [usize; 3],
}

impl Guardian {
    pub(super) fn find(layer: &Layer) -> Option<Guardian> {
        let head = child(layer, 0, "head")?;
        let tail0 = child(layer, head, "tail0")?;
        let tail1 = child(layer, tail0, "tail1")?;
        Some(Guardian {
            eye: child(layer, head, "eye")?,
            spikes: (0..12)
                .map(|i| child(layer, head, &format!("spike{i}")))
                .collect::<Option<_>>()?,
            tail: [tail0, tail1, child(layer, tail1, "tail2")?],
            head,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        let living = &s.living;
        let g = s.kind.guardian();
        p[self.head].rotation[1] = living.y_rot * DEGREES;
        p[self.head].rotation[0] = living.x_rot * DEGREES;
        let drawn_in = (1.0 - g.spikes_animation) * 0.55;
        let age = living.age_in_ticks;
        for (i, &spike) in self.spikes.iter().enumerate() {
            let out = 1.0 + cos(age * 1.5 + i as f32) * 0.01 - drawn_in;
            p[spike].position = [SPIKE_X[i] * out, 16.0 + SPIKE_Y[i] * out, SPIKE_Z[i] * out];
        }
        if let (Some(target), Some(look)) = (g.look_at_position, g.look_direction) {
            let eye = g.eye_position;
            p[self.eye].position[1] = if target[1] - eye[1] > 0.0 { 0.0 } else { 1.0 };
            // How far to the side the target is, from where it's looking.
            let look = [look[0], 0.0, look[2]];
            let side = yrot(
                normalize([eye[0] - target[0], 0.0, eye[2] - target[2]]),
                QUARTER_TURN,
            );
            let e = look[0] * side[0] + look[1] * side[1] + look[2] * side[2];
            p[self.eye].position[0] = mth::sqrt(e.abs() as f32) * 2.0 * signum(e) as f32;
        }
        p[self.eye].visible = true;
        let beat = g.tail_animation;
        p[self.tail[0]].rotation[1] = sin(beat) * PI * 0.05;
        p[self.tail[1]].rotation[1] = sin(beat) * PI * 0.1;
        p[self.tail[2]].rotation[1] = sin(beat) * PI * 0.15;
    }
}

/// `Vec3.normalize`: zero if it's shorter than a hundred-thousandth.
fn normalize([x, y, z]: [f64; 3]) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < 1.0E-5f32 as f64 {
        [0.0, 0.0, 0.0]
    } else {
        [x / length, y / length, z / length]
    }
}

/// `Vec3.yRot`: turned about y, with `Mth`'s table.
fn yrot([x, y, z]: [f64; 3], angle: f32) -> [f64; 3] {
    let (c, s) = (cos(angle) as f64, sin(angle) as f64);
    [x * c + z * s, y, z * c - x * s]
}

/// `Math.signum(double)`.
fn signum(d: f64) -> f64 {
    if d > 0.0 {
        1.0
    } else if d < 0.0 {
        -1.0
    } else {
        d
    }
}

/// `HappyGhastModel`: tentacles waving; a little smaller with a harness on.
pub(super) fn happy_ghast(body: usize, tentacles: &[usize], s: &State, p: &mut [PartPose]) {
    if s.kind.happy_ghast().has_body_item {
        p[body].scale = [0.9375, 0.9375, 0.9375];
    }
    super::small::tentacles(tentacles, s, p);
}

/// `HappyGhastHarnessModel`: the goggles down over its eyes while ridden.
pub(super) fn happy_ghast_harness(goggles: usize, s: &State, p: &mut [PartPose]) {
    if s.kind.happy_ghast().is_ridden {
        p[goggles].rotation[0] = 0.0;
        p[goggles].position[1] = 14.0;
    } else {
        // The game writes -0.7854, not -π/4.
        #[allow(clippy::approx_constant)]
        let tilt = -0.7854;
        p[goggles].rotation[0] = tilt;
        p[goggles].position[1] = 9.0;
    }
}

/// The parts these families move.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Creature {
    Allay(Allay),
    Axolotl(Axolotl),
    Bee(Bee),
    Blaze(usize, Vec<usize>),
    Elytra([usize; 2]),
    EvokerFangs([usize; 3]),
    Guardian(Guardian),
    HappyGhast(usize, Vec<usize>),
    HappyGhastHarness(usize),
}

impl Creature {
    pub(super) fn find(layer: &Layer, entity: &str, part: &str) -> Option<Option<Creature>> {
        Some(match (entity, part) {
            ("allay", "main") => Allay::find(layer).map(Creature::Allay),
            ("axolotl", "main") => Axolotl::find(layer).map(Creature::Axolotl),
            ("bee", "main") => Bee::find(layer).map(Creature::Bee),
            ("blaze", "main") => (|| {
                let rods = (0..12)
                    .map(|i| child(layer, 0, &format!("part{i}")))
                    .collect::<Option<_>>()?;
                Some(Creature::Blaze(child(layer, 0, "head")?, rods))
            })(),
            (_, "elytra") | ("elytra", _) => (|| {
                Some(Creature::Elytra([
                    child(layer, 0, "left_wing")?,
                    child(layer, 0, "right_wing")?,
                ]))
            })(),
            ("evoker_fangs", "main") => (|| {
                let base = child(layer, 0, "base")?;
                Some(Creature::EvokerFangs([
                    base,
                    child(layer, base, "upper_jaw")?,
                    child(layer, base, "lower_jaw")?,
                ]))
            })(),
            ("guardian" | "elder_guardian", "main") => {
                Guardian::find(layer).map(Creature::Guardian)
            }
            ("happy_ghast" | "happy_ghast_ropes", "main") => (|| {
                let body = child(layer, 0, "body")?;
                let tentacles = (0..9)
                    .map(|i| child(layer, body, &format!("tentacle{i}")))
                    .collect::<Option<_>>()?;
                Some(Creature::HappyGhast(body, tentacles))
            })(),
            ("happy_ghast_harness", "main") => {
                child(layer, 0, "goggles").map(Creature::HappyGhastHarness)
            }
            _ => return None,
        })
    }

    pub(super) fn setup(&self, s: &State, p: &mut [PartPose]) {
        match self {
            Creature::Allay(f) => f.setup(s, p),
            Creature::Axolotl(f) => f.setup(s, p),
            Creature::Bee(f) => f.setup(s, p),
            Creature::Blaze(head, rods) => blaze(*head, rods, s, p),
            Creature::Elytra(wings) => elytra(*wings, s, p),
            Creature::EvokerFangs(parts) => evoker_fangs(*parts, s, p),
            Creature::Guardian(f) => f.setup(s, p),
            Creature::HappyGhast(body, tentacles) => happy_ghast(*body, tentacles, s, p),
            Creature::HappyGhastHarness(goggles) => happy_ghast_harness(*goggles, s, p),
        }
    }
}
