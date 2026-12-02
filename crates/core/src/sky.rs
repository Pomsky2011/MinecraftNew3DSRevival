//! The sky and the time of day as the game has them in data (DESIGN.md §13, 2026-12-02): 1.21.11
//! keeps the sun's, moon's and stars' angles, the sky, fog and cloud colour multipliers, the star
//! brightness, the sunrise glow and the sky light level as keyframe tracks of a *timeline*
//! (`data/minecraft/timeline/*.json`), played against the day time, and the dimensions' base colours
//! as attributes in `dimension_type`. `lcer-build` reads that data into a [`SkyData`] (`sky.bin`);
//! this module samples a track at a time of day with the game's arithmetic, bit for bit (checked
//! against the game's own samplers in `tests/sky_vanilla.rs`).

use serde::{Deserialize, Serialize};

use crate::mth;

/// A value an attribute can take: what a keyframe holds or a dimension gives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Float(f32),
    /// Packed ARGB, as the game's `int` colours are.
    Colour(i32),
    Bool(bool),
    /// An enumeration's value by name (`full_moon`), or a tri-state's.
    Name(String),
    /// The music a place plays (`audio/background_music`).
    Music(BackgroundMusic),
    /// The ambience of a place (`audio/ambient_sounds`).
    Ambient(AmbientSounds),
}

/// A piece of music and how long to wait before it (`Music`), in ticks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Music {
    pub sound: String,
    pub min_delay: i32,
    pub max_delay: i32,
    /// It cuts off whatever other music is playing.
    pub replace_current_music: bool,
}

/// The music of a place: for survival, creative, and under water (`BackgroundMusic`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackgroundMusic {
    pub default: Option<Music>,
    pub creative: Option<Music>,
    pub underwater: Option<Music>,
}

impl BackgroundMusic {
    /// `select`: under water's if there is one, then creative's in creative, then the default.
    pub fn select(&self, creative: bool, underwater: bool) -> Option<&Music> {
        if underwater && self.underwater.is_some() {
            self.underwater.as_ref()
        } else if creative && self.creative.is_some() {
            self.creative.as_ref()
        } else {
            self.default.as_ref()
        }
    }
}

/// The cave sounds of a dark place (`AmbientMoodSettings`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    pub sound: String,
    pub tick_delay: i32,
    pub block_search_extent: i32,
    pub offset: f64,
}

/// A sound now and then, at a chance each tick (`AmbientAdditionsSettings`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Addition {
    pub sound: String,
    pub tick_chance: f64,
}

/// The ambience of a place: a loop, the cave mood, and the sounds now and then (`AmbientSounds`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AmbientSounds {
    pub looped: Option<String>,
    pub mood: Option<Mood>,
    pub additions: Vec<Addition>,
}

/// How a track's value combines with what is below it (the game's attribute modifiers; those the
/// timelines use, the build fails on any other).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Modifier {
    Override,
    Add,
    Subtract,
    Multiply,
    Minimum,
    Maximum,
    And,
    Or,
}

/// How a keyframe's value moves to the next's, by the attribute's type.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Lerp {
    Float,
    /// Per ARGB channel, the integer lerp of `ARGB.srgbLerp`.
    Colour,
    /// Jumps to the next value once the eased fraction reaches this (1.0: at the next keyframe).
    Step(f32),
}

/// The curve of the fraction between two keyframes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Easing {
    Constant,
    Linear,
    /// A cubic Bézier through (0,0) and (1,1) with these control points `x1 y1 x2 y2`.
    CubicBezier([f32; 4]),
}

impl Easing {
    pub fn apply(self, f: f32) -> f32 {
        match self {
            Easing::Constant => 0.0,
            Easing::Linear => f,
            Easing::CubicBezier([x1, y1, x2, y2]) => {
                // Newton-Raphson for the curve's parameter at x = f, four steps at most.
                let x = Cubic::from_controls(x1, x2);
                let y = Cubic::from_controls(y1, y2);
                let mut g = f;
                for _ in 0..4 {
                    let h = x.gradient(g);
                    if h < 1.0E-5 {
                        break;
                    }
                    let j = x.sample(g) - f;
                    g -= j / h;
                }
                y.sample(g)
            }
        }
    }
}

/// One coordinate of a Bézier as the polynomial `((a t + b) t + c) t`.
struct Cubic {
    a: f32,
    b: f32,
    c: f32,
}

