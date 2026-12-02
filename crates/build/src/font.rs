//! The default font from the pack stack (`font/default.json` and the definitions it refers to)
//! into `lcer_assets::font::Font`: each character's cell and advance, measured from the pictures as
//! the game measures them. Every pack's copy of a definition counts, the highest pack's first; the
//! first provider that has a character gives it.

use std::collections::BTreeMap;

use lcer_assets::font::{Font, Glyph, advance, inked_width};
use lcer_assets::image::Image;
use lcer_assets::stack::Stack;
use serde_json::Value as Json;

fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

struct Builder<'a> {
    stack: &'a Stack,
    font: Font,
    glyphs: BTreeMap<u32, Glyph>,
    spaces: BTreeMap<u32, f32>,
    notes: Vec<String>,
}

impl Builder<'_> {
    fn definition(&mut self, id: &str, depth: u32) -> Result<(), String> {
        if depth > 8 {
            return Err(format!("font {id}: references too deep"));
        }
        let (namespace, path) = split(id);
        let files = self
            .stack
            .read_stack(namespace, &format!("font/{path}.json"))
            .map_err(|e| e.to_string())?;
        for found in files.iter().rev() {
            let json: Json =
                serde_json::from_slice(&found.bytes).map_err(|e| format!("font {id}: {e}"))?;
            for provider in json["providers"].as_array().into_iter().flatten() {
                self.provider(provider, depth)?;
            }
        }
        Ok(())
    }

    fn provider(&mut self, p: &Json, depth: u32) -> Result<(), String> {
        match p["type"].as_str() {
            Some("reference") => {
                // The "force Unicode font" option is off: a reference for the uniform font only is skipped.
                if p["filter"]["uniform"].as_bool() == Some(true) {
                    return Ok(());
                }
                let id = p["id"]
                    .as_str()
                    .ok_or("a reference without an id")?
                    .to_string();
                self.definition(&id, depth + 1)
            }
            Some("space") => {
                for (c, a) in p["advances"].as_object().into_iter().flatten() {
                    if let (Some(c), Some(a)) = (c.chars().next(), a.as_f64()) {
                        let c = c as u32;
                        if !self.glyphs.contains_key(&c) {
                            self.spaces.entry(c).or_insert(a as f32);
                        }
                    }
                }
                Ok(())
            }
            Some("bitmap") => self.bitmap(p),
            Some(other) => {
                self.notes.push(format!("font provider {other} not read"));
                Ok(())
            }
            None => Err("a font provider without a type".into()),
        }
    }

    fn bitmap(&mut self, p: &Json) -> Result<(), String> {
        let file = p["file"].as_str().ok_or("a bitmap without a file")?;
        let (namespace, path) = split(file);
        let Some(found) = self
            .stack
            .read(namespace, &format!("textures/{path}"))
            .map_err(|e| e.to_string())?
        else {
            self.notes.push(format!("font picture {file} missing"));
            return Ok(());
        };
        let image = Image::decode_png(&found.bytes[..]).map_err(|e| format!("{file}: {e}"))?;
        let rows: Vec<Vec<char>> = p["chars"]
            .as_array()
            .ok_or("a bitmap without chars")?
            .iter()
            .map(|r| r.as_str().unwrap_or("").chars().collect())
            .collect();
        let (columns, row_count) = (rows.first().map_or(0, Vec::len) as u32, rows.len() as u32);
        if columns == 0 || row_count == 0 {
            return Ok(());
        }
        let (cell_w, cell_h) = (image.width / columns, image.height / row_count);
        let height = p["height"].as_i64().unwrap_or(8) as f32;
        let ascent = p["ascent"].as_i64().ok_or("a bitmap without an ascent")? as i16;
        let scale = height / cell_h as f32;
        let texture_id = format!("{namespace}:{}", path.strip_suffix(".png").unwrap_or(path));
        let texture = match self.font.textures.iter().position(|t| *t == texture_id) {
            Some(i) => i,
            None => {
                self.font.textures.push(texture_id);
                self.font.textures.len() - 1
            }
        } as u16;
        for (row, chars) in rows.iter().enumerate() {
            for (column, &c) in chars.iter().enumerate() {
                let code = c as u32;
                if code == 0 || self.glyphs.contains_key(&code) || self.spaces.contains_key(&code) {
                    continue;
                }
                let (x, y) = (column as u32 * cell_w, row as u32 * cell_h);
                let inked = inked_width(&image.rgba, image.width, (x, y, cell_w, cell_h), true);
                self.glyphs.insert(
                    code,
                    Glyph {
                        texture,
                        x: x as u16,
                        y: y as u16,
                        width: cell_w as u16,
                        height: cell_h as u16,
                        scale,
                        advance: advance(inked, scale),
                        ascent,
                    },
                );
            }
        }
        Ok(())
    }
}

/// The default font, and notes on what wasn't read.
pub fn build(stack: &Stack) -> Result<(Font, Vec<String>), String> {
    let mut builder = Builder {
        stack,
        font: Font::default(),
        glyphs: BTreeMap::new(),
        spaces: BTreeMap::new(),
        notes: Vec::new(),
    };
    builder.definition("minecraft:default", 0)?;
    let mut font = builder.font;
    font.glyphs = builder.glyphs.into_iter().collect();
    font.spaces = builder.spaces.into_iter().collect();
    Ok((font, builder.notes))
}
