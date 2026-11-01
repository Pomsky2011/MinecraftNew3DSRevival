//! Sound events as Java registers them from every pack's `sounds.json`, and the bank the app plays
//! them from (DESIGN.md §8.3): `sounds.bin`, `postcard`, the index, and `effects.bin` beside it,
//! the DSPADPCM of every effect one after another. Streamed sounds are Vorbis files under
//! `music/`, copied as they are.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Cursor};

use lewton::inside_ogg::OggStreamReader;
use n3dsr_core::random::JavaRandom;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::adpcm::{self, Coefficients};
use crate::resample::{self, DSP_RATE};
use crate::stack::Stack;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    File,
    Event,
}

/// One line of a sound event's list.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    /// `namespace:path`.
    location: String,
    kind: Kind,
    volume: f32,
    pitch: f32,
    weight: u32,
    stream: bool,
    attenuation_distance: i32,
}

/// `namespace:path`, `minecraft` when no namespace is given (whichever `sounds.json` it's in).
fn identifier(name: &str) -> Option<String> {
    let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let namespace = if namespace.is_empty() {
        "minecraft"
    } else {
        namespace
    };
    let plain = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '_' | '.' | '-');
    (namespace.chars().all(plain) && path.chars().all(|c| plain(c) || c == '/'))
        .then(|| format!("{namespace}:{path}"))
}

fn number(object: &Value, key: &str, default: f64) -> Option<f64> {
    match object.get(key) {
        None => Some(default),
        Some(value) => value.as_f64(),
    }
}

fn entry(json: &Value) -> Option<Entry> {
    if let Some(name) = json.as_str() {
        return Some(Entry {
            location: identifier(name)?,
            kind: Kind::File,
            volume: 1.0,
            pitch: 1.0,
            weight: 1,
            stream: false,
            attenuation_distance: 16,
        });
    }
    let kind = match json.get("type").map(Value::as_str) {
        None | Some(Some("file")) => Kind::File,
        Some(Some("event")) => Kind::Event,
        Some(_) => return None,
    };
    let volume = number(json, "volume", 1.0)? as f32;
    let pitch = number(json, "pitch", 1.0)? as f32;
    let weight = number(json, "weight", 1.0)? as i32;
    let stream = match json.get("stream") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    (volume > 0.0 && pitch > 0.0 && weight > 0).then_some(())?;
    Some(Entry {
        location: identifier(json.get("name")?.as_str()?)?,
        kind,
        volume,
        pitch,
        weight: weight as u32,
        stream,
        attenuation_distance: number(json, "attenuation_distance", 16.0)? as i32,
    })
}

/// A whole `sounds.json`, or `None` if Java would refuse it. One bad entry loses the file.
fn parse(text: &[u8]) -> Option<BTreeMap<String, (bool, Vec<Entry>)>> {
    let json: Value = serde_json::from_slice(text).ok()?;
    let mut out = BTreeMap::new();
    for (name, event) in json.as_object()? {
        let replace = match event.get("replace") {
            None => false,
            Some(value) => value.as_bool()?,
        };
        let mut entries = Vec::new();
        if let Some(sounds) = event.get("sounds") {
            for sound in sounds.as_array()? {
                entries.push(entry(sound)?);
            }
        }
        out.insert(name.clone(), (replace, entries));
    }
    Some(out)
}

/// Every sound event, from every pack.
#[derive(Debug, Default)]
pub struct Registry {
    events: BTreeMap<String, Vec<Entry>>,
}

/// A file some event plays.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    /// `namespace:path`, under `assets/<namespace>/sounds/<path>.ogg`.
    pub location: String,
    pub stream: bool,
}

