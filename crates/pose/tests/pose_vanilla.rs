//! Our procedural animation against the game's own `setupAnim` (DESIGN.md §3.8, §11.2): every
//! model the renderers build, posed on sampled render states, every part's pose afterwards,
//! floats as raw bits. Vectors written by `mod/`'s `./gradlew poseVectors` into the gitignored
//! `assets/`. Without them there's nothing to compare, and the test says so.

use std::collections::BTreeMap;
use std::fs;

use n3dsr_assets::entitymodel::EntityModels;
use n3dsr_pose::model::Model;
use n3dsr_pose::state::{Kind, Sheep, State};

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
];

fn bits(field: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(field, 16).unwrap())
}

/// A render state from the vectors' `set` lines, by the game's field names.
fn state(kind: &str, sets: &[(&str, &str)]) -> State {
    let mut state = State::default();
    let mut sheep = Sheep::default();
    for &(field, value) in sets {
        let living = &mut state.living;
        match field {
            "xRot" => living.x_rot = bits(value),
            "yRot" => living.y_rot = bits(value),
            "walkAnimationPos" => living.walk_animation_pos = bits(value),
            "walkAnimationSpeed" => living.walk_animation_speed = bits(value),
            "ageScale" => living.age_scale = bits(value),
            "headEatPositionScale" => sheep.head_eat_position_scale = bits(value),
            "headEatAngleScale" => sheep.head_eat_angle_scale = bits(value),
            // Not read by any family done yet; a family that reads one fails until it's here.
            _ => {}
        }
    }
    if kind == "SheepRenderState" {
        state.kind = Kind::Sheep(sheep);
    }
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
                    pose.split(' ')
                        .map(|f| u32::from_str_radix(f, 16).unwrap())
                        .collect()
                })
                .collect();
            let Some(model) = &model else { continue };
            samples += 1;
            let ours = model.pose(layer, &state(kind, &sets));
            for (k, theirs) in theirs.iter().enumerate() {
                let pose = &ours[start + k];
                let mine: Vec<u32> = pose
                    .position
                    .iter()
                    .chain(&pose.rotation)
                    .chain(&pose.scale)
                    .map(|f| f.to_bits())
                    .collect();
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
