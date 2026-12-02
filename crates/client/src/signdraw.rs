//! Signs' text in the world (DESIGN.md §13, 2026-12-02): each line laid out in the game's font where
//! the game's sign renderer puts it (the slots recorded in `block_entities.bin`), centred, cut to the
//! sign's line width, in the sign's dye colour, dimmed unless it glows; glowing text is lit fully and
//! outlined. The quads go into the section's mesh with the rest of the sign.

use lcer_assets::blockentity::{Shape, Table, TextSlot};
use lcer_assets::font::{Font, Shape as Glyph};
use lcer_core::sign::{Sign, SignText, text_colours};

use crate::viewer::Vertex;

/// One glyph's corners in the text's own pixels (y down) and its UV rectangle on its page.
pub struct GlyphQuad {
    pub page: u16,
    pub rect: [f32; 4],
    pub uv: [f32; 4],
}

/// The part of `line` the game shows on one line of a sign `max` text pixels wide: up to the last
/// space before it overflows, or, without one, the last character that fits (`StringSplitter`).
pub fn first_line<'a>(font: &Font, line: &'a str, max: f32) -> &'a str {
    let (mut width, mut space) = (0.0, None);
    for (i, c) in line.char_indices() {
        width += font.width(&line[i..i + c.len_utf8()]);
        if width > max {
            return &line[..space.unwrap_or(i)];
        }
        if c == ' ' {
            space = Some(i);
        }
    }
    line
}

/// The glyphs of `text` starting at (`x`, `y`), the top of a line, in text pixels.
pub fn glyphs(
    font: &Font,
    pages: &[Option<(u32, u32)>],
    text: &str,
    x: f32,
    y: f32,
) -> Vec<GlyphQuad> {
    let mut out = Vec::new();
    let mut at = x;
    for c in text.chars() {
        match font.get(c) {
            Some(Glyph::Gap(a)) => at += a,
            Some(Glyph::Picture(g)) => {
                if let Some(Some((pw, ph))) = pages.get(usize::from(g.texture)) {
                    let (pw, ph) = (*pw as f32, *ph as f32);
                    let (w, h) = (f32::from(g.width) * g.scale, f32::from(g.height) * g.scale);
                    let top = y + 7.0 - f32::from(g.ascent);
                    let (gx, gy) = (f32::from(g.x), f32::from(g.y));
                    out.push(GlyphQuad {
                        page: g.texture,
                        rect: [at, top, at + w, top + h],
                        uv: [
                            gx / pw,
                            1.0 - gy / ph,
                            (gx + f32::from(g.width)) / pw,
                            1.0 - (gy + f32::from(g.height)) / ph,
                        ],
                    });
                }
                at += g.advance;
            }
            None => {}
        }
    }
    out
}

/// Where a point of a line's text lands, in blocks from the sign's block corner; `z` lifts it off
/// the sign (in text pixels, toward whoever reads it).
fn place(slot: &TextSlot, x: f32, y: f32, z: f32) -> [f32; 3] {
    let m = &slot.matrix;
    std::array::from_fn(|row| m[0][row] * x + m[1][row] * y + m[2][row] * z + m[3][row])
}

/// How far glowing text sits in front of its outline, in text pixels: the outline's shifted
/// copies and the text don't rasterise to the same depths, so at the same depth they flicker.
const OVER_OUTLINE: f32 = 0.25;

/// The vertices of a sign's text, each run by font page: six a glyph, both windings (the board
/// hides the back of the text, and the pose flips which way it winds). `corner` is the sign's
/// block corner in the mesh's coordinates; `light` the sign's (block, sky).
pub fn sign_vertices(
    font: &Font,
    pages: &[Option<(u32, u32)>],
    table: &Table,
    shape: &Shape,
    sign: &Sign,
    corner: [f32; 3],
    light: (u8, u8),
    out: &mut Vec<(u16, Vertex)>,
) {
    let Some([max, _]) = shape.sign_box else {
        return;
    };
    for (side, slots) in [&sign.front, &sign.back]
        .into_iter()
        .zip(shape.texts.chunks(4))
    {
        side_vertices(
            font,
            pages,
            table,
            side,
            slots,
            f32::from(max),
            corner,
            light,
            out,
        );
    }
}

fn side_vertices(
    font: &Font,
    pages: &[Option<(u32, u32)>],
    table: &Table,
    side: &SignText,
    slots: &[TextSlot],
    max: f32,
    corner: [f32; 3],
    light: (u8, u8),
    out: &mut Vec<(u16, Vertex)>,
) {
    if side.is_empty() {
        return;
    }
    let dye = table
        .dyes
        .iter()
        .find(|d| d.name == side.colour)
        .map_or(0xFF00_0000, |d| d.text);
    let (colour, outline) = text_colours(dye, side.glowing, side.colour == "black");
    // Glowing text is lit as if in full light.
    let (block, sky) = if side.glowing { (15, 15) } else { light };
    let code = f32::from(block) * 16.0 + f32::from(sky);
    let rgb = |c: u32| [(c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF].map(|v| v as f32 / 255.0);
    for (line, slot) in side.lines.iter().zip(slots) {
        let shown = first_line(font, line, max);
        // The game centres by whole pixels: -(width / 2) in integers.
        let x = (-(font.width(shown) as i32) / 2) as f32 + slot.x;
        let quads = glyphs(font, pages, shown, x, slot.y);
        // The outline first, a pixel out each of eight ways, so the text lands over it.
        let mut passes: Vec<([f32; 3], u32)> = Vec::new();
        if side.glowing {
            for dx in [-1.0, 0.0, 1.0] {
                for dy in [-1.0, 0.0, 1.0] {
                    if dx != 0.0 || dy != 0.0 {
                        passes.push(([dx, dy, 0.0], outline));
                    }
                }
            }
        }
        let lift = if side.glowing { OVER_OUTLINE } else { 0.0 };
        passes.push(([0.0, 0.0, lift], colour));
        for ([dx, dy, dz], c) in passes {
            let [r, g, b] = rgb(c);
            for q in &quads {
                let [x0, y0, x1, y1] = q.rect;
                let [u0, v0, u1, v1] = q.uv;
                let corners = [
                    ([x0 + dx, y0 + dy], [u0, v0]),
                    ([x0 + dx, y1 + dy], [u0, v1]),
                    ([x1 + dx, y1 + dy], [u1, v1]),
                    ([x1 + dx, y0 + dy], [u1, v0]),
                ];
                let vertex = |i: usize| {
                    let ([x, y], uv) = corners[i];
                    let p = place(slot, x, y, dz);
                    Vertex {
                        position: [p[0] + corner[0], p[1] + corner[1], p[2] + corner[2]],
                        uv,
                        colour: [r, g, b, code],
                    }
                };
                for i in [0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2] {
                    out.push((q.page, vertex(i)));
                }
            }
        }
    }
}
