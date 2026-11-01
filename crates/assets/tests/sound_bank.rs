//! The bank `n3dsr-build` wrote, for the player's own game. Mojang-derived, so gitignored: passes
//! with a note when it hasn't been built.

use std::fs;
use std::path::Path;

use n3dsr_assets::adpcm::{FRAME_BYTES, PREDICTORS};
use n3dsr_assets::sound::{Bank, Clip, Target};

#[test]
fn every_clip_and_event_in_the_built_bank_holds_together() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/1.21.11/romfs");
    let (Ok(index), Ok(effects)) = (
        fs::read(root.join("sounds.bin")),
        fs::read(root.join("effects.bin")),
    ) else {
        println!("no built bank; run n3dsr-build");
        return;
    };
    let bank: Bank = postcard::from_bytes(&index).expect("sounds.bin doesn't parse");

    let mut end = 0usize;
    for clip in &bank.clips {
        match clip {
            Clip::Effect(effect) => {
                assert_eq!(effect.offset as usize, end, "effects aren't contiguous");
                end += effect.bytes();
                assert!(end <= effects.len());
                for channel in 0..effect.channels.len() {
                    let start = effect.offset as usize + channel * effect.channel_bytes();
                    let bytes = &effects[start..start + effect.channel_bytes()];
                    for frame in bytes.chunks(FRAME_BYTES) {
                        assert!(usize::from(frame[0] >> 4) < PREDICTORS, "a bad predictor");
                        assert!(frame[0] & 15 <= 12, "a bad scale");
                    }
                }
            }
            Clip::Stream(path) => assert!(root.join("music").join(path).is_file(), "{path}"),
        }
    }
    assert_eq!(end, effects.len(), "bytes in effects.bin nothing points at");

    assert!(bank.events.is_sorted_by(|a, b| a.name < b.name));
    for event in &bank.events {
        assert_eq!(
            event.weight,
            event.choices.iter().map(|c| c.weight).sum::<u32>()
        );
        for choice in &event.choices {
            match choice.target {
                Target::Clip(clip) => assert!((clip as usize) < bank.clips.len()),
                Target::Event(inner) => assert!((inner as usize) < bank.events.len()),
            }
        }
    }
}
