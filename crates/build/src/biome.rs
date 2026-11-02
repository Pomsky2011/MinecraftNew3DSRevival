//! Reads the jar's biome definitions (`data/minecraft/worldgen/biome/*.json`) into the table
//! `core` loads: temperature, downfall and the colour fields the tints use.

use n3dsr_assets::source::Source;
use n3dsr_core::biome::{BiomeData, GrassModifier, TableData};
use serde_json::Value;

const DIRECTORY: &str = "data/minecraft/worldgen/biome/";

fn colour(value: Option<&Value>) -> Result<Option<u32>, String> {
    match value {
        None => Ok(None),
        // A number is the colour itself; text is `#rrggbb`.
        Some(Value::Number(n)) => n
            .as_u64()
            .map(|v| Some(v as u32 & 0xFF_FFFF))
            .ok_or("a bad colour".into()),
        Some(Value::String(s)) => u32::from_str_radix(s.trim_start_matches('#'), 16)
            .map(|v| Some(v & 0xFF_FFFF))
            .map_err(|_| format!("{s:?} isn't a colour")),
        Some(_) => Err("a colour that isn't a number or text".into()),
    }
}

pub fn read(source: &dyn Source) -> Result<TableData, String> {
    let mut table = TableData::default();
    for path in source.files().map_err(|e| e.to_string())? {
        let Some(name) = path
            .strip_prefix(DIRECTORY)
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let bytes = source
            .read(&path)
            .map_err(|e| e.to_string())?
            .ok_or("a listed file vanished")?;
        let json: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
        let at = |e: String| format!("{path}: {e}");
        let number = |key: &str| {
            json.get(key)
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .ok_or_else(|| at(format!("no {key}")))
        };
        let effects = json.get("effects").ok_or_else(|| at("no effects".into()))?;
        table.biomes.push(BiomeData {
            name: format!("minecraft:{name}"),
            temperature: number("temperature")?,
            downfall: number("downfall")?,
            frozen: json.get("temperature_modifier").and_then(Value::as_str) == Some("frozen"),
            grass_modifier: match effects.get("grass_color_modifier").and_then(Value::as_str) {
                None | Some("none") => GrassModifier::None,
                Some("dark_forest") => GrassModifier::DarkForest,
                Some("swamp") => GrassModifier::Swamp,
                Some(other) => return Err(at(format!("grass modifier {other:?}"))),
            },
            water_color: colour(effects.get("water_color"))
                .map_err(&at)?
                .ok_or_else(|| at("no water_color".into()))?,
            grass_color: colour(effects.get("grass_color")).map_err(&at)?,
            foliage_color: colour(effects.get("foliage_color")).map_err(&at)?,
            dry_foliage_color: colour(effects.get("dry_foliage_color")).map_err(&at)?,
        });
    }
    // The files come sorted, so ids are stable for a release.
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    struct Files(Vec<(&'static str, &'static str)>);

    impl Source for Files {
        fn read(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
            Ok(self
                .0
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, t)| t.as_bytes().to_vec()))
        }
        fn files(&self) -> io::Result<Vec<String>> {
            Ok(self.0.iter().map(|(p, _)| p.to_string()).collect())
        }
    }

    #[test]
    fn reads_colours_modifiers_and_ignores_other_files() {
        let swamp = r##"{"temperature":0.8,"downfall":0.9,"effects":{"water_color":"#617b64","grass_color_modifier":"swamp","foliage_color":"#6a7039"}}"##;
        let cold = r##"{"temperature":-0.5,"downfall":0.4,"temperature_modifier":"frozen","effects":{"water_color":3750089}}"##;
        let table = read(&Files(vec![
            ("data/minecraft/worldgen/biome/swamp.json", swamp),
            ("data/minecraft/worldgen/biome/cold.json", cold),
            ("data/minecraft/worldgen/noise/x.json", "{}"),
        ]))
        .unwrap();
        assert_eq!(table.biomes.len(), 2);
        let swamp = table
            .biomes
            .iter()
            .find(|b| b.name == "minecraft:swamp")
            .unwrap();
        assert_eq!(swamp.water_color, 0x617b64);
        assert_eq!(swamp.grass_modifier, GrassModifier::Swamp);
        assert_eq!(swamp.foliage_color, Some(0x6a7039));
        assert_eq!(swamp.grass_color, None);
        let cold = table
            .biomes
            .iter()
            .find(|b| b.name == "minecraft:cold")
            .unwrap();
        assert!(cold.frozen);
        assert_eq!(cold.water_color, 3750089);
    }
}
