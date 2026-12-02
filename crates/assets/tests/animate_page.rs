//! Playing a built atlas's animated sprites in place never changes a texel outside their own
//! slots, at any mip level, in what the GPU is sent: every animated sprite of every page of the
//! blocks atlas `lcer-build` last wrote is stepped through all its frames and back, the uploads
//! applied to a copy of the page as the client applies them to the texture. Without a build there's
//! nothing to replay, and the test says so.

use std::fs;

use lcer_assets::animate::PageAnim;
use lcer_assets::pica::texel_index;

const ROMFS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");

#[test]
fn animating_touches_only_the_animated_slots() {
    let Ok(index) = fs::read(format!("{ROMFS}/atlases/blocks.json")) else {
        eprintln!("No atlas at {ROMFS}: run lcer-build to replay its animations.");
        return;
    };
    let index: serde_json::Value = serde_json::from_slice(&index).unwrap();
    let mut checked = 0;
    for (p, page) in index["pages"].as_array().unwrap().iter().enumerate() {
        let (width, height) = (
            page["width"].as_u64().unwrap() as u32,
            page["height"].as_u64().unwrap() as u32,
        );
        let file = fs::read(format!("{ROMFS}/atlases/blocks-{p}.bin")).unwrap();
        let body = file[10..].to_vec();
        let mut anim = PageAnim::new(body.clone(), width, height).unwrap();
        // The levels' offsets, as the page lays them out.
        let mut offsets = Vec::new();
        let mut offset = 0;
        for level in 0.. {
            let (w, h) = (width >> level, height >> level);
            if offset >= body.len() || w < 8 || h < 8 {
                break;
            }
            offsets.push((offset, w, h));
            offset += (w * h * 2) as usize;
        }
        let mut sprites = Vec::new();
        for sprite in index["sprites"].as_array().unwrap() {
            if sprite["page"].as_u64() != Some(p as u64) || sprite["animation"].is_null() {
                continue;
            }
            let frames: Vec<[u32; 2]> = sprite["frames"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    let at = f[1].as_array().unwrap();
                    [
                        at[0].as_u64().unwrap() as u32,
                        at[1].as_u64().unwrap() as u32,
                    ]
                })
                .collect();
            let (w, h) = (
                sprite["width"].as_u64().unwrap() as u32,
                sprite["height"].as_u64().unwrap() as u32,
            );
            let slot = anim.add(w, h, frames[0]);
            sprites.push((
                sprite["id"].as_str().unwrap().to_owned(),
                slot,
                w,
                h,
                frames,
            ));
        }
        if sprites.is_empty() {
            continue;
        }
        // What the GPU holds: the page, then every upload laid over it.
        let mut gpu = body.clone();
        let steps = sprites.iter().map(|s| s.4.len()).max().unwrap();
        for step in 0..=steps {
            for (_, slot, _, _, frames) in &sprites {
                anim.show(*slot, frames[step % frames.len()]);
            }
            for upload in anim.take_uploads(64 * 1024, 32) {
                let at = offsets[upload.level].0 + upload.offset;
                gpu[at..at + upload.len].copy_from_slice(anim.bytes(&upload));
            }
            // After its uploads, the GPU holds exactly what the animator does, slots and all.
            for (level, &(start, w, _)) in offsets.iter().enumerate() {
                let (ours, _) = anim.level(level);
                if let Some(i) = ours
                    .iter()
                    .zip(&gpu[start..start + ours.len()])
                    .position(|(a, b)| a != b)
                {
                    let (x, y) = lcer_assets::pica::texel_position(w, i / 2);
                    panic!(
                        "page {p} step {step}: level {level} texel ({x}, {y}) [({}, {}) at level 0] wasn't uploaded",
                        x << level,
                        y << level
                    );
                }
            }
        }
        // Every texel outside the slots must be as built.
        let mut wrong = Vec::new();
        for (level, &(start, w, h)) in offsets.iter().enumerate() {
            for y in 0..h {
                for x in 0..w {
                    let inside = sprites.iter().any(|(_, _, sw, sh, frames)| {
                        let [fx, fy] = frames[0];
                        let (fx, fy, sw, sh) = (fx >> level, fy >> level, sw >> level, sh >> level);
                        x >= fx && x < fx + sw && y >= fy && y < fy + sh
                    });
                    if inside {
                        continue;
                    }
                    let at = start + texel_index(w, x, y) * 2;
                    if gpu[at..at + 2] != body[at..at + 2] && wrong.len() < 10 {
                        wrong.push(format!(
                            "page {p} level {level} texel ({x}, {y}) [({}, {}) at level 0]",
                            x << level,
                            y << level
                        ));
                    }
                    checked += 1;
                }
            }
        }
        for w in &wrong {
            eprintln!("  {w}");
        }
        assert!(
            wrong.is_empty(),
            "animating page {p} changed texels outside its slots"
        );
    }
    eprintln!("{checked} texels outside animated slots unchanged");
}