impl Registry {
    /// One pack's `sounds.json` for `namespace`. Applied lowest pack first. A file no pack has
    /// is left out, as `exists` says; a bad `sounds.json` is ignored and returns false.
    pub fn add(&mut self, namespace: &str, text: &[u8], exists: impl Fn(&str) -> bool) -> bool {
        let Some(parsed) = parse(text) else {
            return false;
        };
        for (name, (replace, entries)) in parsed {
            let Some(name) = identifier(&format!("{namespace}:{name}")) else {
                continue;
            };
            let list = self.events.entry(name).or_default();
            if replace {
                list.clear();
            }
            list.extend(
                entries
                    .into_iter()
                    .filter(|entry| entry.kind == Kind::Event || exists(&entry.location)),
            );
        }
        true
    }

    /// Read from all of a stack, as `SoundManager` does on a reload.
    pub fn load(stack: &Stack) -> io::Result<Self> {
        let mut known = BTreeSet::new();
        for (namespace, path) in stack.list_all("sounds")? {
            if let Some(name) = path
                .strip_prefix("sounds/")
                .and_then(|path| path.strip_suffix(".ogg"))
            {
                known.insert(format!("{namespace}:{name}"));
            }
        }
        let mut registry = Self::default();
        for namespace in stack.namespaces()? {
            for found in stack.read_stack(&namespace, "sounds.json")? {
                if !registry.add(&namespace, &found.bytes, |name| known.contains(name)) {
                    println!(
                        "Invalid sounds.json in {namespace}, pack {}: ignored",
                        found.pack
                    );
                }
            }
        }
        Ok(registry)
    }

    /// Marks what a streaming entry reaches. Java decides per play; a file here is kept one way
    /// or the other, so anything ever streamed always is.
    fn mark_streamed(&self, event: &str, seen: &mut BTreeSet<String>, out: &mut BTreeSet<String>) {
        if !seen.insert(event.to_owned()) {
            return;
        }
        for entry in self.events.get(event).into_iter().flatten() {
            match entry.kind {
                Kind::File => {
                    out.insert(entry.location.clone());
                }
                Kind::Event => self.mark_streamed(&entry.location, seen, out),
            }
        }
    }

    /// Every file played, sorted, each once.
    pub fn files(&self) -> Vec<File> {
        let mut streamed = BTreeSet::new();
        let mut all = BTreeSet::new();
        for entries in self.events.values() {
            for entry in entries {
                match (entry.kind, entry.stream) {
                    (Kind::File, stream) => {
                        all.insert(entry.location.clone());
                        if stream {
                            streamed.insert(entry.location.clone());
                        }
                    }
                    (Kind::Event, true) => {
                        self.mark_streamed(&entry.location, &mut BTreeSet::new(), &mut streamed);
                    }
                    (Kind::Event, false) => {}
                }
            }
        }
        all.into_iter()
            .map(|location| File {
                stream: streamed.contains(&location),
                location,
            })
            .collect()
    }

    /// An event's total weight: an event reference weighs what the event it names does, not what
    /// its own entry says. A reference back into itself weighs nothing.
    fn weight(&self, event: &str, path: &mut Vec<String>) -> u32 {
        if path.iter().any(|seen| seen == event) {
            return 0;
        }
        path.push(event.to_owned());
        let total = self
            .events
            .get(event)
            .into_iter()
            .flatten()
            .map(|entry| match entry.kind {
                Kind::File => entry.weight,
                Kind::Event => self.weight(&entry.location, path),
            })
            .sum();
        path.pop();
        total
    }

