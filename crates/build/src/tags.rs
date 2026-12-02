//! Block tags from the jar's data (`data/minecraft/tags/block/<name>.json`), the tags they name
//! resolved: the blocks the game's own tag lists hold, for the rules that ask `is(BlockTags.X)`.

use std::collections::BTreeSet;

use lcer_assets::source::Source;
use serde_json::Value as Json;

/// The names of the blocks in the block tag `name` (`minecraft:`-prefixed, as the game writes them).
pub fn block_tag(source: &dyn Source, name: &str) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    resolve(source, name, &mut BTreeSet::new(), &mut out)?;
    Ok(out)
}

fn resolve(
    source: &dyn Source,
    name: &str,
    seen: &mut BTreeSet<String>,
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    if !seen.insert(name.to_string()) {
        return Ok(());
    }
    let path = format!("data/minecraft/tags/block/{name}.json");
    let bytes = source
        .read(&path)
        .map_err(|e| format!("{path}: {e}"))?
        .ok_or_else(|| format!("{path} isn't in the jar"))?;
    let json: Json = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
    for entry in json
        .get("values")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{path}: no values"))?
    {
        // An entry is a name, or an object with an `id` (and whether it must exist).
        let entry = entry
            .as_str()
            .or_else(|| entry.get("id").and_then(Json::as_str))
            .ok_or_else(|| format!("{path}: an entry that isn't a name"))?;
        match entry.strip_prefix("#minecraft:") {
            Some(inner) => resolve(source, inner, seen, out)?,
            None => {
                out.insert(entry.to_string());
            }
        }
    }
    Ok(())
}
