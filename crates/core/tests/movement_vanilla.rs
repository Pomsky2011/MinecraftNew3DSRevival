//! The player's physics against the game's own (DESIGN.md §14 step 4, §11.2): every script of
//! `assets/<release>/vectors/movement.txt` (`./gradlew movementVectors` in `mod/`: the game's player
//! moving through scripted key presses over a flat floor with a lane of obstacles) is replayed here
//! and every tick's position, velocity and flags must match bit for bit. The trace and the block
//! table are Mojang-derived and gitignored, so without them the test says so and passes.

use std::collections::HashMap;
use std::fs;

use lcer_core::block::{BlockTable, StateId};
use lcer_core::physics::{Blocks, Env, Input, Player, Vec3};

const BLOCKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/romfs/blocks.bin"
);
const TRACE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/vectors/movement.txt"
);

/// The level the traces were recorded in (`MovementLevel.java`), as the trace file describes it: the
/// superflat's floor, and lanes along z every eight blocks, each with its own floor from x = 0 and
/// blocks placed across the whole lane at an x and y.
struct Level {
    air: StateId,
    bedrock: StateId,
    dirt: StateId,
    grass: StateId,
    /// By lane: its floor, if special, and its placements (x, y, state).
    floors: HashMap<i32, StateId>,
    places: HashMap<i32, Vec<(i32, i32, StateId)>>,
}

impl Level {
    fn new(table: &BlockTable, text: &str) -> Self {
        let of = |name: &str| table.default_state(table.block_by_name(name).unwrap());
        let java = |id: &str| table.from_java_id(id.parse().unwrap()).unwrap();
        let mut level = Self {
            air: of("minecraft:air"),
            bedrock: of("minecraft:bedrock"),
            dirt: of("minecraft:dirt"),
            grass: of("minecraft:grass_block"),
            floors: HashMap::new(),
            places: HashMap::new(),
        };
        for line in text.lines() {
            let w: Vec<&str> = line.split(' ').collect();
            match w[0] {
                "lane" => {
                    level.floors.insert(w[1].parse().unwrap(), java(w[2]));
                }
                "place" => level
                    .places
                    .entry(w[1].parse().unwrap())
                    .or_default()
                    .push((w[2].parse().unwrap(), w[3].parse().unwrap(), java(w[4]))),
                _ => {}
            }
        }
        level
    }
}

impl Blocks for Level {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<StateId> {
        let lane = (z + 4).div_euclid(8);
        if let Some(places) = self.places.get(&lane)
            && let Some(&(_, _, state)) = places.iter().find(|p| p.0 == x && p.1 == y)
        {
            return Some(state);
        }
        Some(match y {
            -64 => self.bedrock,
            -63 | -62 => self.dirt,
            -61 => match self.floors.get(&lane) {
                Some(&floor) if x >= 0 => floor,
                _ => self.grass,
            },
            _ => self.air,
        })
    }
}

/// Scripts of physics not written yet: they are replayed and reported, not asserted. Each prefix
/// comes off as its physics lands.
const PENDING: &[&str] = &[];

struct Tick {
    position: [u64; 3],
    velocity: [u64; 3],
    flags: u32,
    keys: u32,
    /// The sounds the game played in this tick: event, volume bits, pitch bits.
    sounds: Vec<(String, u32, u32)>,
}

struct Script {
    name: String,
    lane: i32,
    yaw: f32,
    start_y: f64,
    start_x: f64,
    x_rot: f32,
    ticks: Vec<Tick>,
}

fn bits(word: &str) -> u64 {
    u64::from_str_radix(word, 16).unwrap()
}