    /// The bank's index. `clips` holds one for each of `files()`, in that order.
    pub fn bank(&self, clips: Vec<Clip>) -> Bank {
        let files = self.files();
        let clip_index: HashMap<_, _> = files
            .iter()
            .enumerate()
            .map(|(index, file)| (file.location.as_str(), index as u32))
            .collect();
        let event_index: HashMap<_, _> = self
            .events
            .keys()
            .enumerate()
            .map(|(index, name)| (name.as_str(), index as u32))
            .collect();
        let events = self
            .events
            .iter()
            .map(|(name, entries)| {
                let choices: Vec<_> = entries
                    .iter()
                    .filter_map(|entry| {
                        let (weight, target) = match entry.kind {
                            Kind::File => (
                                entry.weight,
                                Target::Clip(*clip_index.get(entry.location.as_str())?),
                            ),
                            Kind::Event => (
                                self.weight(&entry.location, &mut vec![name.clone()]),
                                Target::Event(*event_index.get(entry.location.as_str())?),
                            ),
                        };
                        Some(Choice {
                            weight,
                            target,
                            volume: entry.volume,
                            pitch: entry.pitch,
                            attenuation_distance: entry.attenuation_distance,
                        })
                    })
                    .collect();
                Event {
                    name: name.clone(),
                    weight: choices.iter().map(|choice| choice.weight).sum(),
                    choices,
                }
            })
            .collect();
        Bank { events, clips }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Target {
    Clip(u32),
    Event(u32),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub weight: u32,
    pub target: Target,
    pub volume: f32,
    pub pitch: f32,
    pub attenuation_distance: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// `namespace:path`; the bank's events are sorted by it.
    pub name: String,
    pub weight: u32,
    pub choices: Vec<Choice>,
}

/// An effect's place in `effects.bin`: each channel's frames, one channel after the other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub offset: u32,
    /// Per channel.
    pub samples: u32,
    pub rate: f32,
    /// One set of predictors per channel, so 1 or 2.
    pub channels: Vec<Coefficients>,
}

impl Effect {
    pub fn channel_bytes(&self) -> usize {
        adpcm::bytes_for(self.samples as usize)
    }

