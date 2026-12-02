//! The game's text font as data (DESIGN.md §13, 2026-12-02): which picture each character is cut
//! from and how far it advances, as the font definitions (`font/default.json` and what it refers to)
//! and the pictures give it. `lcer-build` writes `font.bin`; the app draws text from it with the
//! converted font textures. Only the bitmap and space providers are read (not unifont's fallback).

use serde::{Deserialize, Serialize};

/// Where a character's picture is: a cell of one of the font's textures.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Glyph {
    /// Index into [`Font::textures`].
    pub texture: u16,
    /// The cell, in the texture's pixels.
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    /// Texture pixels to text pixels (the provider's height over the cell's).
    pub scale: f32,
    /// How far the next character starts, in text pixels.
    pub advance: f32,
    /// How far the picture's top is above the baseline, in text pixels.
    pub ascent: i16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Font {
    /// The textures glyphs are cut from, by id (`minecraft:font/ascii`).
    pub textures: Vec<String>,
    /// By character, sorted.
    pub glyphs: Vec<(u32, Glyph)>,
    /// Characters that are only a gap (the space), and their advance.
    pub spaces: Vec<(u32, f32)>,
}

/// What a character is in a font.
pub enum Shape<'a> {
    Picture(&'a Glyph),
    Gap(f32),
}

impl Font {
    pub fn from_bytes(bytes: &[u8]) -> Result<Font, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    pub fn get(&self, c: char) -> Option<Shape<'_>> {
        let c = c as u32;
        if let Some(&(_, advance)) = self.spaces.iter().find(|(s, _)| *s == c) {
            return Some(Shape::Gap(advance));
        }
        self.glyphs
            .binary_search_by_key(&c, |(k, _)| *k)
            .ok()
            .map(|i| Shape::Picture(&self.glyphs[i].1))
    }

    /// How wide `text` is in text pixels (characters the font lacks count nothing).
    pub fn width(&self, text: &str) -> f32 {
        text.chars()
            .map(|c| match self.get(c) {
                Some(Shape::Picture(g)) => g.advance,
                Some(Shape::Gap(a)) => a,
                None => 0.0,
            })
            .sum()
    }
}

/// `BitmapProvider.getActualGlyphWidth`: one past the rightmost column of the cell with anything in
/// it (alpha, or brightness for a picture without alpha), 0 for an empty cell. `rgba` is the whole
/// picture, `width` its width in pixels.
pub fn inked_width(rgba: &[u8], width: u32, cell: (u32, u32, u32, u32), has_alpha: bool) -> u32 {
    let (cx, cy, cw, ch) = cell;
    for column in (0..cw).rev() {
        for row in 0..ch {
            let at = (((cy + row) * width + cx + column) * 4) as usize;
            let ink = if has_alpha {
                rgba[at + 3]
            } else {
                // Luminance of an opaque picture: any non-black pixel.
                rgba[at].max(rgba[at + 1]).max(rgba[at + 2])
            };
            if ink != 0 {
                return column + 1;
            }
        }
    }
    0
}

/// A glyph's advance from its inked width (`(int)(0.5 + width * scale) + 1`).
pub fn advance(inked: u32, scale: f32) -> f32 {
    ((0.5 + f64::from(inked) * f64::from(scale)) as i32 + 1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glyph_is_as_wide_as_its_ink_plus_a_gap() {
        // An 8 by 8 cell with ink in columns 0 to 4.
        let mut rgba = vec![0u8; 16 * 8 * 4];
        for y in 0..8 {
            for x in 0..5 {
                rgba[((y * 16 + x) * 4 + 3) as usize] = 255;
            }
        }
        assert_eq!(inked_width(&rgba, 16, (0, 0, 8, 8), true), 5);
        assert_eq!(inked_width(&rgba, 16, (8, 0, 8, 8), true), 0);
        assert_eq!(advance(5, 1.0), 6.0);
        // A double-size sheet scaled to 8 high: 10 inked texture pixels are 5 text pixels.
        assert_eq!(advance(10, 0.5), 6.0);
    }
}
