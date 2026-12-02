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

fn srgb_lerp(f: f32, i: i32, j: i32) -> i32 {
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

/// A dimension's own attributes (its base sky, fog and cloud colours, cloud height...) and the
/// timelines that play in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub name: String,
    pub attributes: Vec<(String, Value)>,
    pub timelines: Vec<String>,
}

impl Dimension {
    pub fn attribute(&self, name: &str) -> Option<&Value> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
    }
}

/// Everything the sky needs from the jar: `sky.bin`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkyData {
    pub timelines: Vec<Timeline>,
    pub dimensions: Vec<Dimension>,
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
