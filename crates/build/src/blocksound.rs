//! Reads the game's sound types (`game-data/sound_types.txt`) and which one each state has
//! (`game-data/block_info.txt`) into the table `core::blocksound` answers from, with the flags of
//! the tags that change how a block sounds under a walker.

use std::collections::BTreeSet;

use lcer_core::block::BlockTable;
use lcer_core::blocksound::{BlockSounds, COMBINATION_STEP, CRYSTAL, INSIDE_STEP, SoundType};

fn float(word: &str) -> Result<f32, String> {
    u32::from_str_radix(word, 16)
        .map(f32::from_bits)
        .map_err(|e| format!("{word}: {e}"))
}

pub fn read(
    types: &str,
    info: &str,
    table: &BlockTable,
    inside: &BTreeSet<String>,
    combination: &BTreeSet<String>,
    crystal: &BTreeSet<String>,
) -> Result<BlockSounds, String> {
    let mut out = BlockSounds {
        types: Vec::new(),
        state_type: vec![0; table.state_count()],
        flags: vec![0; table.state_count()],
    };
    for (n, line) in types.lines().enumerate() {
        let at = |e: &str| format!("sound_types.txt line {}: {e}", n + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() != Some(&"soundtype") {
            continue;
        }
        if words.len() != 9 || words[1].parse::<usize>().ok() != Some(out.types.len()) {
            return Err(at("not the next sound type"));
        }
        out.types.push(SoundType {
            volume: float(words[2]).map_err(|e| at(&e))?,
            pitch: float(words[3]).map_err(|e| at(&e))?,
            breaking: words[4].to_string(),
            step: words[5].to_string(),
            place: words[6].to_string(),
            hit: words[7].to_string(),
            fall: words[8].to_string(),
        });
    }
    let mut block = String::new();
    for (n, line) in info.lines().enumerate() {
        let at = |e: &str| format!("block_info.txt line {}: {e}", n + 1);
        let mut words = line.split_whitespace();
        match words.next() {
            Some("block") => block = words.next().unwrap_or("").to_string(),
            Some("state") => {
                let java: u32 = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("no id"))?;
                let sound: usize = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .ok_or_else(|| at("no sound"))?;
                let state = table
                    .from_java_id(java)
                    .ok_or_else(|| at("a state we don't have"))?;
                if sound >= out.types.len() || sound > 255 {
                    return Err(at("a sound type that isn't there"));
                }
                out.state_type[state.0 as usize] = sound as u8;
                let mut flags = 0;
                for (set, bit) in [
                    (inside, INSIDE_STEP),
                    (combination, COMBINATION_STEP),
                    (crystal, CRYSTAL),
                ] {
                    if set.contains(&block) {
                        flags |= bit;
                    }
                }
                out.flags[state.0 as usize] = flags;
            }
            _ => {}
        }
    }
    Ok(out)
}
