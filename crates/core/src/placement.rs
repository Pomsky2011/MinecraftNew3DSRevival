//! How a block is placed (DESIGN.md §13, 2026-12-02): the state a block item gives the place a
//! player clicked, from which face, where on it, which way the player looks, whether the place is in
//! water and what holds the block up. No block's rules are written out one by one: a small
//! vocabulary of rules (a direction taken from the player's look or the clicked face, an axis from
//! the face, a half from where the block was aimed, waterlogging from the water...), a few named
//! procedures for the items that pick the first of the looking directions that can hold them, and a
//! table, found by `examples/infer_placement.rs` from recordings of the game's own placement, that
//! says which each block item follows. `tests/placement_vanilla.rs` replays the recordings.

use std::collections::BTreeMap;

use crate::block::{BlockTable, Face, StateId};
use crate::mth;

/// What the player did: the face of the block they clicked and where on that block, the way they
/// look (the game's yaw, 0 south and turning west, and pitch, positive down), and sneaking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Context {
    pub face: Face,
    /// Where on the clicked block the click was, each 0 to 1.
    pub click: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub sneaking: bool,
}

/// What the place is like: whether it holds a water source, and for each face direction whether
/// the block there has a full, sturdy face turned toward the place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surroundings {
    pub water: bool,
    pub sturdy: [bool; 6],
}

/// The horizontal direction the player faces (`Direction.fromYRot`): south at yaw 0, then west.
pub fn horizontal(yaw: f32) -> Face {
    const BY_2D: [Face; 4] = [Face::South, Face::West, Face::North, Face::East];
    BY_2D[((f64::from(yaw) / 90.0 + 0.5).floor() as i32 & 3) as usize]
}

/// A quarter turn clockwise seen from above: north to east to south to west.
pub fn clockwise(face: Face) -> Face {
    match face {
        Face::North => Face::East,
        Face::East => Face::South,
        Face::South => Face::West,
        Face::West => Face::North,
        vertical => vertical,
    }
}

/// The six directions in the order the player is looking toward them (`Direction.orderedByNearest`).
pub fn nearest_looking(yaw: f32, pitch: f32) -> [Face; 6] {
    let pi = (std::f64::consts::PI / 180.0) as f32;
    let f = pitch * pi;
    let g = -yaw * pi;
    let (h, i) = (mth::sin(f64::from(f)), mth::cos(f64::from(f)));
    let (j, k) = (mth::sin(f64::from(g)), mth::cos(f64::from(g)));
    let (east, up, south) = (j > 0.0, h < 0.0, k > 0.0);
    let l = if east { j } else { -j };
    let m = if up { -h } else { h };
    let n = if south { k } else { -k };
    let (o, p) = (l * i, n * i);
    let x = if east { Face::East } else { Face::West };
    let y = if up { Face::Up } else { Face::Down };
    let z = if south { Face::South } else { Face::North };
    let order = |a: Face, b: Face, c: Face| [a, b, c, c.opposite(), b.opposite(), a.opposite()];
    if l > n {
        if m > o {
            order(y, x, z)
        } else if p > m {
            order(x, z, y)
        } else {
            order(x, y, z)
        }
    } else if m > p {
        order(y, z, x)
    } else if o > m {
        order(z, x, y)
    } else {
        order(z, y, x)
    }
}

/// The looking directions as a placement uses them when it isn't replacing what it clicked: the
/// opposite of the clicked face comes first (`BlockPlaceContext.getNearestLookingDirections`).
pub fn looking_directions(ctx: &Context) -> [Face; 6] {
    let mut directions = nearest_looking(ctx.yaw, ctx.pitch);
    let wanted = ctx.face.opposite();
    let at = directions.iter().position(|d| *d == wanted).unwrap_or(0);
    if at > 0 {
        directions.copy_within(0..at, 1);
        directions[0] = wanted;
    }
    directions
}

pub fn face_name(face: Face) -> &'static str {
    match face {
        Face::Down => "down",
        Face::Up => "up",
        Face::North => "north",
        Face::South => "south",
        Face::West => "west",
        Face::East => "east",
    }
}

pub fn face_named(name: &str) -> Option<Face> {
    Face::ALL.into_iter().find(|f| face_name(*f) == name)
}

