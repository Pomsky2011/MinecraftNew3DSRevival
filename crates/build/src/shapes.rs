//! Reads the game's dump of block shapes (`game-data/block_info.txt`, written by the mod's helper)
//! into the table `core` aims and places with: for each state the outline and interaction shapes as
//! boxes, the offset at the origin and whether the outline follows it, whether it is
//! replaceable, and which sides are sturdy. States are matched to ours by the game's id.

use std::collections::BTreeSet;

use lcer_core::block::{BlockTable, Face};
use lcer_core::shapes::{Box6, ShapeBuilder, ShapeTable, StateShape, fills_face};

fn bits(word: &str) -> Result<f64, String> {
    u64::from_str_radix(word, 16)
        .map(f64::from_bits)
        .map_err(|e| format!("{word}: {e}"))
}

/// A shape line's boxes: a count, then six hex words a box.
fn boxes(words: &mut std::str::SplitWhitespace) -> Result<Vec<Box6>, String> {
    let n: usize = words
        .next()
        .ok_or("a shape without a count")?
        .parse()
        .map_err(|_| "a bad box count")?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let mut b = [0.0; 6];
        for c in &mut b {
            *c = bits(words.next().ok_or("a box short of numbers")?)?;
        }
        out.push(b);
    }
    Ok(out)
}

/// `wall_post` holds the names of the blocks in the `wall_post_override` tag.
pub fn read(
    text: &str,
    table: &BlockTable,
    wall_post: &BTreeSet<String>,
) -> Result<ShapeTable, String> {
    let mut builder = ShapeBuilder::new(table.state_count());
    let mut current: Option<(lcer_core::block::StateId, StateShape)> = None;
    let flush = |builder: &mut ShapeBuilder, current: &mut Option<(_, StateShape)>| {
        if let Some((state, shape)) = current.take() {
            builder.set(state, shape);
        }
    };
    for (n, line) in text.lines().enumerate() {
        let at = |e: String| format!("block_info.txt line {}: {e}", n + 1);
        let mut words = line.split_whitespace();
        match words.next() {
            Some("state") => {
                flush(&mut builder, &mut current);
                let id: u32 = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("a state without an id".into()))?;
                let state = table
                    .from_java_id(id)
                    .ok_or_else(|| at(format!("Java state {id} isn't in the table")))?;
                current = Some((
                    state,
                    StateShape {
                        outline: 0,
                        interaction: 0,
                        offset: [0.0; 3],
                        moves: false,
                        replaceable: false,
                        sturdy: 0,
                        wall_post: wall_post.contains(table.name(table.block_of(state))),
                    },
                ));
            }
            Some("offset") => {
                let shape = &mut current
                    .as_mut()
                    .ok_or_else(|| at("offset before a state".into()))?
                    .1;
                for c in &mut shape.offset {
                    *c = bits(words.next().ok_or_else(|| at("a short offset".into()))?)
                        .map_err(&at)?;
                }
                shape.moves = words.next() == Some("1");
                shape.replaceable = words.next() == Some("1");
            }
            Some("support") => {
                let shapes = boxes(&mut words).map_err(&at)?;
                let shape = &mut current
                    .as_mut()
                    .ok_or_else(|| at("a shape before a state".into()))?
                    .1;
                shape.sturdy = Face::ALL
                    .iter()
                    .filter(|f| fills_face(&shapes, **f))
                    .fold(0, |bits, f| bits | 1 << *f as u8);
            }
            Some(kind @ ("outline" | "interaction")) => {
                let shapes = boxes(&mut words).map_err(&at)?;
                let index = builder.shape(shapes);
                let shape = &mut current
                    .as_mut()
                    .ok_or_else(|| at("a shape before a state".into()))?
                    .1;
                if kind == "outline" {
                    shape.outline = index;
                } else {
                    shape.interaction = index;
                }
            }
            _ => {}
        }
    }
    flush(&mut builder, &mut current);
    Ok(builder.finish())
}
