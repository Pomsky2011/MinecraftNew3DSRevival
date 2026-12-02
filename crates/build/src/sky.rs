//! Reads the jar's timelines (`data/minecraft/timeline/*.json`), the tags that say which play in
//! which dimension, and the dimension types' attributes into the table `core::sky` samples
//! (DESIGN.md §13, 2026-12-02). What the data holds that isn't modelled yet fails the build, so it
//! is never silently dropped.

use std::collections::BTreeSet;

use lcer_assets::source::Source;
use lcer_core::sky::{
    Addition, AmbientSounds, BackgroundMusic, BiomeAttributes, Dimension, Easing, Entry, Lerp,
    Modifier, Mood, Music, SkyData, Timeline, Track, Value,
};
use serde_json::Value as Json;

const TIMELINES: &str = "data/minecraft/timeline/";
const DIMENSIONS: &str = "data/minecraft/dimension_type/";
const TAGS: &str = "data/minecraft/tags/timeline/";
const BIOMES: &str = "data/minecraft/worldgen/biome/";

/// Visual attributes that aren't plain values and aren't the sky's; any other visual one that isn't
/// plain fails the build.
const NOT_THE_SKY: [&str; 2] = [
    "minecraft:visual/ambient_particles",
    "minecraft:visual/default_dripstone_particle",
];

/// The visual attributes of an `attributes` object: each a plain value, or a modifier with its
/// argument.
fn attributes(path: &str, json: Option<&Json>) -> Result<Vec<(String, Entry)>, String> {
    let mut out = Vec::new();
    for (key, v) in json.and_then(Json::as_object).into_iter().flatten() {
        let at = |e: String| format!("{path}: {key}: {e}");
        let (modifier, plain) = match v.as_object().filter(|o| o.contains_key("modifier")) {
            Some(o) => (
                modifier(o.get("modifier")).map_err(&at)?,
                o.get("argument").ok_or_else(|| at("no argument".into()))?,
            ),
            None => (Modifier::Override, v),
        };
        match value(key, plain).map_err(&at)? {
            Some(argument) => out.push((key.clone(), Entry { modifier, argument })),
            None if key.starts_with("minecraft:visual/")
                && !NOT_THE_SKY.contains(&key.as_str()) =>
            {
                return Err(at("isn't a value, which isn't modelled".into()));
            }
            None => {}
        }
    }
    Ok(out)
}