    pub fn bytes(&self) -> usize {
        self.channel_bytes() * self.channels.len()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Clip {
    Effect(Effect),
    /// A Vorbis file, relative to `music/`.
    Stream(String),
}

/// What a sound event came to, for this play.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picked {
    pub clip: u32,
    pub volume: f32,
    pub pitch: f32,
    pub attenuation_distance: i32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Bank {
    pub events: Vec<Event>,
    pub clips: Vec<Clip>,
}

impl Bank {
    pub fn find(&self, name: &str) -> Option<u32> {
        self.events
            .binary_search_by(|event| event.name.as_str().cmp(name))
            .ok()
            .map(|index| index as u32)
    }

    /// A weighted choice among an event's sounds, as `WeighedSoundEvents` makes it. `None` when
    /// it has none.
    pub fn pick(&self, event: u32, random: &mut JavaRandom) -> Option<Picked> {
        self.pick_within(event, random, 0)
    }

    fn pick_within(&self, event: u32, random: &mut JavaRandom, depth: u32) -> Option<Picked> {
        let event = self.events.get(event as usize)?;
        if event.weight == 0 || depth > 16 {
            return None;
        }
        let mut left = random.next_int_bounded(event.weight as i32);
        for choice in &event.choices {
            left -= choice.weight as i32;
            if left < 0 {
                return match choice.target {
                    Target::Clip(clip) => Some(Picked {
                        clip,
                        volume: choice.volume,
                        pitch: choice.pitch,
                        attenuation_distance: choice.attenuation_distance,
                    }),
                    Target::Event(inner) => {
                        let found = self.pick_within(inner, random, depth + 1)?;
                        Some(Picked {
                            volume: found.volume * choice.volume,
                            pitch: found.pitch * choice.pitch,
                            ..found
                        })
                    }
                };
            }
        }
        None
    }
}

/// An effect with nothing in it.
pub fn silence() -> Effect {
    Effect {
        offset: 0,
        samples: 0,
        rate: DSP_RATE as f32,
        channels: Vec::new(),
    }
}

/// A Vorbis file's samples, a `Vec` per channel, and its rate.
pub fn decode_vorbis(file: &[u8]) -> Result<(Vec<Vec<f32>>, u32), String> {
    let mut reader = OggStreamReader::new(Cursor::new(file)).map_err(|e| e.to_string())?;
    let rate = reader.ident_hdr.audio_sample_rate;
    let mut channels = vec![Vec::new(); reader.ident_hdr.audio_channels as usize];
    while let Some(packet) = reader
        .read_dec_packet_generic::<Vec<Vec<f32>>>()
        .map_err(|e| e.to_string())?
    {
        for (all, new) in channels.iter_mut().zip(packet) {
            all.extend(new);
        }
    }
    Ok((channels, rate))
}

/// A Vorbis file as an effect, and its bytes for `effects.bin`. Brought down to the DSP's rate if
/// it's above it, since the rest can't be heard; `offset` is left for the caller.
pub fn encode_effect(file: &[u8]) -> Result<(Effect, Vec<u8>), String> {
    let (channels, rate) = decode_vorbis(file)?;
    if !matches!(channels.len(), 1 | 2) {
        return Err(format!("{} channels", channels.len()));
    }
    let (target, resample) = if (rate as f64) > DSP_RATE {
        (DSP_RATE, true)
    } else {
        (rate as f64, false)
    };
    let mut effect = Effect {
        offset: 0,
        samples: 0,
        rate: target as f32,
        channels: Vec::new(),
    };
    let mut bytes = Vec::new();
    for channel in channels {
        let samples = if resample {
            resample::resample(&channel, rate as f64, target)
        } else {
            channel
        };
        let samples: Vec<i16> = samples
            .iter()
            .map(|&sample| (sample * 32767.0).round().clamp(-32768.0, 32767.0) as i16)
            .collect();
        let encoded = adpcm::encode(&samples);
        effect.samples = samples.len() as u32;
        effect.channels.push(encoded.coefficients);
        bytes.extend(encoded.bytes);
    }
    Ok((effect, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(files: &[(&str, &str)]) -> Registry {
        let mut registry = Registry::default();
        for (namespace, text) in files {
            assert!(registry.add(namespace, text.as_bytes(), |name| !name.contains("gone")));
        }
        registry
    }

    fn empty_clips(registry: &Registry) -> Vec<Clip> {
        registry
            .files()
            .into_iter()
            .map(|file| Clip::Stream(file.location))
            .collect()
    }

    #[test]
    fn a_plain_name_is_minecrafts_even_in_another_namespace() {
        let r = registry(&[("mymod", r#"{"a": {"sounds": ["x/y", "other:z"]}}"#)]);
        let names: Vec<_> = r.files().into_iter().map(|f| f.location).collect();
        assert_eq!(names, ["minecraft:x/y", "other:z"]);
        assert!(r.events.contains_key("mymod:a"));
    }

    #[test]
    fn higher_packs_add_unless_they_replace() {
        let r = registry(&[
            (
                "minecraft",
                r#"{"a": {"sounds": ["one"]}, "b": {"sounds": ["one"]}}"#,
            ),
            (
                "minecraft",
                r#"{"a": {"sounds": ["two"]}, "b": {"replace": true, "sounds": ["two"]}}"#,
            ),
        ]);
        assert_eq!(r.events["minecraft:a"].len(), 2);
        assert_eq!(r.events["minecraft:b"].len(), 1);
        assert_eq!(r.events["minecraft:b"][0].location, "minecraft:two");
    }

    #[test]
    fn files_no_pack_has_are_dropped_but_events_are_not_checked() {
        let r = registry(&[(
            "minecraft",
            r#"{"a": {"sounds": ["gone", "here", {"name": "gone.too", "type": "event"}]}}"#,
        )]);
        assert_eq!(r.events["minecraft:a"].len(), 2);
    }

    #[test]
    fn one_bad_entry_loses_the_whole_file() {
        let mut r = Registry::default();
        let bad = r#"{"a": {"sounds": ["fine"]}, "b": {"sounds": [{"name": "x", "volume": 0}]}}"#;
        assert!(!r.add("minecraft", bad.as_bytes(), |_| true));
        assert!(r.events.is_empty());
    }

    #[test]
    fn defaults_are_javas() {
        let r = registry(&[("minecraft", r#"{"a": {"sounds": [{"name": "x"}]}}"#)]);
        let e = &r.events["minecraft:a"][0];
        assert_eq!((e.volume, e.pitch, e.weight), (1.0, 1.0, 1));
        assert_eq!((e.stream, e.attenuation_distance), (false, 16));
    }

    #[test]
    fn an_event_reference_weighs_what_its_event_weighs() {
        let r = registry(&[(
            "minecraft",
            r#"{"a": {"sounds": [{"name": "b", "type": "event", "weight": 99}, "x"]},
                "b": {"sounds": [{"name": "y", "weight": 3}, "z"]}}"#,
        )]);
        let bank = r.bank(empty_clips(&r));
        let a = &bank.events[bank.find("minecraft:a").unwrap() as usize];
        assert_eq!(a.weight, 5);
        assert_eq!(a.choices[0].weight, 4);
    }

    #[test]
    fn a_reference_multiplies_volume_and_pitch_and_keeps_the_inner_distance() {
        let r = registry(&[(
            "minecraft",
            r#"{"a": {"sounds": [{"name": "b", "type": "event", "volume": 0.5, "pitch": 2,
                                  "attenuation_distance": 99}]},
                "b": {"sounds": [{"name": "x", "volume": 0.5, "pitch": 0.75,
                                  "attenuation_distance": 7}]}}"#,
        )]);
        let bank = r.bank(empty_clips(&r));
        let mut random = JavaRandom::new(1);
        let picked = bank
            .pick(bank.find("minecraft:a").unwrap(), &mut random)
            .unwrap();
        assert_eq!(picked.volume, 0.25);
        assert_eq!(picked.pitch, 1.5);
        assert_eq!(picked.attenuation_distance, 7);
    }

    #[test]
    fn a_stream_reference_streams_what_it_reaches() {
        let r = registry(&[(
            "minecraft",
            r#"{"a": {"sounds": [{"name": "b", "type": "event", "stream": true}]},
                "b": {"sounds": ["x"]}, "c": {"sounds": ["y"]}}"#,
        )]);
        let files = r.files();
        assert!(files[0].stream);
        assert!(!files[1].stream);
    }

    #[test]
    fn events_that_reference_themselves_do_not_hang() {
        let r = registry(&[(
            "minecraft",
            r#"{"a": {"sounds": [{"name": "b", "type": "event"}]},
                "b": {"sounds": [{"name": "a", "type": "event"}]}}"#,
        )]);
        let bank = r.bank(Vec::new());
        let mut random = JavaRandom::new(1);
        assert_eq!(bank.pick(0, &mut random), None);
    }

    #[test]
    fn an_empty_event_picks_nothing() {
        let r = registry(&[("minecraft", r#"{"a": {"sounds": []}}"#)]);
        let bank = r.bank(Vec::new());
        assert_eq!(bank.pick(0, &mut JavaRandom::new(1)), None);
    }

    /// `nextInt(total)`, then walking the list subtracting weights.
    #[test]
    fn the_choice_is_javas_walk() {
        let r = registry(&[(
            "minecraft",
            r#"{"a": {"sounds": [{"name": "x", "weight": 2}, {"name": "y", "weight": 3}]}}"#,
        )]);
        let bank = r.bank(empty_clips(&r));
        let mut ours = JavaRandom::new(42);
        let mut theirs = JavaRandom::new(42);
        for _ in 0..100 {
            let expected = u32::from(theirs.next_int_bounded(5) >= 2);
            assert_eq!(bank.pick(0, &mut ours).unwrap().clip, expected);
        }
    }

    #[test]
    fn the_bank_survives_postcard() {
        let r = registry(&[("minecraft", r#"{"a": {"sounds": ["x"]}}"#)]);
        let bank = r.bank(vec![Clip::Effect(Effect {
            offset: 8,
            samples: 28,
            rate: 32728.5,
            channels: vec![[3; 16]],
        })]);
        let bytes = postcard::to_stdvec(&bank).unwrap();
        assert_eq!(postcard::from_bytes::<Bank>(&bytes).unwrap(), bank);
    }
}