impl Cubic {
    fn from_controls(p1: f32, p2: f32) -> Cubic {
        Cubic {
            a: 3.0 * p1 - 3.0 * p2 + 1.0,
            b: -6.0 * p1 + 3.0 * p2,
            c: 3.0 * p1,
        }
    }

    fn sample(&self, t: f32) -> f32 {
        ((self.a * t + self.b) * t + self.c) * t
    }

    fn gradient(&self, t: f32) -> f32 {
        (3.0 * self.a * t + 2.0 * self.b) * t + self.c
    }
}

/// One attribute's keyframes in a timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub attribute: String,
    pub modifier: Modifier,
    pub lerp: Lerp,
    pub easing: Easing,
    /// `(tick, value)`, in the order the data lists them.
    pub keyframes: Vec<(i32, Value)>,
}

/// A timeline: tracks that repeat every `period` ticks (none: they play once, from the start).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub name: String,
    pub period: Option<i32>,
    pub tracks: Vec<Track>,
}

impl Timeline {
    pub fn track(&self, attribute: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.attribute == attribute)
    }
}

/// `ARGB.srgbLerp`'s channel step, `Mth.lerpInt`: `i + floor(f * (j - i))`.
fn lerp_int(f: f32, i: i32, j: i32) -> i32 {
    let x = f * (j - i) as f32;
    // `Mth.floor(float)`
    let truncated = x as i32;
    i + if x < truncated as f32 {
        truncated - 1
    } else {
        truncated
    }
}

fn channel(argb: i32, shift: u32) -> i32 {
    ((argb as u32) >> shift & 0xFF) as i32
}

fn colour(a: i32, r: i32, g: i32, b: i32) -> i32 {
    (a & 0xFF) << 24 | (r & 0xFF) << 16 | (g & 0xFF) << 8 | b & 0xFF
}

pub fn srgb_lerp(f: f32, i: i32, j: i32) -> i32 {
    colour(
        lerp_int(f, channel(i, 24), channel(j, 24)),
        lerp_int(f, channel(i, 16), channel(j, 16)),
        lerp_int(f, channel(i, 8), channel(j, 8)),
        lerp_int(f, channel(i, 0), channel(j, 0)),
    )
}

/// `ARGB.multiply`: opaque white is the identity, else channel by channel over 255.
pub fn multiply_colour(i: i32, j: i32) -> i32 {
    if i == -1 {
        j
    } else if j == -1 {
        i
    } else {
        let m = |shift| channel(i, shift) * channel(j, shift) / 255;
        colour(m(24), m(16), m(8), m(0))
    }
}

fn lerp_value(lerp: Lerp, f: f32, from: &Value, to: &Value) -> Value {
    match (lerp, from, to) {
        (Lerp::Float, Value::Float(a), Value::Float(b)) => Value::Float(mth::lerp(f, *a, *b)),
        (Lerp::Colour, Value::Colour(a), Value::Colour(b)) => Value::Colour(srgb_lerp(f, *a, *b)),
        (Lerp::Step(at), _, _) => {
            if f >= at {
                to.clone()
            } else {
                from.clone()
            }
        }
        _ => panic!("keyframes of mixed or unsupported types: {from:?}, {to:?}"),
    }
}

impl Track {
    /// The keyframes as the game bakes them into segments: with a period, the last keyframe wraps
    /// round to the first (and the first back to the last) so the loop has no gap.
    fn segments(&self, period: Option<i32>) -> Vec<Segment<'_>> {
        let keys = &self.keyframes;
        if keys.len() == 1 {
            return vec![Segment {
                from: 0,
                from_value: &keys[0].1,
                to: 0,
                to_value: &keys[0].1,
                easing: Easing::Constant,
            }];
        }
        let easing = self.easing;
        fn seg<'a>(
            easing: Easing,
            a: &'a (i32, Value),
            from: i32,
            b: &'a (i32, Value),
            to: i32,
        ) -> Segment<'a> {
            Segment {
                from,
                from_value: &a.1,
                to,
                to_value: &b.1,
                easing,
            }
        }
        let (first, last) = (&keys[0], &keys[keys.len() - 1]);
        let mut out = Vec::new();
        if let Some(p) = period {
            out.push(seg(easing, last, last.0 - p, first, first.0));
        }
        for pair in keys.windows(2) {
            out.push(seg(easing, &pair[0], pair[0].0, &pair[1], pair[1].0));
        }
        if let Some(p) = period {
            out.push(seg(easing, last, last.0, first, first.0 + p));
        }
        out
    }

    /// The track's own value at day time `time` (`KeyframeTrackSampler.sample`).
    pub fn sample(&self, period: Option<i32>, time: i64) -> Value {
        let m = match period {
            Some(p) => time.rem_euclid(i64::from(p)),
            None => time,
        };
        let segments = self.segments(period);
        let segment = segments
            .iter()
            .find(|s| m < i64::from(s.to))
            .unwrap_or_else(|| segments.last().unwrap());
        if m <= i64::from(segment.from) {
            return segment.from_value.clone();
        }
        if m >= i64::from(segment.to) {
            return segment.to_value.clone();
        }
        let f = (m - i64::from(segment.from)) as f32 / (segment.to - segment.from) as f32;
        let g = segment.easing.apply(f);
        lerp_value(self.lerp, g, segment.from_value, segment.to_value)
    }

    /// `base` with this track's value at `time` combined in by its modifier.
    pub fn apply(&self, period: Option<i32>, time: i64, base: &Value) -> Value {
        apply_modifier(self.modifier, base, &self.sample(period, time))
    }
}

