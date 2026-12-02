//! Signs' text as a world saves it (DESIGN.md §13, 2026-12-02): a block entity of the chunk with a
//! front and a back, each four lines of text components, a dye colour and whether the text glows;
//! and the colours the game draws the text in.

use crate::block::{BlockTable, StateId};
use crate::mth::{atan2, wrap_degrees};
use crate::nbt::{Compound, Tag};
use crate::shapes::ShapeTable;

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

/// Which way a sign's front faces, in the game's degrees (south 0, west 90): its `rotation` in
/// sixteenths of a turn, or its `facing`.
pub fn y_rotation(table: &BlockTable, state: StateId) -> Option<f32> {
    if let Some(r) = table.property(state, "rotation") {
        return Some(r.parse::<u8>().ok()? as f32 * 22.5);
    }
    Some(match table.property(state, "facing")? {
        "south" => 0.0,
        "west" => 90.0,
        "north" => 180.0,
        "east" => 270.0,
        _ => return None,
    })
}

/// Where a sign's hitbox is centred in its block: the middle of a wall sign's shape (it hangs on one
/// side), the block's middle for the rest.
fn hitbox_centre(table: &BlockTable, shapes: &ShapeTable, state: StateId) -> [f64; 3] {
    let name = table.name(table.block_of(state));
    if name.ends_with("_wall_sign") {
        let boxes = shapes.outline(state, 0, 0);
        if let Some(first) = boxes.first() {
            let mut b = *first;
            for other in boxes.iter() {
                for i in 0..3 {
                    b[i] = b[i].min(other[i]);
                    b[i + 3] = b[i + 3].max(other[i + 3]);
                }
            }
            return [0, 1, 2].map(|i| (b[i] + b[i + 3]) * 0.5);
        }
    }
    [0.5; 3]
}

/// Whether a player standing at (`x`, `z`) faces the sign's front (`SignBlockEntity.isFacingFrontText`):
/// the way from the hitbox's centre to them (by the game's own `Mth.atan2`) within a quarter turn of
/// the way the front faces.
pub fn faces_front(
    table: &BlockTable,
    shapes: &ShapeTable,
    state: StateId,
    pos: (i32, i32, i32),
    (x, z): (f64, f64),
) -> bool {
    let Some(rotation) = y_rotation(table, state) else {
        return false;
    };
    let centre = hitbox_centre(table, shapes, state);
    let d = x - (f64::from(pos.0) + centre[0]);
    let e = z - (f64::from(pos.2) + centre[2]);
    let toward = (atan2(e, d) * 180.0 / f64::from(std::f32::consts::PI)) as f32 - 90.0;
    wrap_degrees(toward - rotation).abs() <= 90.0
}

/// What using a sign does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// The held item changes it: the sign as it becomes, and the sound it makes.
    Apply(Box<Sign>, &'static str),
    /// Opens the text of the front (or back) to edit.
    Edit { front: bool },
    /// It's waxed: nothing but a sound.
    Waxed,
}

/// Using a sign holding `held` (an item id) from its front or back side (`SignBlock.useItemOn`, then
/// `useWithoutItem`): a dye recolours the side's text, an ink sac or glow ink sac turns its glow off
/// or on, a honeycomb waxes it, if that changes anything (and, but for wax, if the side has text);
/// otherwise the side is opened to edit, unless the sign is waxed.
pub fn use_sign(sign: &Sign, front: bool, held: Option<&str>) -> Use {
    if !sign.waxed {
        let side = if front { &sign.front } else { &sign.back };
        let mut changed = sign.clone();
        let target = if front {
            &mut changed.front
        } else {
            &mut changed.back
        };
        let sound = match held.map(|h| h.trim_start_matches("minecraft:")) {
            Some("honeycomb") => {
                changed.waxed = true;
                Some("minecraft:item.honeycomb.wax_on")
            }
            Some(dye) if dye.ends_with("_dye") && !side.is_empty() => {
                target.colour = dye.trim_end_matches("_dye").to_owned();
                Some("minecraft:item.dye.use")
            }
            Some("ink_sac") if !side.is_empty() => {
                target.glowing = false;
                Some("minecraft:item.ink_sac.use")
            }
            Some("glow_ink_sac") if !side.is_empty() => {
                target.glowing = true;
                Some("minecraft:item.glow_ink_sac.use")
            }
            _ => None,
        };
        if let Some(sound) = sound
            && changed != *sign
        {
            return Use::Apply(Box::new(changed), sound);
        }
    }
    if sign.waxed {
        Use::Waxed
    } else {
        Use::Edit { front }
    }
}

impl SignText {
    fn to_nbt(&self) -> Tag {
        Tag::Compound(Compound(vec![
            (
                "messages".into(),
                Tag::List(
                    8,
                    self.lines.iter().map(|l| Tag::String(l.clone())).collect(),
                ),
            ),
            ("color".into(), Tag::String(self.colour.clone())),
            ("has_glowing_text".into(), Tag::Byte(i8::from(self.glowing))),
        ]))
    }
}