fn parse(text: &str) -> Vec<Script> {
    let mut scripts: Vec<Script> = Vec::new();
    for line in text.lines() {
        let w: Vec<&str> = line.split(' ').collect();
        if w[0] == "lane" || w[0] == "place" {
            continue;
        }
        if w[0] == "script" {
            scripts.push(Script {
                name: w[1].into(),
                lane: w[2].parse().unwrap(),
                yaw: f32::from_bits(u32::from_str_radix(w[3], 16).unwrap()),
                start_y: f64::from_bits(bits(w[4])),
                start_x: f64::from_bits(bits(w[5])),
                x_rot: f32::from_bits(u32::from_str_radix(w[6], 16).unwrap()),
                ticks: Vec::new(),
            });
        } else if w[0] == "sound" {
            let tick = w[1].parse::<usize>().unwrap();
            let bits = |i: usize| u32::from_str_radix(w[i], 16).unwrap();
            scripts.last_mut().unwrap().ticks[tick].sounds.push((
                w[2].to_string(),
                bits(3),
                bits(4),
            ));
        } else {
            scripts.last_mut().unwrap().ticks.push(Tick {
                position: [bits(w[1]), bits(w[2]), bits(w[3])],
                velocity: [bits(w[4]), bits(w[5]), bits(w[6])],
                flags: w[7].parse().unwrap(),
                keys: w[8].parse().unwrap(),
                sounds: Vec::new(),
            });
        }
    }
    scripts
}

fn input(keys: u32) -> Input {
    Input {
        forward: keys & 1 != 0,
        backward: keys & 2 != 0,
        left: keys & 4 != 0,
        right: keys & 8 != 0,
        jump: keys & 16 != 0,
        shift: keys & 32 != 0,
        sprint: keys & 64 != 0,
    }
}

fn flags(player: &Player) -> u32 {
    u32::from(player.on_ground)
        | u32::from(player.horizontal_collision) << 1
        | u32::from(player.vertical_collision) << 2
        | u32::from(player.sprinting) << 3
        | u32::from(player.is_crouching()) << 4
        | u32::from(player.minor_horizontal_collision) << 5
}

fn hex3(v: [u64; 3]) -> String {
    let decimals = v.map(|b| format!("{:.6}", f64::from_bits(b))).join(" ");
    let bits = v.map(|b| format!("{b:016x}")).join(" ");
    format!("{decimals}  [{bits}]")
}

