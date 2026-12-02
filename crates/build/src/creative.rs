//! The creative tabs and item names: the game-data helper's `creative_tabs.txt` (tabs, then the
//! items each lists) and `items.txt` (each item's name key and stack size), named from
//! `lang/en_us.json` as every pack of the stack has it (higher packs' strings over lower ones'), into
//! `lcer_assets::creative::Creative`.

use std::collections::HashMap;

use lcer_assets::creative::{Creative, Tab};
use lcer_assets::stack::Stack;
use serde_json::Value as Json;

/// Every pack's `lang/en_us.json`, merged lowest first.
fn english(stack: &Stack) -> Result<HashMap<String, String>, String> {
    let mut out = HashMap::new();
    for found in stack
        .read_stack("minecraft", "lang/en_us.json")
        .map_err(|e| e.to_string())?
    {
        let json: Json =
            serde_json::from_slice(&found.bytes).map_err(|e| format!("en_us.json: {e}"))?;
        for (k, v) in json.as_object().into_iter().flatten() {
            if let Some(v) = v.as_str() {
                out.insert(k.clone(), v.to_string());
            }
        }
    }
    Ok(out)
}

/// The item id in a stack's JSON (`{"id":"minecraft:bricks","count":1}`).
fn stack_id(json: &str) -> Option<String> {
    let v: Json = serde_json::from_str(json).ok()?;
    v["id"].as_str().map(str::to_string)
}

pub fn build(tabs: &str, items: &str, stack: &Stack) -> Result<Creative, String> {
    let lang = english(stack)?;
    let mut out = Creative::default();
    for (n, line) in tabs.lines().enumerate() {
        let at = |e: &str| format!("creative_tabs.txt line {}: {e}", n + 1);
        if let Some(rest) = line.strip_prefix("tab ") {
            // `tab <id> <kind> <row> <column> <right> <title> <scroll> <name key> <background> <icon>`
            let words: Vec<&str> = rest.splitn(10, ' ').collect();
            if words.len() < 10 {
                return Err(at("a short tab line"));
            }
            let key = words[7];
            out.tabs.push(Tab {
                id: words[0].to_string(),
                kind: words[1].to_string(),
                row: u8::from(words[2] == "BOTTOM"),
                column: words[3].parse().map_err(|_| at("a bad column"))?,
                name: lang.get(key).cloned().unwrap_or_else(|| key.to_string()),
                icon: stack_id(words[9]).unwrap_or_default(),
                items: Vec::new(),
            });
        } else if let Some(rest) = line.strip_prefix("in ") {
            let tab = out
                .tabs
                .last_mut()
                .ok_or_else(|| at("an item before any tab"))?;
            if let Some(id) = stack_id(rest) {
                tab.items.push(id);
            }
        }
    }
    for line in items.lines() {
        // `item <number> <id> <kind> <block> <components>`
        let Some(rest) = line.strip_prefix("item ") else {
            continue;
        };
        let words: Vec<&str> = rest.splitn(5, ' ').collect();
        if words.len() < 5 {
            continue;
        }
        let components: Json = serde_json::from_str(words[4]).unwrap_or(Json::Null);
        let key = components["minecraft:item_name"]["translate"]
            .as_str()
            .unwrap_or("");
        let name = lang
            .get(key)
            .cloned()
            .unwrap_or_else(|| words[1].to_string());
        let stack = components["minecraft:max_stack_size"]
            .as_u64()
            .unwrap_or(64) as u8;
        out.items.push((words[1].to_string(), name, stack));
    }
    out.items.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}
