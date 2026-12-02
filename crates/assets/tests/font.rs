//! The default font as `lcer-build` reads it from the pack stack (`romfs/font.bin`, Mojang-derived
//! and gitignored; without it the test says so and passes): the advances everyone knows from the
//! game's text.

use lcer_assets::font::{Font, Shape};

const ROMFS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11/romfs");

#[test]
fn ascii_advances_are_the_games() {
    let Ok(bytes) = std::fs::read(format!("{ROMFS}/font.bin")) else {
        eprintln!("note: no font.bin in {ROMFS}; run lcer-build");
        return;
    };
    let font = Font::from_bytes(&bytes).unwrap();
    let advance = |c| match font.get(c) {
        Some(Shape::Picture(g)) => g.advance,
        Some(Shape::Gap(a)) => a,
        None => panic!("{c:?} missing"),
    };
    for (c, a) in [
        ('A', 6.0),
        ('i', 2.0),
        ('l', 3.0),
        (' ', 4.0),
        ('1', 6.0),
        (':', 2.0),
        (',', 2.0),
        ('t', 4.0),
    ] {
        assert_eq!(advance(c), a, "{c:?}");
    }
    assert_eq!(font.width("X: 3136"), 6.0 + 2.0 + 4.0 + 4.0 * 6.0);
    let Some(Shape::Picture(a)) = font.get('A') else {
        unreachable!()
    };
    assert_eq!(
        font.textures[usize::from(a.texture)],
        "minecraft:font/ascii"
    );
}