#[test]
fn our_player_moves_as_the_games_does() {
    let (Ok(table), Ok(trace)) = (fs::read(BLOCKS), fs::read_to_string(TRACE)) else {
        eprintln!(
            "note: {BLOCKS} or {TRACE} is absent (lcer-build, then `./gradlew movementVectors`)"
        );
        return;
    };
    let table = BlockTable::from_bytes(&table).unwrap();
    let lanes = Level::new(&table, &trace);
    let env = Env {
        table: &table,
        blocks: &lanes,
    };
    let mut failures = Vec::new();
    let scripts = parse(&trace);
    for script in &scripts {
        let start = Vec3::new(
            script.start_x,
            script.start_y,
            f64::from(script.lane * 8) + 0.5,
        );
        let mut player = Player::new(start, script.yaw);
        player.pitch = script.x_rot;
        for (n, tick) in script.ticks.iter().enumerate() {
            player.tick(&env, input(tick.keys));
            let position =
                [player.position.x, player.position.y, player.position.z].map(f64::to_bits);
            let velocity =
                [player.velocity.x, player.velocity.y, player.velocity.z].map(f64::to_bits);
            let ours = flags(&player);
            if std::env::var("LCER_TRACE_DEBUG").is_ok_and(|n| n == script.name) {
                eprintln!(
                    "{} t{n:2} keys {:3}  game x {:9.6} vx {:9.6} fl {:2}  ours x {:9.6} vx {:9.6} fl {:2}",
                    script.name,
                    tick.keys,
                    f64::from_bits(tick.position[0]),
                    f64::from_bits(tick.velocity[0]),
                    tick.flags,
                    player.position.x,
                    player.velocity.x,
                    ours
                );
            }
            if position != tick.position || velocity != tick.velocity || ours != tick.flags {
                failures.push(format!(
                    "{} tick {n}:\n   game pos {} vel {} flags {}\n   ours pos {} vel {} flags {}",
                    script.name,
                    hex3(tick.position),
                    hex3(tick.velocity),
                    tick.flags,
                    hex3(position),
                    hex3(velocity),
                    ours
                ));
                // The rest of a script that has gone wrong says nothing more.
                break;
            }
        }
    }
    let (pending, failures): (Vec<_>, Vec<_>) = failures
        .into_iter()
        .partition(|f| PENDING.iter().any(|p| f.starts_with(p)));
    if !pending.is_empty() {
        eprintln!(
            "note: {} pending scripts differ, as expected: {}",
            pending.len(),
            pending
                .iter()
                .map(|f| f.split(' ').next().unwrap())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    assert!(
        failures.is_empty(),
        "{} of {} scripts differ:\n{}",
        failures.len(),
        scripts.len(),
        failures.join("\n")
    );
}

/// Sounds the game makes in scripts where a block acts on a body inside it, not from walking or
/// landing (honey's slide down a wall, a one-in-five chance each tick); not written yet.
const NOT_WRITTEN: &[(&str, &str)] = &[("honey_slide", "minecraft:block.honey_block.slide")];

#[test]
fn our_player_sounds_as_the_games_does() {
    let (Ok(table), Ok(trace), Ok(sounds)) = (
        fs::read(BLOCKS),
        fs::read_to_string(TRACE),
        fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/1.21.11/romfs/blocksounds.bin"
        )),
    ) else {
        eprintln!("note: blocks.bin, movement.txt or blocksounds.bin is absent");
        return;
    };
    let table = BlockTable::from_bytes(&table).unwrap();
    let block_sounds = lcer_core::blocksound::BlockSounds::from_bytes(&sounds).unwrap();
    let lanes = Level::new(&table, &trace);
    let env = Env {
        table: &table,
        blocks: &lanes,
    };
    let world = lcer_core::stepsound::World {
        table: &table,
        blocks: &lanes,
        sounds: &block_sounds,
    };
    let (mut heard, mut failures) = (0, Vec::new());
    for script in &parse(&trace) {
        let start = Vec3::new(
            script.start_x,
            script.start_y,
            f64::from(script.lane * 8) + 0.5,
        );
        let mut player = Player::new(start, script.yaw);
        player.pitch = script.x_rot;
        let mut steps = lcer_core::stepsound::StepSounds::default();
        for (n, tick) in script.ticks.iter().enumerate() {
            player.tick(&env, input(tick.keys));
            if std::env::var("LCER_SOUND_DEBUG").is_ok_and(|n| n == script.name) {
                eprintln!(
                    "{} t{n} in_water {} events {:?}",
                    script.name, player.in_water, player.events
                );
            }
            let ours = steps.play(&world, &player.events, true);
            let game: Vec<&(String, u32, u32)> = tick
                .sounds
                .iter()
                .filter(|s| !NOT_WRITTEN.contains(&(script.name.as_str(), s.0.as_str())))
                .collect();
            heard += game.len();
            let same = ours.len() == game.len()
                && ours.iter().zip(&game).all(|(o, g)| {
                    o.event == g.0
                        && o.volume.to_bits() == g.1
                        && (o.random_pitch || o.pitch.to_bits() == g.2)
                });
            if !same {
                failures.push(format!(
                    "{} tick {n}:\n   game {:?}\n   ours {:?}",
                    script.name,
                    game.iter()
                        .map(|g| format!(
                            "{} v{} p{}",
                            g.0,
                            f32::from_bits(g.1),
                            f32::from_bits(g.2)
                        ))
                        .collect::<Vec<_>>(),
                    ours.iter()
                        .map(|o| format!("{} v{} p{}", o.event, o.volume, o.pitch))
                        .collect::<Vec<_>>()
                ));
                break;
            }
        }
    }
    eprintln!("{heard} sounds heard in the game's traces");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
