//! The player's physics against the game's own (DESIGN.md §14 step 4, §11.2): every script of
//! `assets/<release>/vectors/movement.txt` (`./gradlew movementVectors` in `mod/`: the game's player
//! moving through scripted key presses over a flat floor with a lane of obstacles) is replayed here
//! and every tick's position, velocity and flags must match bit for bit. The trace and the block
//! table are Mojang-derived and gitignored, so without them the test says so and passes.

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

/// The level the traces were recorded in (`MovementLevel.java`): the superflat's floor, and a lane of
/// obstacles every eight blocks along z, at x = 4: 1 a slab, 2 a block, 3 a wall, 4 an ice floor.
struct Lanes {
    air: StateId,
    bedrock: StateId,
    dirt: StateId,
    grass: StateId,
    ice: StateId,
    slab: StateId,
    stone: StateId,
}

impl Lanes {
    fn new(table: &BlockTable) -> Self {
        let of = |name: &str| table.default_state(table.block_by_name(name).unwrap());
        Self {
            air: of("minecraft:air"),
            bedrock: of("minecraft:bedrock"),
            dirt: of("minecraft:dirt"),
            grass: of("minecraft:grass_block"),
            ice: of("minecraft:ice"),
            slab: of("minecraft:stone_slab"),
            stone: of("minecraft:stone"),
        }
    }
}

const SURFACE: i32 = -60;

impl Blocks for Lanes {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<StateId> {
        let lane = (z + 4).div_euclid(8);
        Some(match y {
            -64 => self.bedrock,
            -63 | -62 => self.dirt,
            -61 if lane == 4 && x >= 0 => self.ice,
            -61 => self.grass,
            _ if x == 4 && y >= SURFACE => match lane {
                1 if y == SURFACE => self.slab,
                2 if y == SURFACE => self.stone,
                3 if y <= SURFACE + 2 => self.stone,
                _ => self.air,
            },
            _ => self.air,
        })
    }
}

struct Tick {
    position: [u64; 3],
    velocity: [u64; 3],
    flags: u32,
    keys: u32,
}

struct Script {
    name: String,
    lane: i32,
    yaw: f32,
    start_y: f64,
    ticks: Vec<Tick>,
}

fn bits(word: &str) -> u64 {
    u64::from_str_radix(word, 16).unwrap()
}

fn parse(text: &str) -> Vec<Script> {
    let mut scripts: Vec<Script> = Vec::new();
    for line in text.lines() {
        let w: Vec<&str> = line.split(' ').collect();
        if w[0] == "script" {
            scripts.push(Script {
                name: w[1].into(),
                lane: w[2].parse().unwrap(),
                yaw: f32::from_bits(u32::from_str_radix(w[3], 16).unwrap()),
                start_y: f64::from_bits(bits(w[4])),
                ticks: Vec::new(),
            });
        } else {
            scripts.last_mut().unwrap().ticks.push(Tick {
                position: [bits(w[1]), bits(w[2]), bits(w[3])],
                velocity: [bits(w[4]), bits(w[5]), bits(w[6])],
                flags: w[7].parse().unwrap(),
                keys: w[8].parse().unwrap(),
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
    v.map(|b| format!("{:.6}", f64::from_bits(b))).join(" ")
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
    let lanes = Lanes::new(&table);
    let env = Env {
        table: &table,
        blocks: &lanes,
    };
    let mut failures = Vec::new();
    let scripts = parse(&trace);
    for script in &scripts {
        let start = Vec3::new(0.5, script.start_y, f64::from(script.lane * 8) + 0.5);
        let mut player = Player::new(start, script.yaw);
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
    assert!(
        failures.is_empty(),
        "{} of {} scripts differ:\n{}",
        failures.len(),
        scripts.len(),
        failures.join("\n")
    );
}