/// Where a direction-valued property takes its value from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The way the player faces, or the opposite.
    Facing,
    FacingOpposite,
    /// A quarter turn clockwise (seen from above), or anticlockwise, of the way the player faces.
    FacingClockwise,
    FacingAnticlockwise,
    /// The direction the player is looking most toward (up and down too), or the opposite.
    Look,
    LookOpposite,
    /// The face that was clicked, or the opposite.
    Face,
    FaceOpposite,
}

impl Source {
    pub const ALL: [Source; 8] = [
        Source::Facing,
        Source::FacingOpposite,
        Source::FacingClockwise,
        Source::FacingAnticlockwise,
        Source::Look,
        Source::LookOpposite,
        Source::Face,
        Source::FaceOpposite,
    ];

    pub fn evaluate(self, ctx: &Context) -> Face {
        match self {
            Source::Facing => horizontal(ctx.yaw),
            Source::FacingOpposite => horizontal(ctx.yaw).opposite(),
            Source::FacingClockwise => clockwise(horizontal(ctx.yaw)),
            Source::FacingAnticlockwise => clockwise(horizontal(ctx.yaw)).opposite(),
            Source::Look => nearest_looking(ctx.yaw, ctx.pitch)[0],
            Source::LookOpposite => nearest_looking(ctx.yaw, ctx.pitch)[0].opposite(),
            Source::Face => ctx.face,
            Source::FaceOpposite => ctx.face.opposite(),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::Facing => "facing",
            Source::FacingOpposite => "facing_opposite",
            Source::FacingClockwise => "facing_clockwise",
            Source::FacingAnticlockwise => "facing_anticlockwise",
            Source::Look => "look",
            Source::LookOpposite => "look_opposite",
            Source::Face => "face",
            Source::FaceOpposite => "face_opposite",
        }
    }

    pub fn named(name: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// How one property of the placed state is worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// This value always.
    Value(String),
    /// A direction, by its name.
    Direction(Source),
    /// The clicked face if it is a side, else this (a trapdoor faces the wall it is put on).
    FaceOrElse(Source),
    /// The axis of the clicked face (`x`, `y` or `z`).
    ClickedAxis,
    /// `bottom` if the block was aimed at the lower half of the place (or from above), else `top`.
    Half,
    /// `true` if the place holds water, else `false`; or the other way about (a campfire is lit
    /// unless it is in water).
    Water,
    NotWater,
    /// The opposite of the clicked face, but down if that is up (a hopper never points up).
    FaceOppositeOrDown,
    /// The player's yaw in sixteenths of a turn, 0 to 15 (signs and banners face away from the
    /// player; heads take the yaw without the half turn).
    Rotation,
    RotationDirect,
}

impl Rule {
    pub fn evaluate(&self, ctx: &Context, env: &Surroundings) -> String {
        match self {
            Rule::Value(v) => v.clone(),
            Rule::Direction(source) => face_name(source.evaluate(ctx)).to_string(),
            Rule::FaceOrElse(other) => {
                let face = if matches!(ctx.face, Face::Down | Face::Up) {
                    other.evaluate(ctx)
                } else {
                    ctx.face
                };
                face_name(face).to_string()
            }
            Rule::ClickedAxis => match ctx.face {
                Face::West | Face::East => "x",
                Face::Down | Face::Up => "y",
                Face::North | Face::South => "z",
            }
            .to_string(),
            Rule::Half => {
                // The click's height in the place: the face's own step shifts it from the clicked
                // block's (the place is one block over that way).
                let (_, step, _) = ctx.face.offset();
                let height = ctx.click[1] - step as f32;
                let bottom = ctx.face != Face::Down && (ctx.face == Face::Up || height <= 0.5);
                if bottom { "bottom" } else { "top" }.to_string()
            }
            Rule::Water => env.water.to_string(),
            Rule::NotWater => (!env.water).to_string(),
            Rule::FaceOppositeOrDown => {
                let face = ctx.face.opposite();
                face_name(if face == Face::Up { Face::Down } else { face }).to_string()
            }
            Rule::Rotation => {
                (((ctx.yaw + 180.0) * 16.0 / 360.0 + 0.5).floor() as i32 & 15).to_string()
            }
            Rule::RotationDirect => {
                ((ctx.yaw * 16.0 / 360.0 + 0.5).floor() as i32 & 15).to_string()
            }
        }
    }

    pub fn text(&self) -> String {
        match self {
            Rule::Value(v) => format!("={v}"),
            Rule::Direction(s) => s.name().to_string(),
            Rule::FaceOrElse(s) => format!("face_or_{}", s.name()),
            Rule::ClickedAxis => "axis".into(),
            Rule::Half => "half".into(),
            Rule::Water => "water".into(),
            Rule::NotWater => "not_water".into(),
            Rule::FaceOppositeOrDown => "face_opposite_or_down".into(),
            Rule::Rotation => "rotation".into(),
            Rule::RotationDirect => "rotation_direct".into(),
        }
    }