struct Segment<'a> {
    from: i32,
    from_value: &'a Value,
    to: i32,
    to_value: &'a Value,
    easing: Easing,
}

/// The game's attribute modifiers on the value types the timelines hold.
pub fn apply_modifier(modifier: Modifier, base: &Value, argument: &Value) -> Value {
    use Value::{Bool, Colour, Float};
    match (modifier, base, argument) {
        (Modifier::Override, _, v) => v.clone(),
        (Modifier::Add, Float(a), Float(b)) => Float(a + b),
        (Modifier::Subtract, Float(a), Float(b)) => Float(a - b),
        (Modifier::Multiply, Float(a), Float(b)) => Float(a * b),
        (Modifier::Minimum, Float(a), Float(b)) => Float(mth::java_min(*a, *b)),
        (Modifier::Maximum, Float(a), Float(b)) => Float(mth::java_max(*a, *b)),
        (Modifier::Multiply, Colour(a), Colour(b)) => Colour(multiply_colour(*a, *b)),
        (Modifier::And, Bool(a), Bool(b)) => Bool(*b && *a),
        (Modifier::Or, Bool(a), Bool(b)) => Bool(*b || *a),
        _ => panic!("modifier {modifier:?} on {base:?} and {argument:?}"),
    }
}

/// An attribute a dimension or biome sets: a value to put in place of what is below it, or an
/// argument for a modifier (swamp water fog reaches 0.85 times as far).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub modifier: Modifier,
    pub argument: Value,
}

impl Entry {
    pub fn apply(&self, base: &Value) -> Value {
        apply_modifier(self.modifier, base, &self.argument)
    }
}

/// A dimension's own attributes (its base sky, fog and cloud colours, cloud height...) and the
/// timelines that play in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub name: String,
    /// How much of the dark is lifted everywhere (`ambient_light`: 0 in the Overworld, 0.1 in the
    /// Nether, 0.25 in the End).
    pub ambient_light: f32,
    /// The lowest block layer (`min_y`), under which the void starts to darken the fog.
    pub min_y: i32,
    pub attributes: Vec<(String, Entry)>,
    pub timelines: Vec<String>,
}

impl Dimension {
    pub fn attribute(&self, name: &str) -> Option<&Entry> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
    }
}

/// A biome's own attributes (a sky or fog colour of its own, how far water fog reaches...).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BiomeAttributes {
    pub name: String,
    /// The visual ones (colours, distances); the rest (music, particles) aren't the sky's.
    pub attributes: Vec<(String, Entry)>,
    /// Whether the biome has any attributes at all: one that does has a map of its own in the
    /// game, one that doesn't shares the empty map, which matters to how weights add up.
    pub has_attributes: bool,
}

/// Everything the sky needs from the jar: `sky.bin`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkyData {
    pub timelines: Vec<Timeline>,
    pub dimensions: Vec<Dimension>,
    /// Every biome, by name order.
    pub biomes: Vec<BiomeAttributes>,
}

impl SkyData {
    pub fn from_bytes(bytes: &[u8]) -> Result<SkyData, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    pub fn timeline(&self, name: &str) -> Option<&Timeline> {
        self.timelines.iter().find(|t| t.name == name)
    }

