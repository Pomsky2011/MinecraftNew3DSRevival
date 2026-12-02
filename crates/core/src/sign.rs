//! Signs' text as a world saves it (DESIGN.md §13, 2026-12-02): a block entity of the chunk with a
//! front and a back, each four lines of text components, a dye colour and whether the text glows;
//! and the colours the game draws the text in.

use crate::nbt::{Compound, Tag};

/// One side of a sign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignText {
    /// The four lines as plain text (styles inside a line aren't kept).
    pub lines: [String; 4],
    /// The dye it was coloured with (`black` unless dyed).
    pub colour: String,
    pub glowing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sign {
    pub front: SignText,
    pub back: SignText,
    /// Waxed signs can't be edited.
    pub waxed: bool,
}

/// A text component as plain text: a string is itself; a compound is its `text` (or, for a
/// translation, its fallback or key) and then its `extra`; a list is its parts in order.
pub fn plain(tag: &Tag) -> String {
    let mut out = String::new();
    gather(tag, &mut out);
    out
}

fn gather(tag: &Tag, out: &mut String) {
    if let Some(s) = tag.as_str() {
        out.push_str(s);
    } else if let Some(list) = tag.as_list() {
        for part in list {
            gather(part, out);
        }
    } else if let Some(c) = tag.as_compound() {
        if let Some(text) = c.get("text").and_then(Tag::as_str) {
            out.push_str(text);
        } else if let Some(key) = c.get("translate").and_then(Tag::as_str) {
            out.push_str(c.get("fallback").and_then(Tag::as_str).unwrap_or(key));
        }
        if let Some(extra) = c.get("extra") {
            gather(extra, out);
        }
    }
}

impl SignText {
    fn from_nbt(c: &Compound) -> SignText {
        let mut lines: [String; 4] = Default::default();
        if let Some(messages) = c.get("messages").and_then(Tag::as_list) {
            for (line, message) in lines.iter_mut().zip(messages) {
                *line = plain(message);
            }
        }
        SignText {
            lines,
            colour: c
                .get("color")
                .and_then(Tag::as_str)
                .unwrap_or("black")
                .to_owned(),
            glowing: c
                .get("has_glowing_text")
                .and_then(Tag::as_i64)
                .is_some_and(|b| b != 0),
        }
    }

    /// Whether any line has text.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(String::is_empty)
    }
}

impl Sign {
    /// A sign's block entity compound (`minecraft:sign` or `minecraft:hanging_sign`).
    pub fn from_nbt(c: &Compound) -> Option<Sign> {
        let id = c.get("id").and_then(Tag::as_str)?;
        if id != "minecraft:sign" && id != "minecraft:hanging_sign" {
            return None;
        }
        let side = |key| {
            c.get(key)
                .and_then(Tag::as_compound)
                .map_or_else(SignText::default, SignText::from_nbt)
        };
        Some(Sign {
            front: side("front_text"),
            back: side("back_text"),
            waxed: c
                .get("is_waxed")
                .and_then(Tag::as_i64)
                .is_some_and(|b| b != 0),
        })
    }
}

/// The block entities of a chunk (its `rest`): each one's position and compound.
pub fn block_entities(chunk_rest: &Compound) -> impl Iterator<Item = ((i32, i32, i32), &Compound)> {
    chunk_rest
        .get("block_entities")
        .and_then(Tag::as_list)
        .unwrap_or(&[])
        .iter()
        .filter_map(|t| {
            let c = t.as_compound()?;
            let at = |k| c.get(k).and_then(Tag::as_i64).map(|v| v as i32);
            Some(((at("x")?, at("y")?, at("z")?), c))
        })
}

/// The colour a sign's text is drawn in, ARGB, from its dye's text colour: dimmed to four tenths,
/// unless it glows; glowing black is a pale cream instead (`AbstractSignRenderer`). The outline a
/// glowing text gets is the dimmed colour.
pub fn text_colours(dye_text: u32, glowing: bool, is_black: bool) -> (u32, u32) {
    let dim = if is_black && glowing {
        0xFFF0_EBCC
    } else {
        scale_rgb(dye_text, 0.4)
    };
    if glowing { (dye_text, dim) } else { (dim, 0) }
}

/// `ARGB.scaleRGB`: each colour channel times `f`, truncated; alpha kept.
fn scale_rgb(argb: u32, f: f32) -> u32 {
    let channel = |shift: u32| (((argb >> shift) & 0xFF) as f32 * f).clamp(0.0, 255.0) as u32;
    (argb & 0xFF00_0000) | channel(16) << 16 | channel(8) << 8 | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Tag {
        Tag::String(v.to_owned())
    }

    #[test]
    fn components_flatten_to_their_text() {
        assert_eq!(plain(&s("Hello")), "Hello");
        let styled = Tag::Compound(Compound(vec![
            ("text".into(), s("Hi ")),
            ("color".into(), s("red")),
            ("extra".into(), Tag::List(8, vec![s("there")])),
        ]));
        assert_eq!(plain(&styled), "Hi there");
        assert_eq!(plain(&Tag::List(8, vec![s("a"), s("b")])), "ab");
    }

    #[test]
    fn a_saved_sign_reads_back() {
        let side = |lines: [&str; 4], colour: &str, glow: i8| {
            Tag::Compound(Compound(vec![
                (
                    "messages".into(),
                    Tag::List(8, lines.iter().map(|l| s(l)).collect()),
                ),
                ("color".into(), s(colour)),
                ("has_glowing_text".into(), Tag::Byte(glow)),
            ]))
        };
        let nbt = Compound(vec![
            ("id".into(), s("minecraft:sign")),
            (
                "front_text".into(),
                side(["one", "", "three", ""], "red", 1),
            ),
            ("back_text".into(), side(["", "", "", ""], "black", 0)),
            ("is_waxed".into(), Tag::Byte(0)),
        ]);
        let sign = Sign::from_nbt(&nbt).unwrap();
        assert_eq!(sign.front.lines, ["one", "", "three", ""].map(String::from));
        assert_eq!(
            (sign.front.colour.as_str(), sign.front.glowing),
            ("red", true)
        );
        assert!(sign.back.is_empty() && !sign.waxed);
    }

    #[test]
    fn plain_text_is_dimmed_and_glowing_black_is_cream() {
        // Black's text colour is 0xff000000: dimmed it stays black.
        assert_eq!(text_colours(0xFF00_0000, false, true), (0xFF00_0000, 0));
        assert_eq!(
            text_colours(0xFF00_0000, true, true),
            (0xFF00_0000, 0xFFF0_EBCC)
        );
        // 255 * 0.4 = 102 (0x66).
        assert_eq!(text_colours(0xFFFF_FFFF, false, false).0, 0xFF66_6666);
    }
}