    pub fn parse(text: &str) -> Option<Rule> {
        Some(match text {
            "axis" => Rule::ClickedAxis,
            "half" => Rule::Half,
            "water" => Rule::Water,
            "not_water" => Rule::NotWater,
            "face_opposite_or_down" => Rule::FaceOppositeOrDown,
            "rotation" => Rule::Rotation,
            "rotation_direct" => Rule::RotationDirect,
            _ => match text.strip_prefix('=') {
                Some(v) => Rule::Value(v.to_string()),
                None => match text.strip_prefix("face_or_") {
                    Some(s) => Rule::FaceOrElse(Source::named(s)?),
                    None => Rule::Direction(Source::named(text)?),
                },
            },
        })
    }
}

/// What a block needs to stay where it is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Survive {
    Always,
    /// A sturdy face under it, or over it, or behind it (the neighbour opposite its `facing`).
    Below,
    Above,
    Behind,
    /// Anything but air under it (a carpet): a block or water.
    BelowOccupied,
    /// Room in the place ahead of it, in the direction it faces (a bed's head).
    AheadFree,
}

impl Survive {
    pub const ALL: [Survive; 6] = [
        Survive::Always,
        Survive::Below,
        Survive::Above,
        Survive::Behind,
        Survive::BelowOccupied,
        Survive::AheadFree,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Survive::Always => "always",
            Survive::Below => "below",
            Survive::Above => "above",
            Survive::Behind => "behind",
            Survive::BelowOccupied => "below_occupied",
            Survive::AheadFree => "ahead_free",
        }
    }

    pub fn named(name: &str) -> Option<Survive> {
        Survive::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// The ways whole items choose, beyond properties set one by one: loops over the directions the
/// player looks toward, taking the first that can hold the block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Procedure {
    /// The block's own rules, then whether it survives.
    Plain,
    /// Buttons and levers: on the floor or ceiling, facing the player's way, or on a wall.
    AttachFace,
    /// Lanterns: hanging from above or standing on what is below, whichever way the player looks first.
    Hanging,
    /// Torches, signs, banners, heads: the block (set by `properties`) standing on the `attachment`
    /// side's neighbour, or the `wall` block against a neighbouring wall.
    StandingAndWall {
        wall: String,
        attachment: Face,
        /// The standing block needs nothing to stand on (a head can float).
        free_standing: bool,
        wall_properties: Vec<(String, Rule)>,
    },
    /// Concrete powder: `solid` instead if it is placed in water.
    Solidify { solid: String },
    /// Farmland and paths: `fallback` instead if there is something solid over them.
    Farm { fallback: String },
}

/// How one block item places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemRule {
    pub block: String,
    pub survive: Survive,
    pub procedure: Procedure,
    /// The properties that aren't the block's default, each by name.
    pub properties: Vec<(String, Rule)>,
}

