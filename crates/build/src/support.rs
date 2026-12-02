//! Reads the game's dump of what blocks need beside them (`game-data/support.txt`) into the table
//! `core::support` answers from. Java's state ids are matched to ours.

use lcer_core::block::BlockTable;
use lcer_core::support::{Class, SupportTable};

/// How many classes there are, and how many of them can never stay (their answer needs something
/// that isn't a neighbour, like light) and so never take a block away.
pub struct Report {
    pub classes: usize,
    pub unusable: usize,
}

pub fn read(text: &str, table: &BlockTable) -> Result<(SupportTable, Report), String> {
    let words_of = state_words(table.state_count());
    let mut out = SupportTable {
        classes: Vec::new(),
        state_class: vec![0; table.state_count()],
    };
    for (n, line) in text.lines().enumerate() {
        let at = |e: &str| format!("support.txt line {}: {e}", n + 1);
        let mut words = line.split_whitespace();
        match words.next() {
            Some("class") => {
                let id: usize = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("a class without a number"))?;
                if id != out.classes.len() + 1 {
                    return Err(at("classes out of order"));
                }
                let triggers = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("no trigger sides"))?;
                let stays_on_air = words.next() == Some("1");
                out.classes.push(Class {
                    triggers,
                    stays_on_air,
                    differs: std::array::from_fn(|_| vec![0; words_of]),
                });
            }
            Some("differs") => {
                let id: usize = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("a class without a number"))?;
                let side = words
                    .next()
                    .and_then(lcer_core::placement::face_named)
                    .ok_or_else(|| at("no side"))?;
                let class = out
                    .classes
                    .get_mut(id - 1)
                    .ok_or_else(|| at("a class not met yet"))?;
                for range in words {
                    let (from, to) = range
                        .split_once('-')
                        .ok_or_else(|| at("a range without a dash"))?;
                    let (from, to): (u32, u32) = (
                        from.parse().map_err(|_| at("a bad range"))?,
                        to.parse().map_err(|_| at("a bad range"))?,
                    );
                    for java in from..=to {
                        let state = table
                            .from_java_id(java)
                            .ok_or_else(|| at("a state we don't have"))?;
                        let i = state.0 as usize;
                        class.differs[side as usize][i / 64] |= 1 << (i % 64);
                    }
                }
            }
            Some("state") => {
                let java: u32 = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("a state without an id"))?;
                let class: u16 = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("a state without a class"))?;
                let state = table
                    .from_java_id(java)
                    .ok_or_else(|| at("a state we don't have"))?;
                out.state_class[state.0 as usize] = class;
            }
            _ => {}
        }
    }
    // A block that doesn't stay with nothing round it and has nothing that would make it stay needs
    // something that isn't a neighbour (crops want light): never take it away.
    let mut unusable = 0;
    for class in &mut out.classes {
        if !class.stays_on_air && class.differs.iter().all(|d| d.iter().all(|w| *w == 0)) {
            class.triggers = 0;
            unusable += 1;
        }
    }
    let report = Report {
        classes: out.classes.len(),
        unusable,
    };
    Ok((out, report))
}

fn state_words(states: usize) -> usize {
    states.div_ceil(64)
}