impl Sign {
    /// A new sign's text: empty, black, neither glowing nor waxed (`SignText`'s defaults).
    pub fn blank() -> Sign {
        let side = SignText {
            colour: "black".into(),
            ..SignText::default()
        };
        Sign {
            front: side.clone(),
            back: side,
            waxed: false,
        }
    }

    /// Writes this sign into `nbt`, the block entity's compound (made if new), keeping what else
    /// it holds. Any filtered text is dropped: the lines are what's shown.
    pub fn write(&self, nbt: &mut Compound) {
        nbt.insert("front_text", self.front.to_nbt());
        nbt.insert("back_text", self.back.to_nbt());
        nbt.insert("is_waxed", Tag::Byte(i8::from(self.waxed)));
    }
}

/// The block entity compound at `pos` in a chunk's `rest`, made with `id` if there is none.
pub fn block_entity_mut<'a>(
    chunk_rest: &'a mut Compound,
    pos: (i32, i32, i32),
    id: &str,
) -> &'a mut Compound {
    if chunk_rest
        .get("block_entities")
        .and_then(Tag::as_list)
        .is_none()
    {
        chunk_rest.insert("block_entities", Tag::List(10, Vec::new()));
    }
    let Some(Tag::List(_, list)) = chunk_rest.get_mut("block_entities") else {
        unreachable!("just made");
    };
    let here = |t: &Tag| {
        t.as_compound().is_some_and(|c| {
            let at = |k| c.get(k).and_then(Tag::as_i64);
            (at("x"), at("y"), at("z"))
                == (Some(pos.0.into()), Some(pos.1.into()), Some(pos.2.into()))
        })
    };
    let index = match list.iter().position(here) {
        Some(i) => i,
        None => {
            list.push(Tag::Compound(Compound(vec![
                ("id".into(), Tag::String(id.to_owned())),
                ("x".into(), Tag::Int(pos.0)),
                ("y".into(), Tag::Int(pos.1)),
                ("z".into(), Tag::Int(pos.2)),
                ("keepPacked".into(), Tag::Byte(0)),
            ])));
            list.len() - 1
        }
    };
    match &mut list[index] {
        Tag::Compound(c) => c,
        _ => unreachable!("matched a compound"),
    }
}

/// Takes the block entity at `pos` out of a chunk's `rest` (the block there changed).
pub fn remove_block_entity(chunk_rest: &mut Compound, pos: (i32, i32, i32)) {
    if let Some(Tag::List(_, list)) = chunk_rest.get_mut("block_entities") {
        list.retain(|t| {
            !t.as_compound().is_some_and(|c| {
                let at = |k| c.get(k).and_then(Tag::as_i64);
                (at("x"), at("y"), at("z"))
                    == (Some(pos.0.into()), Some(pos.1.into()), Some(pos.2.into()))
            })
        });
    }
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

    #[test]
    fn using_a_sign_applies_what_changes_it_or_edits() {
        let mut sign = Sign::blank();
        // Nothing written: a dye does nothing, so the side opens to edit.
        assert_eq!(
            use_sign(&sign, true, Some("minecraft:red_dye")),
            Use::Edit { front: true }
        );
        sign.front.lines[0] = "hi".into();
        let Use::Apply(dyed, _) = use_sign(&sign, true, Some("minecraft:red_dye")) else {
            panic!("a dye recolours written text");
        };
        assert_eq!(dyed.front.colour, "red");
        // The same dye again changes nothing.
        assert_eq!(
            use_sign(&dyed, true, Some("minecraft:red_dye")),
            Use::Edit { front: true }
        );
        // The back has no text: glow ink does nothing there.
        assert_eq!(
            use_sign(&sign, false, Some("minecraft:glow_ink_sac")),
            Use::Edit { front: false }
        );
        let Use::Apply(waxed, _) = use_sign(&Sign::blank(), false, Some("minecraft:honeycomb"))
        else {
            panic!("wax applies to any sign");
        };
        assert_eq!(use_sign(&waxed, true, None), Use::Waxed);
        assert_eq!(
            use_sign(&waxed, true, Some("minecraft:red_dye")),
            Use::Waxed
        );
    }

    #[test]
    fn a_written_sign_reads_back_and_its_entity_can_go() {
        let mut sign = Sign::blank();
        sign.back.lines[2] = "back".into();
        sign.front.glowing = true;
        let mut rest = Compound::default();
        sign.write(block_entity_mut(&mut rest, (1, 2, 3), "minecraft:sign"));
        let found: Vec<_> = block_entities(&rest).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, (1, 2, 3));
        assert_eq!(Sign::from_nbt(found[0].1), Some(sign));
        remove_block_entity(&mut rest, (1, 2, 3));
        assert_eq!(block_entities(&rest).count(), 0);
    }
}