impl ItemRule {
    /// The state this item places for `ctx`, or none if it can't be placed there.
    pub fn place(&self, table: &BlockTable, ctx: &Context, env: &Surroundings) -> Option<StateId> {
        match &self.procedure {
            Procedure::Plain => {
                let state = self.build(table, &self.block, &self.properties, ctx, env)?;
                self.survives(table, state, env).then_some(state)
            }
            Procedure::AttachFace => {
                for d in looking_directions(ctx) {
                    let mut state = self.build(table, &self.block, &self.properties, ctx, env)?;
                    let (face, facing, support) = if matches!(d, Face::Up | Face::Down) {
                        let face = if d == Face::Up { "ceiling" } else { "floor" };
                        (face, horizontal(ctx.yaw), d.opposite())
                    } else {
                        ("wall", d.opposite(), d)
                    };
                    state = set(table, state, "face", face)?;
                    state = set(table, state, "facing", face_name(facing))?;
                    // Held by what lies the way the block is attached.
                    let held = match face {
                        "floor" => env.sturdy[Face::Down as usize],
                        "ceiling" => env.sturdy[Face::Up as usize],
                        _ => env.sturdy[support as usize],
                    };
                    if held {
                        return Some(state);
                    }
                }
                None
            }
            Procedure::Hanging => {
                for d in looking_directions(ctx) {
                    if matches!(d, Face::Up | Face::Down) {
                        let hanging = d == Face::Up;
                        let state = self.build(table, &self.block, &self.properties, ctx, env)?;
                        let state = set(table, state, "hanging", &hanging.to_string())?;
                        let held = if hanging {
                            env.sturdy[Face::Up as usize]
                        } else {
                            env.sturdy[Face::Down as usize]
                        };
                        if held {
                            return Some(state);
                        }
                    }
                }
                None
            }
            Procedure::StandingAndWall {
                wall,
                attachment,
                free_standing,
                wall_properties,
            } => {
                // The wall block: facing away from the first side wall within reach, if any.
                let wall_state = looking_directions(ctx)
                    .into_iter()
                    .filter(|d| !matches!(d, Face::Up | Face::Down))
                    .find(|d| env.sturdy[*d as usize])
                    .and_then(|d| {
                        let state = self.build(table, wall, wall_properties, ctx, env)?;
                        set(table, state, "facing", face_name(d.opposite()))
                    });
                for d in looking_directions(ctx) {
                    if d == attachment.opposite() {
                        continue;
                    }
                    let candidate = if d == *attachment {
                        self.build(table, &self.block, &self.properties, ctx, env)
                            .filter(|_| *free_standing || env.sturdy[*attachment as usize])
                    } else {
                        wall_state
                    };
                    if candidate.is_some() {
                        return candidate;
                    }
                }
                None
            }
            Procedure::Solidify { solid } => {
                if env.water {
                    self.build(table, solid, &[], ctx, env)
                } else {
                    self.build(table, &self.block, &self.properties, ctx, env)
                }
            }
            Procedure::Farm { fallback } => {
                if env.sturdy[Face::Up as usize] {
                    self.build(table, fallback, &[], ctx, env)
                } else {
                    self.build(table, &self.block, &self.properties, ctx, env)
                }
            }
        }
    }

    /// `block`'s default state with the properties' rules applied.
    fn build(
        &self,
        table: &BlockTable,
        block: &str,
        properties: &[(String, Rule)],
        ctx: &Context,
        env: &Surroundings,
    ) -> Option<StateId> {
        let id = table.block_by_name(block)?;
        let mut state = table.default_state(id);
        for (name, rule) in properties {
            state = set(table, state, name, &rule.evaluate(ctx, env))?;
        }
        Some(state)
    }

    fn survives(&self, table: &BlockTable, state: StateId, env: &Surroundings) -> bool {
        match self.survive {
            Survive::Always => true,
            Survive::Below => env.sturdy[Face::Down as usize],
            Survive::Above => env.sturdy[Face::Up as usize],
            Survive::Behind => table
                .property(state, "facing")
                .and_then(face_named)
                .is_some_and(|f| env.sturdy[f.opposite() as usize]),
            Survive::BelowOccupied => env.sturdy[Face::Down as usize] || env.water,
            Survive::AheadFree => table
                .property(state, "facing")
                .and_then(face_named)
                .is_some_and(|f| !env.sturdy[f as usize]),
        }
    }

    pub fn text(&self, item: &str) -> String {
        let mut out = format!("{item} {} {}", self.block, self.survive.name());
        match &self.procedure {
            Procedure::Plain => {}
            Procedure::AttachFace => out += " proc=attach_face",
            Procedure::Hanging => out += " proc=hanging",
            Procedure::StandingAndWall {
                wall,
                attachment,
                free_standing,
                ..
            } => {
                out += &format!(" proc=wall:{wall}:{}", face_name(*attachment));
                if *free_standing {
                    out += ":free";
                }
            }
            Procedure::Solidify { solid } => out += &format!(" proc=solidify:{solid}"),
            Procedure::Farm { fallback } => out += &format!(" proc=farm:{fallback}"),
        }
        for (name, rule) in &self.properties {
            out += &format!(" {name}={}", rule.text());
        }
        if let Procedure::StandingAndWall {
            wall_properties, ..
        } = &self.procedure
        {
            for (name, rule) in wall_properties {
                out += &format!(" wall.{name}={}", rule.text());
            }
        }
        out
    }
}

/// `state` with the property `name` set to the value called `value`; none if it has no such property
/// or value.
pub fn set(table: &BlockTable, state: StateId, name: &str, value: &str) -> Option<StateId> {
    let block = table.block_of(state);
    let index = table
        .properties(block)
        .iter()
        .position(|p| p.name == name)?;
    let at = table.properties(block)[index]
        .values
        .iter()
        .position(|v| v == value)?;
    table.with(state, index, at)
}

