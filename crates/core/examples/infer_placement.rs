//! Finds, for each block item, the placement rules that reproduce the game's own placement of it
//! (`./gradlew placementVectors`, then `lcer-build` for `blocks.bin`), and writes them as
//! `crates/core/src/placement_rules.txt`. An item whose recordings no rule fits is left out and
//! reported, so it places in its default state until a rule is found.
//!
//! cargo run --release -p lcer-core --example infer_placement [-- --write]

use std::collections::BTreeMap;
use std::fs;

use lcer_core::block::{BlockTable, Face};
use lcer_core::placement::{
    ItemRule, Procedure, Recording, Rule, Source, Survive, face_name, read_recordings,
};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

type Recorded = Recording;

fn candidates() -> Vec<Rule> {
    let mut rules: Vec<Rule> = Source::ALL.into_iter().map(Rule::Direction).collect();
    rules.push(Rule::FaceOrElse(Source::FacingOpposite));
    rules.extend([
        Rule::ClickedAxis,
        Rule::Half,
        Rule::Water,
        Rule::NotWater,
        Rule::FaceOppositeOrDown,
        Rule::Rotation,
        Rule::RotationDirect,
    ]);
    rules
}

/// The rules for `block`'s properties (but those in `skip`) that give what the game placed in each
/// of `placed`, whose results are all states of `block`.
fn fit_properties(
    table: &BlockTable,
    block: lcer_core::block::BlockId,
    placed: &[&Recorded],
    skip: &[&str],
) -> Result<Vec<(String, Rule)>, String> {
    let default = table.default_state(block);
    let mut properties = Vec::new();
    for (index, property) in table.properties(block).iter().enumerate() {
        if skip.contains(&property.name.as_str()) {
            continue;
        }
        let actual: Vec<&str> = placed
            .iter()
            .map(|r| property.values[table.value(r.result.unwrap(), index)].as_str())
            .collect();
        let default_value = &property.values[table.value(default, index)];
        if actual.iter().all(|v| v == default_value) {
            continue;
        }
        if actual.iter().all(|v| *v == actual[0]) {
            properties.push((property.name.clone(), Rule::Value(actual[0].to_string())));
            continue;
        }
        let found = candidates().into_iter().find(|rule| {
            placed
                .iter()
                .zip(&actual)
                .all(|(r, v)| rule.evaluate(&r.ctx, &r.env) == **v)
        });
        match found {
            Some(rule) => properties.push((property.name.clone(), rule)),
            None => return Err(format!("property {} follows no rule", property.name)),
        }
    }
    Ok(properties)
}

fn reproduces(table: &BlockTable, rule: &ItemRule, recorded: &[Recorded]) -> bool {
    recorded
        .iter()
        .all(|r| rule.place(table, &r.ctx, &r.env) == r.result)
}

/// The rule for one item, or what stopped finding it.
fn infer(table: &BlockTable, item: &str, recorded: &[Recorded]) -> Result<ItemRule, String> {
    let placed: Vec<&Recorded> = recorded.iter().filter(|r| r.result.is_some()).collect();
    if placed.is_empty() {
        return Err("never placed against stone".into());
    }
    let blocks: std::collections::BTreeSet<lcer_core::block::BlockId> = placed
        .iter()
        .map(|r| table.block_of(r.result.unwrap()))
        .collect();
    let first_error;
    // One block: its properties, then whether it survives, or one of the procedures that loop
    // over the looking directions.
    if blocks.len() == 1 {
        let block = *blocks.iter().next().unwrap();
        let name = table.name(block).to_string();
        match fit_properties(table, block, &placed, &[]) {
            Ok(properties) => {
                for survive in Survive::ALL {
                    let rule = ItemRule {
                        block: name.clone(),
                        survive,
                        procedure: Procedure::Plain,
                        properties: properties.clone(),
                    };
                    if reproduces(table, &rule, recorded) {
                        return Ok(rule);
                    }
                }
                first_error = "whether it can be placed follows no rule".to_string();
            }
            Err(e) => first_error = e,
        }
        for (procedure, skip) in [
            (Procedure::AttachFace, &["face", "facing"][..]),
            (Procedure::Hanging, &["hanging"][..]),
        ] {
            if let Ok(properties) = fit_properties(table, block, &placed, skip) {
                let rule = ItemRule {
                    block: name.clone(),
                    survive: Survive::Always,
                    procedure,
                    properties,
                };
                if reproduces(table, &rule, recorded) {
                    return Ok(rule);
                }
            }
        }
        return Err(first_error);
    }
    // Two blocks: a standing and a wall block, or a block and what it becomes.
    if blocks.len() == 2 {
        let own = table.block_by_name(item);
        let standing = own.filter(|b| blocks.contains(b));
        let Some(standing) = standing else {
            return Err("places two blocks, neither the item's own".into());
        };
        let other = *blocks.iter().find(|b| **b != standing).unwrap();
        let (own_placed, other_placed): (Vec<&Recorded>, Vec<&Recorded>) = placed
            .iter()
            .partition(|r| table.block_of(r.result.unwrap()) == standing);
        let properties = fit_properties(table, standing, &own_placed, &[])
            .map_err(|e| format!("{e} (as the standing block)"))?;
        let name = table.name(standing).to_string();
        let other_name = table.name(other).to_string();
        let wall_properties =
            fit_properties(table, other, &other_placed, &["facing"]).unwrap_or_default();
        let mut tries = vec![
            Procedure::Solidify {
                solid: other_name.clone(),
            },
            Procedure::Farm {
                fallback: other_name.clone(),
            },
        ];
        for attachment in [Face::Down, Face::Up] {
            for free_standing in [false, true] {
                tries.push(Procedure::StandingAndWall {
                    wall: other_name.clone(),
                    attachment,
                    free_standing,
                    wall_properties: wall_properties.clone(),
                });
            }
        }
        for procedure in tries {
            let rule = ItemRule {
                block: name.clone(),
                survive: Survive::Always,
                procedure,
                properties: properties.clone(),
            };
            if reproduces(table, &rule, recorded) {
                return Ok(rule);
            }
        }
        return Err(format!(
            "places {name} and {other_name} by no procedure known"
        ));
    }
    Err(format!("places {} blocks", blocks.len()))
}