fn json(source: &dyn Source, path: &str) -> Result<Json, String> {
    let bytes = source
        .read(path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{path} is missing"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
}

/// A colour attribute (`…_color`): packed ARGB from `#rrggbb` (opaque), `#aarrggbb` or an integer.
fn is_colour(attribute: &str) -> bool {
    attribute.ends_with("_color")
}

fn colour(text: &str) -> Result<i32, String> {
    let digits = text.strip_prefix('#').ok_or("a colour without #")?;
    let value = u32::from_str_radix(digits, 16).map_err(|e| format!("{text}: {e}"))?;
    match digits.len() {
        6 => Ok((value | 0xFF00_0000) as i32),
        8 => Ok(value as i32),
        _ => Err(format!("{text} isn't a colour")),
    }
}

/// A sound event as the codecs write it: its id, or an object naming it.
fn sound(json: Option<&Json>) -> Result<String, String> {
    match json {
        Some(Json::String(s)) => Ok(s.clone()),
        Some(Json::Object(o)) => o
            .get("sound_id")
            .and_then(Json::as_str)
            .map(str::to_string)
            .ok_or_else(|| "a sound event without an id".to_string()),
        _ => Err("no sound".into()),
    }
}

fn int(o: &serde_json::Map<String, Json>, key: &str) -> Result<i32, String> {
    o.get(key)
        .and_then(Json::as_i64)
        .map(|v| v as i32)
        .ok_or_else(|| format!("no {key}"))
}

fn music(json: Option<&Json>) -> Result<Option<Music>, String> {
    let Some(o) = json.and_then(Json::as_object) else {
        return Ok(None);
    };
    Ok(Some(Music {
        sound: sound(o.get("sound"))?,
        min_delay: int(o, "min_delay")?,
        max_delay: int(o, "max_delay")?,
        replace_current_music: o
            .get("replace_current_music")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    }))
}

/// `audio/background_music` and `audio/ambient_sounds`, the objects the sounds come from.
fn audio(attribute: &str, o: &serde_json::Map<String, Json>) -> Result<Option<Value>, String> {
    Ok(Some(match attribute {
        "minecraft:audio/background_music" => Value::Music(BackgroundMusic {
            default: music(o.get("default"))?,
            creative: music(o.get("creative"))?,
            underwater: music(o.get("underwater"))?,
        }),
        "minecraft:audio/ambient_sounds" => {
            let mood = match o.get("mood").and_then(Json::as_object) {
                Some(m) => Some(Mood {
                    sound: sound(m.get("sound"))?,
                    tick_delay: int(m, "tick_delay")?,
                    block_search_extent: int(m, "block_search_extent")?,
                    offset: m.get("offset").and_then(Json::as_f64).ok_or("no offset")?,
                }),
                None => None,
            };
            // A single addition may be written without the list round it.
            let additions = match o.get("additions") {
                None => Vec::new(),
                Some(Json::Array(list)) => list.iter().collect(),
                Some(one) => vec![one],
            }
            .into_iter()
            .map(|a| {
                Ok(Addition {
                    sound: sound(a.get("sound"))?,
                    tick_chance: a
                        .get("tick_chance")
                        .and_then(Json::as_f64)
                        .ok_or("no tick_chance")?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
            Value::Ambient(AmbientSounds {
                looped: o.get("loop").map(|l| sound(Some(l))).transpose()?,
                mood,
                additions,
            })
        }
        _ => return Ok(None),
    }))
}

fn value(attribute: &str, json: &Json) -> Result<Option<Value>, String> {
    if let Json::Object(o) = json {
        return audio(attribute, o);
    }
    Ok(Some(match json {
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) if is_colour(attribute) => Value::Colour(
            n.as_i64()
                .ok_or_else(|| format!("{attribute}: {n} isn't a colour"))? as i32,
        ),
        Json::Number(n) => Value::Float(n.as_f64().ok_or("a bad number")? as f32),
        Json::String(s) if is_colour(attribute) => Value::Colour(colour(s)?),
        Json::String(s) => Value::Name(s.clone()),
        // Sounds, particles, bed rules and the like: not the sky's.
        _ => return Ok(None),
    }))
}

fn easing(json: Option<&Json>) -> Result<Easing, String> {
    match json {
        None => Ok(Easing::Linear),
        Some(Json::String(s)) if s == "linear" => Ok(Easing::Linear),
        Some(Json::String(s)) if s == "constant" => Ok(Easing::Constant),
        Some(Json::Object(o)) => {
            let points = o
                .get("cubic_bezier")
                .and_then(Json::as_array)
                .filter(|a| a.len() == 4)
                .ok_or("a cubic_bezier without four numbers")?;
            let mut p = [0.0_f32; 4];
            for (slot, v) in p.iter_mut().zip(points) {
                *slot = v.as_f64().ok_or("a bad bezier number")? as f32;
            }
            Ok(Easing::CubicBezier(p))
        }
        Some(other) => Err(format!("easing {other} isn't modelled")),
    }
}

fn modifier(json: Option<&Json>) -> Result<Modifier, String> {
    Ok(match json.and_then(Json::as_str) {
        None | Some("override") => Modifier::Override,
        Some("add") => Modifier::Add,
        Some("subtract") => Modifier::Subtract,
        // `multiply` is the float's and, on colours, `multiply_rgb`/`multiply_argb` in code.
        Some("multiply") => Modifier::Multiply,
        Some("minimum") => Modifier::Minimum,
        Some("maximum") => Modifier::Maximum,
        Some("and") => Modifier::And,
        Some("or") => Modifier::Or,
        Some(other) => return Err(format!("modifier {other:?} isn't modelled")),
    })
}

fn timeline(source: &dyn Source, name: &str) -> Result<Timeline, String> {
    let path = format!("{TIMELINES}{name}.json");
    let json = json(source, &path)?;
    let at = |e: String| format!("{path}: {e}");
    let period = json
        .get("period_ticks")
        .map(|p| p.as_i64().ok_or_else(|| at("a bad period".into())))
        .transpose()?
        .map(|p| p as i32);
    let mut tracks = Vec::new();
    for (attribute, track) in json
        .get("tracks")
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
    {
        let keyframes = track
            .get("keyframes")
            .and_then(Json::as_array)
            .filter(|k| !k.is_empty())
            .ok_or_else(|| at(format!("{attribute}: no keyframes")))?;
        let mut frames = Vec::new();
        for key in keyframes {
            let ticks = key
                .get("ticks")
                .and_then(Json::as_i64)
                .ok_or_else(|| at(format!("{attribute}: a keyframe without ticks")))?;
            let v = value(
                attribute,
                key.get("value").ok_or_else(|| at("no value".into()))?,
            )
            .map_err(&at)?
            .ok_or_else(|| at(format!("{attribute}: a value that isn't a plain one")))?;
            frames.push((ticks as i32, v));
        }
        let lerp = match frames[0].1 {
            Value::Float(_) => Lerp::Float,
            Value::Colour(_) => Lerp::Colour,
            // Not interpolated: the next value once the next keyframe is reached.
            Value::Bool(_) | Value::Name(_) | Value::Music(_) | Value::Ambient(_) => {
                Lerp::Step(1.0)
            }
        };
        tracks.push(Track {
            attribute: attribute.clone(),
            modifier: modifier(track.get("modifier")).map_err(&at)?,
            lerp,
            easing: easing(track.get("ease")).map_err(&at)?,
            keyframes: frames,
        });
    }
    Ok(Timeline {
        name: format!("minecraft:{name}"),
        period,
        tracks,
    })
}

/// A tag's timelines in its listed order, the tags it names resolved (a tag naming itself, as
/// `universal` does in this release, adds nothing).
fn tag(
    source: &dyn Source,
    name: &str,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) -> Result<(), String> {
    if !seen.insert(name.to_string()) {
        return Ok(());
    }
    let json = json(source, &format!("{TAGS}{name}.json"))?;
    for entry in json
        .get("values")
        .and_then(Json::as_array)
        .ok_or("a tag without values")?
    {
        let entry = entry.as_str().ok_or("a tag entry that isn't text")?;
        match entry.strip_prefix("#minecraft:") {
            Some(inner) => tag(source, inner, seen, out)?,
            None => out.push(entry.to_string()),
        }
    }
    Ok(())
}

pub fn read(source: &dyn Source) -> Result<SkyData, String> {
    let files = source.files().map_err(|e| e.to_string())?;
    let mut data = SkyData::default();
    for path in &files {
        if let Some(name) = path
            .strip_prefix(TIMELINES)
            .and_then(|n| n.strip_suffix(".json"))
        {
            data.timelines.push(timeline(source, name)?);
        }
    }
    for path in &files {
        let Some(name) = path
            .strip_prefix(DIMENSIONS)
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let json = json(source, path)?;
        let attributes = attributes(path, json.get("attributes"))?;
        let mut timelines = Vec::new();
        match json.get("timelines") {
            None => {}
            Some(Json::String(s)) => match s.strip_prefix("#minecraft:") {
                Some(inner) => tag(source, inner, &mut BTreeSet::new(), &mut timelines)
                    .map_err(|e| format!("{path}: {e}"))?,
                None => timelines.push(s.clone()),
            },
            Some(other) => return Err(format!("{path}: timelines {other} isn't modelled")),
        }
        let number = |key: &str| {
            json.get(key)
                .and_then(Json::as_f64)
                .ok_or_else(|| format!("{path}: no {key}"))
        };
        data.dimensions.push(Dimension {
            name: format!("minecraft:{name}"),
            ambient_light: number("ambient_light")? as f32,
            min_y: number("min_y")? as i32,
            attributes,
            timelines,
        });
    }
    let mut biomes = Vec::new();
    for path in &files {
        let Some(name) = path
            .strip_prefix(BIOMES)
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let json = json(source, path)?;
        let own = json.get("attributes");
        biomes.push(BiomeAttributes {
            name: format!("minecraft:{name}"),
            attributes: attributes(path, own)?,
            has_attributes: own.and_then(Json::as_object).is_some_and(|o| !o.is_empty()),
        });
    }
    biomes.sort_by(|a, b| a.name.cmp(&b.name));
    data.biomes = biomes;
    Ok(data)
}