/// The table of block items' rules: `placement_rules.txt`, a line each, `item block survive
/// [proc=...] property=rule ...`.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    items: BTreeMap<String, ItemRule>,
}

impl Rules {
    pub fn parse(text: &str) -> Result<Rules, String> {
        let mut items = BTreeMap::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let at = |e: &str| format!("placement_rules.txt line {}: {e}", n + 1);
            let mut words = line.split_whitespace();
            let item = words.next().ok_or_else(|| at("no item"))?.to_string();
            let block = words.next().ok_or_else(|| at("no block"))?.to_string();
            let survive = words
                .next()
                .and_then(Survive::named)
                .ok_or_else(|| at("no survive rule"))?;
            let mut properties = Vec::new();
            let mut wall_properties = Vec::new();
            let mut procedure = Procedure::Plain;
            for word in words {
                if let Some(proc) = word.strip_prefix("proc=") {
                    let parts: Vec<&str> = proc.split(':').collect();
                    procedure = match parts.as_slice() {
                        ["attach_face"] => Procedure::AttachFace,
                        ["hanging"] => Procedure::Hanging,
                        ["wall", ns, name, face, rest @ ..] => Procedure::StandingAndWall {
                            wall: format!("{ns}:{name}"),
                            attachment: face_named(face).ok_or_else(|| at("an attachment face"))?,
                            free_standing: rest == ["free"],
                            wall_properties: Vec::new(),
                        },
                        ["solidify", ns, name] => Procedure::Solidify {
                            solid: format!("{ns}:{name}"),
                        },
                        ["farm", ns, name] => Procedure::Farm {
                            fallback: format!("{ns}:{name}"),
                        },
                        _ => return Err(at(&format!("procedure {proc:?}"))),
                    };
                    continue;
                }
                let (name, rule) = word
                    .split_once('=')
                    .ok_or_else(|| at("a property without ="))?;
                // A constant keeps its `=`: `facing==north` is the rule `=north`.
                let rule = if let Some(constant) = word.split_once("==") {
                    Rule::Value(constant.1.to_string())
                } else {
                    Rule::parse(rule).ok_or_else(|| at(&format!("rule {rule:?}")))?
                };
                match name.strip_prefix("wall.") {
                    Some(wall) => wall_properties.push((wall.to_string(), rule)),
                    None => properties.push((name.to_string(), rule)),
                }
            }
            if let Procedure::StandingAndWall {
                wall_properties: slot,
                ..
            } = &mut procedure
            {
                *slot = wall_properties;
            }
            items.insert(
                item,
                ItemRule {
                    block,
                    survive,
                    procedure,
                    properties,
                },
            );
        }
        Ok(Rules { items })
    }

    pub fn get(&self, item: &str) -> Option<&ItemRule> {
        self.items.get(item)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl Rules {
    /// The rules this build carries, found from recordings of the game (`placement_rules.txt`).
    pub fn builtin() -> Rules {
        Rules::parse(include_str!("placement_rules.txt")).expect("placement_rules.txt reads")
    }

    /// The state the block item `item` places for `ctx`: by its rule, or, for an item not in the
    /// table (it places its block's default state wherever it can), that.
    pub fn place(
        &self,
        table: &BlockTable,
        item: &str,
        ctx: &Context,
        env: &Surroundings,
    ) -> Option<StateId> {
        match self.get(item) {
            Some(rule) => rule.place(table, ctx, env),
            None => table.block_by_name(item).map(|b| table.default_state(b)),
        }
    }
}

/// One placement the game made, as recorded by `./gradlew placementVectors`: the context, what the
/// place was like, and the state placed (none if it couldn't be placed).
pub struct Recording {
    pub ctx: Context,
    pub env: Surroundings,
    pub result: Option<StateId>,
}

/// The recordings in `text`, by item: for each of 6 clicked faces and 3 places on them, then water
/// (2), sneaking (2), pitch (5) and yaw (16), the order the file runs in.
pub fn read_recordings(table: &BlockTable, text: &str) -> BTreeMap<String, Vec<Recording>> {
    const FACES: [Face; 6] = [
        Face::Down,
        Face::Up,
        Face::North,
        Face::South,
        Face::West,
        Face::East,
    ];
    const CLICKS: [f32; 3] = [0.25, 0.5, 0.75];
    const PITCHES: [f32; 5] = [-80.0, -30.0, 0.0, 30.0, 80.0];
    let click_at = |face: Face, c: f32| match face {
        Face::Down => [c, 0.0, 0.5],
        Face::Up => [c, 1.0, 0.5],
        Face::North => [0.5, c, 0.0],
        Face::South => [0.5, c, 1.0],
        Face::West => [0.0, c, 0.5],
        Face::East => [1.0, c, 0.5],
    };
    let mut out: BTreeMap<String, Vec<Recording>> = BTreeMap::new();
    let mut item = String::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.first() {
            Some(&"item") => item = words[1].to_string(),
            Some(&"face") => {
                let face = FACES[words[1].parse::<usize>().unwrap()];
                let click: usize = words[3].parse().unwrap();
                let mut values = Vec::new();
                for token in &words[4..] {
                    let (value, count) = token.rsplit_once('*').unwrap();
                    values.extend(std::iter::repeat_n(value, count.parse().unwrap()));
                }
                let mut at = 0;
                for wet in 0..2 {
                    for sneak in 0..2 {
                        for pitch in PITCHES {
                            for yaw in 0..16 {
                                let mut sturdy = [false; 6];
                                // The one block there is, the stone clicked, is the way back from the
                                // place the face points to.
                                sturdy[face.opposite() as usize] = true;
                                let result = match values[at] {
                                    "-" | "E" => None,
                                    v => table.from_java_id(v.parse().unwrap()),
                                };
                                out.entry(item.clone()).or_default().push(Recording {
                                    ctx: Context {
                                        face,
                                        click: click_at(face, CLICKS[click]),
                                        yaw: yaw as f32 * 22.5,
                                        pitch,
                                        sneaking: sneak == 1,
                                    },
                                    env: Surroundings {
                                        water: wet == 1,
                                        sturdy,
                                    },
                                    result,
                                });
                                at += 1;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_faces_south_at_yaw_zero_and_turns_west() {
        assert_eq!(horizontal(0.0), Face::South);
        assert_eq!(horizontal(90.0), Face::West);
        assert_eq!(horizontal(180.0), Face::North);
        assert_eq!(horizontal(-90.0), Face::East);
        assert_eq!(horizontal(44.0), Face::South);
        assert_eq!(horizontal(46.0), Face::West);
    }

    #[test]
    fn looking_level_south_the_nearest_directions_start_south_then_the_sides() {
        let d = nearest_looking(0.0, 0.0);
        assert_eq!(d[0], Face::South);
        assert_eq!(d[5], Face::North);
    }

    #[test]
    fn looking_straight_down_the_nearest_is_down() {
        assert_eq!(nearest_looking(0.0, 80.0)[0], Face::Down);
        assert_eq!(nearest_looking(0.0, -80.0)[0], Face::Up);
    }

    #[test]
    fn the_clicked_faces_opposite_comes_first() {
        let ctx = Context {
            face: Face::East,
            click: [1.0, 0.5, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            sneaking: false,
        };
        let d = looking_directions(&ctx);
        assert_eq!(d[0], Face::West);
        // Every direction is still there once.
        let mut sorted: Vec<u8> = d.iter().map(|f| *f as u8).collect();
        sorted.sort_unstable();
        assert_eq!(sorted, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_anvil_turns_a_quarter_from_where_the_player_faces() {
        let ctx = Context {
            face: Face::Up,
            click: [0.5, 1.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            sneaking: false,
        };
        // Facing south, clockwise is west.
        assert_eq!(Source::FacingClockwise.evaluate(&ctx), Face::West);
        assert_eq!(Source::FacingAnticlockwise.evaluate(&ctx), Face::East);
    }

    #[test]
    fn rules_read_and_write_the_same_text() {
        let text = "minecraft:oak_stairs minecraft:oak_stairs always facing=facing half=half waterlogged=water\nminecraft:torch minecraft:torch below proc=wall:minecraft:wall_torch:down\nminecraft:oak_sign minecraft:oak_sign always proc=wall:minecraft:oak_wall_sign:down rotation=rotation wall.waterlogged=water\nminecraft:x minecraft:x always lit==true\n";
        let rules = Rules::parse(text).unwrap();
        assert_eq!(rules.len(), 4);
        for line in text.lines() {
            let item = line.split(' ').next().unwrap();
            assert_eq!(rules.get(item).unwrap().text(item), line);
        }
        assert_eq!(
            rules.get("minecraft:x").unwrap().properties[0].1,
            Rule::Value("true".into())
        );
    }
}
