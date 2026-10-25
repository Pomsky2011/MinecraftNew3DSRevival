//! Our procedural animation against the game's own `setupAnim` (DESIGN.md §3.8, §11.2): every
//! model the renderers build, posed on sampled render states, every part's pose afterwards,
//! floats as raw bits. Vectors written by `mod/`'s `./gradlew poseVectors` into the gitignored
//! `assets/`. Without them there's nothing to compare, and the test says so.

use std::collections::BTreeMap;
use std::fs;

use n3dsr_assets::entitymodel::EntityModels;
use n3dsr_pose::model::Model;
use n3dsr_pose::state::{Goat, Kind, Panda, PolarBear, Sheep, State, Turtle};

const VECTORS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/vectors/poses"
);

/// The game's model classes whose families are done: every layer one of them is built on must be
/// bound, so none is left out by mistake.
const DONE: &[&str] = &[
    "CowModel",
    "PigModel",
    "ColdPigModel",
    "SheepModel",
    "SheepFurModel",
    "TurtleModel",
    "PolarBearModel",
    "PandaModel",
    "GoatModel",
];

/// Where a sample hits a Java bug we fix (PARITY.md): the part and the pose field (0–2 position,
/// 3–5 rotation, 6–8 scale) that differ from the game's on purpose.
fn fixed(class: &str, sets: &[(&str, &str)]) -> Option<(&'static str, usize)> {
    let get = |name: &str| sets.iter().find(|(f, _)| *f == name).map(|&(_, v)| v);
    // A panda's sneeze eases its head back up over ticks 15–19, where the game's never moves
    // (integer division). Sitting, lying and rolling set the head after, and win either way.
    let sneezing = get("isSneezing") == Some("true");
    let time: i32 = get("sneezeTime").map_or(0, |t| t.parse().unwrap());
    (class == "PandaModel" && sneezing && (16..20).contains(&time)).then_some(("/head", 3))
}

fn flag(value: &str) -> bool {
    value == "true"
}

fn bits(field: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(field, 16).unwrap())
}

/// A render state from the vectors' `set` lines, by the game's field names.
fn state(kind: &str, sets: &[(&str, &str)]) -> State {
    let mut state = State::default();
    let (mut sheep, mut turtle, mut bear) =
        (Sheep::default(), Turtle::default(), PolarBear::default());
    let (mut panda, mut goat) = (Panda::default(), Goat::default());
    for &(field, value) in sets {
        let living = &mut state.living;
        match field {
            "ageInTicks" => living.age_in_ticks = bits(value),
            "isBaby" => living.is_baby = flag(value),
            "xRot" => living.x_rot = bits(value),
            "yRot" => living.y_rot = bits(value),
            "walkAnimationPos" => living.walk_animation_pos = bits(value),
            "walkAnimationSpeed" => living.walk_animation_speed = bits(value),
            "ageScale" => living.age_scale = bits(value),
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
            // Not read by any family done yet; a family that reads one fails until it's here.
            _ => {}
        }
    }
    state.kind = match kind {
        "SheepRenderState" => Kind::Sheep(sheep),
        "TurtleRenderState" => Kind::Turtle(turtle),
        "PolarBearRenderState" => Kind::PolarBear(bear),
        "PandaRenderState" => Kind::Panda(panda),
        "GoatRenderState" => Kind::Goat(goat),
        _ => Kind::Plain,
    };
    state
}

#[test]
fn poses_as_the_game_does() {
    let Ok(poses) = fs::read_to_string(format!("{VECTORS}/poses.txt")) else {
        eprintln!("no vectors at {VECTORS}: run `./gradlew poseVectors` in mod/ to compare");
        return;
    };
    let models =
        EntityModels::parse(&fs::read_to_string(format!("{VECTORS}/geometry.txt")).unwrap())
            .unwrap();

    let (mut samples, mut failures) = (0, Vec::new());
    let mut unbound: BTreeMap<String, usize> = BTreeMap::new();
    let mut lines = poses.lines().peekable();
    while let Some(line) = lines.next() {
        let [_, id, root, class, kind] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("not a model: {line}");
        };
        let layer = models.layers.iter().find(|l| l.id == id).unwrap();
        // The model's root and the parts under it, which the helper writes in layer order.
        let root_path = if root == "-" { "" } else { root };
        let start = layer
            .parts
            .iter()
            .position(|p| p.path == root_path)
            .unwrap();
        let count = layer.parts[start..]
            .iter()
            .take_while(|p| p.path == root_path || p.path.starts_with(&format!("{root_path}/")))
            .count();
        let model = Model::for_layer(layer);
        if model.is_none() {
            assert!(
                !DONE.contains(&class),
                "{id} ({class}) isn't bound to its family"
            );
            *unbound.entry(class.to_string()).or_default() += 1;
        }

        while lines.peek().is_some_and(|l| !l.starts_with("model ")) {
            let head = lines.next().unwrap();
            if head.starts_with("failed ") {
                continue;
            }
            let sample = head.strip_prefix("sample ").unwrap();
            let mut sets = Vec::new();
            while let Some(set) = lines.peek().and_then(|l| l.strip_prefix("set ")) {
                sets.push(set.split_once(' ').unwrap());
                lines.next();
            }
            let theirs: Vec<Vec<u32>> = (0..count)
                .map(|_| {
                    let pose = lines.next().unwrap().strip_prefix("pose ").unwrap();
                    let (floats, shown) = pose.rsplit_once(' ').unwrap();
                    let mut theirs: Vec<u32> = floats
                        .split(' ')
                        .map(|f| u32::from_str_radix(f, 16).unwrap())
                        .collect();
                    theirs.push(flag(shown) as u32);
                    theirs
                })
                .collect();
            let Some(model) = &model else { continue };
            samples += 1;
            let ours = model.pose(layer, &state(kind, &sets));
            let fixed = fixed(class, &sets);
            for (k, theirs) in theirs.iter().enumerate() {
                let pose = &ours[start + k];
                let mut mine: Vec<u32> = pose
                    .position
                    .iter()
                    .chain(&pose.rotation)
                    .chain(&pose.scale)
                    .map(|f| f.to_bits())
                    .collect();
                mine.push(pose.visible as u32);
                if let Some((path, field)) = fixed
                    && layer.parts[start + k].path == path
                {
                    // Ours differs on purpose; compare the rest of the part.
                    mine[field] = theirs[field];
                }
                if &mine != theirs {
                    failures.push(format!(
                        "{id} sample {sample}: part {:?} differs",
                        layer.parts[start + k].path
                    ));
                }
            }
        }
    }
    assert!(samples > 0, "no samples of any bound model in the vectors");
    assert!(
        failures.is_empty(),
        "{} part poses differ over {samples} samples, e.g.:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    let left: usize = unbound.values().sum();
    eprintln!(
        "{samples} samples pose every part as the game does; {left} layers ({} model classes) not done yet",
        unbound.len()
    );
}
