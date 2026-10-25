//! Skin processing against the game's own (`./gradlew skinVectors` in `mod/`): noise skins, old
//! (64×32) and new, through the game's skin downloader and through `skin::process_skin`. Passes
//! with a note when the vectors are absent.

use n3dsr_assets::image::Image;
use n3dsr_assets::skin::process_skin;

const VECTORS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/vectors/skin.txt"
);

/// `rrggbbaa` words as an image `width` wide.
fn image(words: &str, width: u32) -> Image {
    let rgba: Vec<u8> = words
        .split(' ')
        .flat_map(|word| {
            (0..4).map(move |i| u8::from_str_radix(&word[i * 2..i * 2 + 2], 16).unwrap())
        })
        .collect();
    Image {
        width,
        height: rgba.len() as u32 / 4 / width,
        rgba,
    }
}

#[test]
fn skins_are_processed_as_the_game_processes_them() {
    let Ok(text) = std::fs::read_to_string(VECTORS) else {
        eprintln!("no vectors at {VECTORS}: run `./gradlew skinVectors` in mod/ to compare");
        return;
    };
    let mut lines = text.lines();
    let mut skins = 0;
    while let Some(header) = lines.next() {
        let input = image(lines.next().unwrap(), 64);
        let expected = image(lines.next().unwrap(), 64);
        let made = process_skin(input).unwrap();
        assert_eq!(made, expected, "{header}");
        skins += 1;
    }
    assert_eq!(skins, 12);
}