    pub fn dimension(&self, name: &str) -> Option<&Dimension> {
        self.dimensions.iter().find(|d| d.name == name)
    }
}

/// What an attribute is when nothing sets it, and the range its value is held to, for the visual
/// attributes (code constants in the game, not data; `tests/sky_environment_vanilla.rs` checks them
/// against it).
pub fn attribute_default(attribute: &str) -> Option<Value> {
    use Value::{Colour, Float, Name};
    Some(match attribute {
        "minecraft:visual/fog_color" => Colour(0),
        "minecraft:visual/fog_start_distance" => Float(0.0),
        "minecraft:visual/fog_end_distance" => Float(1024.0),
        "minecraft:visual/sky_fog_end_distance" => Float(512.0),
        "minecraft:visual/cloud_fog_end_distance" => Float(2048.0),
        "minecraft:visual/water_fog_color" => Colour(-16448205),
        "minecraft:visual/water_fog_start_distance" => Float(-8.0),
        "minecraft:visual/water_fog_end_distance" => Float(96.0),
        "minecraft:visual/sky_color" => Colour(0),
        "minecraft:visual/sunrise_sunset_color" => Colour(0),
        "minecraft:visual/cloud_color" => Colour(0),
        "minecraft:visual/cloud_height" => Float(192.33),
        "minecraft:visual/sun_angle"
        | "minecraft:visual/moon_angle"
        | "minecraft:visual/star_angle"
        | "minecraft:visual/star_brightness" => Float(0.0),
        "minecraft:visual/moon_phase" => Name("full_moon".into()),
        "minecraft:visual/sky_light_color" => Colour(-1),
        "minecraft:visual/sky_light_factor" => Float(1.0),
        "minecraft:gameplay/sky_light_level" => Float(15.0),
        "minecraft:audio/background_music" => Value::Music(BackgroundMusic::default()),
        "minecraft:audio/music_volume" => Float(1.0),
        "minecraft:audio/ambient_sounds" => Value::Ambient(AmbientSounds::default()),
        "minecraft:audio/firefly_bush_sounds" => Value::Bool(false),
        _ => return None,
    })
}

/// The range an attribute's value is clamped to (`AttributeRange.sanitize`).
fn attribute_range(attribute: &str) -> Option<(f32, f32)> {
    match attribute {
        "minecraft:visual/fog_end_distance"
        | "minecraft:visual/sky_fog_end_distance"
        | "minecraft:visual/cloud_fog_end_distance"
        | "minecraft:visual/water_fog_end_distance" => Some((0.0, f32::INFINITY)),
        "minecraft:visual/star_brightness" | "minecraft:visual/sky_light_factor" => {
            Some((0.0, 1.0))
        }
        "minecraft:gameplay/sky_light_level" => Some((0.0, 15.0)),
        "minecraft:audio/music_volume" => Some((0.0, 1.0)),
        _ => None,
    }
}

fn sanitize(attribute: &str, value: Value) -> Value {
    match (attribute_range(attribute), &value) {
        (Some((min, max)), Value::Float(f)) => Value::Float(if *f >= min && *f <= max {
            *f
        } else {
            mth::clamp(*f, min, max)
        }),
        _ => value,
    }
}

/// How two values of an attribute blend between places (`AttributeType.spatialLerp`).
fn spatial_lerp(f: f32, from: &Value, to: &Value) -> Value {
    let lerp = match from {
        Value::Float(_) => Lerp::Float,
        Value::Colour(_) => Lerp::Colour,
        // `ofNotInterpolated`'s spatial step is at a half, as an enumeration's.
        Value::Bool(_) | Value::Name(_) | Value::Music(_) | Value::Ambient(_) => Lerp::Step(0.5),
    };
    lerp_value(lerp, f, from, to)
}

/// The biomes round a point, weighted: what `SpatialAttributeInterpolator` collects. A biome with
/// attributes counts as itself; the game shares one empty attribute map between all the others, so
/// those count as one (`None`).
#[derive(Clone, Debug, Default)]
pub struct Blend {
    weights: Vec<(Option<usize>, f64)>,
}

impl Blend {
    pub fn clear(&mut self) {
        self.weights.clear();
    }

    pub fn accumulate(&mut self, weight: f64, biome: Option<usize>) {
        match self.weights.iter_mut().find(|(b, _)| *b == biome) {
            Some((_, w)) => *w += weight,
            None => self.weights.push((biome, weight)),
        }
    }

