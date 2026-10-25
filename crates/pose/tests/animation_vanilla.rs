//! Our keyframe animation player against the game's own (DESIGN.md §3.8, §11.2): every animation
//! at a range of times and strengths, every part's pose afterwards, floats as raw bits. Vectors
//! written by `mod/`'s `./gradlew animationVectors` into the gitignored `assets/`. Without them
//! there's nothing to compare, and the test says so.

use std::fs;

use n3dsr_assets::entitymodel::EntityModels;
use n3dsr_pose::{keyframe, rest};

const VECTORS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/vectors/animations"
);

fn bits(field: &str) -> u32 {
    u32::from_str_radix(field, 16).unwrap()
}

#[test]
fn plays_as_the_game_does() {
    let Ok(poses) = fs::read_to_string(format!("{VECTORS}/poses.txt")) else {
        eprintln!("no vectors at {VECTORS}: run `./gradlew animationVectors` in mod/ to compare");
        return;
    };
    let mut models =
        EntityModels::parse(&fs::read_to_string(format!("{VECTORS}/geometry.txt")).unwrap())
            .unwrap();
    models
        .add_animations(&fs::read_to_string(format!("{VECTORS}/animations.txt")).unwrap())
        .unwrap();

    let (mut plays, mut failures) = (0, Vec::new());
    let mut lines = poses.lines().peekable();
    while let Some(line) = lines.next() {
        let [_, label, layer, millis, scale] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("not a play: {line}");
        };
        let animation = models.animations.iter().find(|a| a.label == label).unwrap();
        let index = models.layers.iter().position(|l| l.id == layer).unwrap();
        assert!(
            animation.layers.contains(&(index as u32)),
            "{label} isn't on {layer}"
        );
        let layer = &models.layers[index];
        let mut ours = rest(layer);
        keyframe::apply(
            animation,
            layer,
            millis.parse().unwrap(),
            f32::from_bits(bits(scale)),
            &mut ours,
        );
        plays += 1;
        for (part, pose) in ours.iter().enumerate() {
            let line = lines.next().unwrap().strip_prefix("pose ").unwrap();
            let mut fields: Vec<&str> = line.split(' ').collect();
            let skipped = fields.pop().unwrap() == "true";
            let shown = fields.pop().unwrap() == "true";
            let mut theirs: Vec<u32> = fields.into_iter().map(bits).collect();
            theirs.extend([shown as u32, skipped as u32]);
            let mut mine: Vec<u32> = pose
                .position
                .iter()
                .chain(&pose.rotation)
                .chain(&pose.scale)
                .map(|f| f.to_bits())
                .collect();
            mine.extend([pose.visible as u32, pose.skip_draw as u32]);
            if mine != theirs {
                failures.push(format!(
                    "{label} on {} at {millis} ms ×{}: part {} differs",
                    layer.id,
                    f32::from_bits(bits(scale)),
                    layer.parts[part].path
                ));
            }
        }
    }
    assert!(plays > 0, "no plays in the vectors");
    assert!(
        failures.is_empty(),
        "{} part poses differ over {plays} plays, e.g.:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    eprintln!("{plays} plays pose every part as the game does");
}