/// For `--explain item`: how many recorded contexts each rule gets right for each property, and the
/// first it gets wrong.
fn explain(table: &BlockTable, recorded: &[Recorded]) {
    let placed: Vec<&Recorded> = recorded.iter().filter(|r| r.result.is_some()).collect();
    let Some(first) = placed.first() else {
        println!("never placed");
        return;
    };
    let block = table.block_of(first.result.unwrap());
    for (index, property) in table.properties(block).iter().enumerate() {
        let actual: Vec<&str> = placed
            .iter()
            .map(|r| property.values[table.value(r.result.unwrap(), index)].as_str())
            .collect();
        let distinct: std::collections::BTreeSet<&&str> = actual.iter().collect();
        if distinct.len() < 2 {
            continue;
        }
        println!("property {} takes {distinct:?}", property.name);
        for rule in candidates() {
            let right = placed
                .iter()
                .zip(&actual)
                .filter(|(r, v)| rule.evaluate(&r.ctx, &r.env) == ***v)
                .count();
            let wrong = placed
                .iter()
                .zip(&actual)
                .find(|(r, v)| rule.evaluate(&r.ctx, &r.env) != ***v);
            print!("    {:16} {right}/{}", rule.text(), placed.len());
            if let Some((r, v)) = wrong {
                print!(
                    "   e.g. face {} yaw {} pitch {} click {:?}: rule says {}, game {}",
                    face_name(r.ctx.face),
                    r.ctx.yaw,
                    r.ctx.pitch,
                    r.ctx.click,
                    rule.evaluate(&r.ctx, &r.env),
                    v
                );
            }
            println!();
        }
    }
}

fn main() {
    let table =
        BlockTable::from_bytes(&fs::read(format!("{ROOT}/romfs/blocks.bin")).unwrap()).unwrap();
    let text = fs::read_to_string(format!("{ROOT}/vectors/placement.txt")).unwrap();
    let items = read_recordings(&table, &text);
    if let Some(at) = std::env::args().position(|a| a == "--explain") {
        let name = std::env::args().nth(at + 1).unwrap();
        explain(&table, &items[&format!("minecraft:{name}")]);
        return;
    }
    let mut lines = Vec::new();
    let mut failures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut explained = 0;
    for (item, recorded) in &items {
        match infer(&table, item, recorded) {
            Ok(rule) => {
                explained += 1;
                // The default state with nothing varying needs no line: the caller's fallback is the same.
                if rule.properties.is_empty()
                    && rule.survive == Survive::Always
                    && rule.procedure == Procedure::Plain
                    && rule.block == *item
                {
                    continue;
                }
                lines.push(rule.text(item));
            }
            Err(why) => failures.entry(why).or_default().push(item.clone()),
        }
    }
    println!(
        "{} items: {} explained ({} need a rule line)",
        items.len(),
        explained,
        lines.len()
    );
    let mut by_reason: Vec<_> = failures.iter().collect();
    by_reason.sort_by_key(|(_, items)| std::cmp::Reverse(items.len()));
    for (why, items) in by_reason {
        let short: Vec<&str> = items
            .iter()
            .take(6)
            .map(|i| i.trim_start_matches("minecraft:"))
            .collect();
        println!("  {:3} {why}  e.g. {}", items.len(), short.join(", "));
    }
    if std::env::args().any(|a| a == "--write") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/placement_rules.txt");
        let header = "# How block items place, found by examples/infer_placement.rs from recordings of the game's own\n# placement: item block survive property=rule ...  (an item not here places its default state)\n";
        fs::write(path, header.to_string() + &lines.join("\n") + "\n").unwrap();
        println!("wrote {path}");
    }
    let _ = face_name;
}