    /// The blend round the point `position`, sampling `biome_at(quart x, y, z)`, the biome in each
    /// four-block cell, which is `Some(index into SkyData::biomes)` for one with attributes.
    pub fn around(
        position: [f64; 3],
        biome_at: impl FnMut(i32, i32, i32) -> Option<usize>,
    ) -> Blend {
        let mut blend = Blend::default();
        gaussian(position.map(|c| c * 0.25), biome_at, |w, b| {
            blend.accumulate(w, b)
        });
        blend
    }
}

/// `GaussianSampler.sample`: a 6 by 6 by 6 kernel of weights round `at`, in the game's order.
pub fn gaussian<V>(
    at: [f64; 3],
    mut sample: impl FnMut(i32, i32, i32) -> V,
    mut accumulate: impl FnMut(f64, V),
) {
    const KERNEL: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];
    let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
    let p = at.map(|c| c - 0.5);
    let (i, j, k) = (
        p[0].floor() as i32,
        p[1].floor() as i32,
        p[2].floor() as i32,
    );
    let (d, e, f) = (
        p[0] - f64::from(i),
        p[1] - f64::from(j),
        p[2] - f64::from(k),
    );
    for l in 0..6 {
        let g = lerp(f, KERNEL[l + 1], KERNEL[l]);
        let m = k - 2 + l as i32;
        for n in 0..6 {
            let h = lerp(d, KERNEL[n + 1], KERNEL[n]);
            let o = i - 2 + n as i32;
            for q in 0..6 {
                let y = lerp(e, KERNEL[q + 1], KERNEL[q]);
                let r = j - 2 + q as i32;
                accumulate(h * y * g, sample(o, r, m));
            }
        }
    }
}

/// A dimension's sky as the game's attribute system gives it: an attribute's default, the
/// dimension's own value, the biomes round the viewer blended in, then each timeline that plays
/// there, in order.
pub struct Environment<'a> {
    pub data: &'a SkyData,
    pub dimension: &'a Dimension,
}

impl Environment<'_> {
    /// `attribute` at day time `day_time`, with the biomes of `blend` (none: only what the dimension
    /// and the timelines say).
    pub fn value(&self, attribute: &str, day_time: i64, blend: Option<&Blend>) -> Option<Value> {
        let mut value = attribute_default(attribute)?;
        if let Some(own) = self.dimension.attribute(attribute) {
            value = own.apply(&value);
        }
        if let Some(blend) = blend {
            value = self.blend_biomes(attribute, value, blend);
        }
        for name in &self.dimension.timelines {
            let Some(timeline) = self.data.timeline(name) else {
                continue;
            };
            if let Some(track) = timeline.track(attribute) {
                value = track.apply(timeline.period, day_time, &value);
            }
        }
        Some(sanitize(attribute, value))
    }

    /// An attribute the game doesn't blend between places (the music and ambience): what the
    /// biome of the four-block cell at the place gives (`biome`, as [`Blend::around`] samples).
    pub fn value_in(&self, attribute: &str, day_time: i64, biome: Option<usize>) -> Option<Value> {
        let mut value = attribute_default(attribute)?;
        if let Some(own) = self.dimension.attribute(attribute) {
            value = own.apply(&value);
        }
        value = self.biome_value(biome, attribute, &value);
        for name in &self.dimension.timelines {
            if let Some(timeline) = self.data.timeline(name)
                && let Some(track) = timeline.track(attribute)
            {
                value = track.apply(timeline.period, day_time, &value);
            }
        }
        Some(sanitize(attribute, value))
    }

    fn biome_value(&self, biome: Option<usize>, attribute: &str, base: &Value) -> Value {
        biome
            .and_then(|b| {
                self.data.biomes[b]
                    .attributes
                    .iter()
                    .find(|(n, _)| n == attribute)
            })
            .map_or_else(|| base.clone(), |(_, entry)| entry.apply(base))
    }

    fn blend_biomes(&self, attribute: &str, base: Value, blend: &Blend) -> Value {
        match blend.weights.as_slice() {
            [] => base,
            [(biome, _)] => self.biome_value(*biome, attribute, &base),
            weights => {
                let mut total = 0.0;
                let mut result: Option<Value> = None;
                for (biome, weight) in weights {
                    let v = self.biome_value(*biome, attribute, &base);
                    total += weight;
                    result = Some(match result {
                        None => v,
                        Some(so_far) => spatial_lerp((weight / total) as f32, &so_far, &v),
                    });
                }
                result.unwrap()
            }
        }
    }
}

