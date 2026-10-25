//! Keyframe animations (`AnimationDefinition`), played as the game's `KeyframeAnimation` plays
//! them. The arithmetic keeps the game's order of operations, unfused: `animation_vanilla.rs`
//! checks it bit for bit.

use n3dsr_assets::entitymodel::{Animation, Channel, Interpolation, Layer, Target};

use crate::{PartPose, find};

/// Adds `animation` at `millis` milliseconds in, `scale` strong, to `poses` (the layer's parts',
/// in order), as `KeyframeAnimation.apply(long, float)` does. Parts it names that the layer lacks
/// are skipped (the game refuses such an animation when it bakes it).
pub fn apply(
    animation: &Animation,
    layer: &Layer,
    millis: i64,
    scale: f32,
    poses: &mut [PartPose],
) {
    let mut seconds = millis as f32 / 1000.0;
    if animation.looping {
        seconds %= animation.length;
    }
    for channel in &animation.channels {
        let Some(part) = find(layer, &channel.bone) else {
            continue;
        };
        let value = sample(channel, seconds, scale);
        let pose = &mut poses[part];
        let target = match channel.target {
            Target::Position => &mut pose.position,
            Target::Rotation => &mut pose.rotation,
            Target::Scale => &mut pose.scale,
        };
        for k in 0..3 {
            target[k] += value[k];
        }
    }
}

/// As a model plays one from its entity's `AnimationState` (`apply(state, ageInTicks, speed)`):
/// if it's started (`start`, the tick it started on), `(ageInTicks − start) × 50` ms in, sped up
/// by `speed`, at full strength.
pub fn play(
    animation: &Animation,
    layer: &Layer,
    start: Option<i32>,
    age_in_ticks: f32,
    speed: f32,
    poses: &mut [PartPose],
) {
    if let Some(start) = start {
        let millis = ((age_in_ticks - start as f32) * 50.0) as i64;
        apply(
            animation,
            layer,
            ((millis as f32) * speed) as i64,
            1.0,
            poses,
        );
    }
}

/// As a model plays one along its walk (`applyWalk`): `walked × 50 × rate` ms in, as strong as
/// `speed × strength` up to full.
pub fn walk(
    animation: &Animation,
    layer: &Layer,
    walked: f32,
    speed: f32,
    rate: f32,
    strength: f32,
    poses: &mut [PartPose],
) {
    let millis = (walked * 50.0 * rate) as i64;
    apply(
        animation,
        layer,
        millis,
        n3dsr_core::mth::java_min(speed * strength, 1.0),
        poses,
    );
}

/// Its first frame, held (`applyStatic`).
pub fn hold(animation: &Animation, layer: &Layer, poses: &mut [PartPose]) {
    apply(animation, layer, 0, 1.0, poses);
}

/// The channel's value `seconds` in, times `scale` (`KeyframeAnimation.Entry.apply`).
pub fn sample(channel: &Channel, seconds: f32, scale: f32) -> [f32; 3] {
    let frames = &channel.keyframes;
    // The first keyframe at or after this time (`Mth.binarySearch`), then the one before it.
    let after = frames.partition_point(|k| seconds > k.time);
    let i = after.saturating_sub(1);
    let j = (i + 1).min(frames.len() - 1);
    let progress = if j != i {
        ((seconds - frames[i].time) / (frames[j].time - frames[i].time)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    match frames[j].interpolation {
        Interpolation::Linear => {
            let (from, to) = (frames[i].post, frames[j].pre);
            // JOML's lerp: fma(to - from, t, from), unfused as the game runs it.
            [0, 1, 2].map(|k| ((to[k] - from[k]) * progress + from[k]) * scale)
        }
        Interpolation::CatmullRom => {
            let p0 = frames[i.saturating_sub(1)].post;
            let (p1, p2) = (frames[i].post, frames[j].post);
            let p3 = frames[(j + 1).min(frames.len() - 1)].post;
            [0, 1, 2].map(|k| catmull_rom(progress, p0[k], p1[k], p2[k], p3[k]) * scale)
        }
    }
}

/// `Mth.catmullrom`, in its order of operations.
fn catmull_rom(t: f32, p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t)
}

#[cfg(test)]
mod tests {
    use n3dsr_assets::entitymodel::EntityModels;

    use super::*;
    use crate::rest;

    #[test]
    fn plays_keyframes_as_the_game_does() {
        let mut models = EntityModels::parse(
            "layer a:frog#main\npart - 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n\
             part /body 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n\
             part /body/head 0 0 0 0 0 0 3f800000 3f800000 3f800000 true\n",
        )
        .unwrap();
        // 1 s long, looping: head rotation x from 0 to 2 (linear) by 0.5 s, then held.
        models
            .add_animations(
                "animation a.nod 3f800000 true\non a:frog#main\nchannel head rotation\n\
                 keyframe 0 0 0 0 0 0 0 linear\nkeyframe 3f000000 40000000 0 0 40000000 0 0 linear\n",
            )
            .unwrap();
        let layer = &models.layers[0];
        assert_eq!(find(layer, "head"), Some(2));
        let at = |millis| {
            let mut poses = rest(layer);
            apply(&models.animations[0], layer, millis, 1.0, &mut poses);
            poses[2].rotation[0]
        };
        assert_eq!(at(0), 0.0);
        assert_eq!(at(250), 1.0);
        assert_eq!(at(500), 2.0);
        assert_eq!(at(900), 2.0);
        // Looping: 1.25 s is 0.25 s.
        assert_eq!(at(1250), 1.0);
    }
}