impl SkyData {
    /// The biome with attributes called `name`, if any.
    pub fn biome_index(&self, name: &str) -> Option<usize> {
        self.biomes
            .iter()
            .position(|b| b.name == name && b.has_attributes)
    }
}

/// How many stars the game tries to place; those that fall outside a shell round the origin (or
/// too near it) are skipped, so about half remain.
const STAR_ATTEMPTS: usize = 1500;

/// The stars, as the game lays them out from its fixed seed (10842): each a square of side 0.3 to
/// 0.5, turned to face the origin and at a random angle, 100 blocks out; its four corners in the
/// order the game draws them. The sky turns them about the origin by the star angle.
pub fn stars() -> Vec<[[f32; 3]; 4]> {
    let mut random = crate::random::JavaRandom::new(10842);
    let mut out = Vec::new();
    for _ in 0..STAR_ATTEMPTS {
        let g = random.next_float() * 2.0 - 1.0;
        let h = random.next_float() * 2.0 - 1.0;
        let j = random.next_float() * 2.0 - 1.0;
        let k = 0.15 + random.next_float() * 0.1;
        let length_squared = g * g + h * h + j * j;
        if length_squared <= 0.010000001 || length_squared >= 1.0 {
            continue;
        }
        let scale = 1.0 / mth::sqrt(length_squared) * 100.0;
        let at = [g * scale, h * scale, j * scale];
        let m = (random.next_double() * std::f32::consts::PI as f64 * 2.0) as f32;
        // The square faces the origin: its z axis points from the star to it, and the angle `m`
        // turns it about that axis.
        let back = [-at[0], -at[1], -at[2]];
        let basis = look_basis(back, [0.0, 1.0, 0.0]);
        let (sin, cos) = (mth::sin(f64::from(-m)), mth::cos(f64::from(-m)));
        let corner = |x: f32, y: f32| {
            // About z by -m, then into the basis, then out to the star.
            let (rx, ry) = (x * cos - y * sin, x * sin + y * cos);
            let v = [
                basis[0][0] * rx + basis[1][0] * ry,
                basis[0][1] * rx + basis[1][1] * ry,
                basis[0][2] * rx + basis[1][2] * ry,
            ];
            [v[0] + at[0], v[1] + at[1], v[2] + at[2]]
        };
        out.push([corner(k, -k), corner(k, k), corner(-k, k), corner(-k, -k)]);
    }
    out
}

/// The axes (left, up, forward) of a frame looking along `direction` with `up` roughly up
/// (`Matrix3f.rotateTowards`).
fn look_basis(direction: [f32; 3], up: [f32; 3]) -> [[f32; 3]; 3] {
    let normalise = |v: [f32; 3]| {
        let inverse = 1.0 / mth::sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
        [v[0] * inverse, v[1] * inverse, v[2] * inverse]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let forward = normalise(direction);
    let left = normalise(cross(up, forward));
    let up = cross(forward, left);
    [left, up, forward]
}

#[cfg(test)]
mod star_tests {
    use super::*;

    #[test]
    fn the_stars_are_the_games_fixed_layout() {
        let stars = stars();
        // About half of 1500 attempts land in the shell the game keeps.
        assert!((600..=900).contains(&stars.len()), "{}", stars.len());
        assert_eq!(stars, super::stars(), "the same every time");
    }

    #[test]
    fn each_star_is_a_square_a_hundred_blocks_out_facing_the_origin() {
        for quad in stars() {
            let centre = [0, 1, 2].map(|i| quad.iter().map(|c| c[i]).sum::<f32>() / 4.0);
            let distance = (centre[0].powi(2) + centre[1].powi(2) + centre[2].powi(2)).sqrt();
            assert!((distance - 100.0).abs() < 0.01, "{distance}");
            let side = |a: [f32; 3], b: [f32; 3]| {
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
            };
            let (a, b) = (side(quad[0], quad[1]), side(quad[1], quad[2]));
            assert!((a - b).abs() < 0.01 && (0.3..=0.5).contains(&a), "{a} {b}");
            // The square's plane is across the line to the origin.
            let across = [0, 1, 2].map(|i| quad[1][i] - quad[0][i]);
            let dot: f32 = (0..3).map(|i| across[i] * centre[i]).sum();
            assert!(dot.abs() < 0.2, "{dot}");
        }
    }
}
