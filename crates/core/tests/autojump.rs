//! Auto-jump (DESIGN.md §14 step 4): a player walking into a block a step high hops onto it when the
//! option is on, and not otherwise. This is checked on small worlds built by hand, not against the
//! game: its algorithm lives in `LocalPlayer`, which needs a connection to run, so there is no
//! recorded trace of it. The block table is Mojang-derived and gitignored; without it the tests
//! say so and pass.

use std::collections::HashMap;
use std::fs;

use lcer_core::block::{BlockTable, StateId};
use lcer_core::physics::{Blocks, Env, Input, Player, Vec3};

const BLOCKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/romfs/blocks.bin"
);

/// A flat stone floor with a top at y = -60 and whatever else is placed on it.
struct World {
    floor: StateId,
    air: StateId,
    placed: HashMap<(i32, i32, i32), StateId>,
}

impl Blocks for World {
    fn state(&self, x: i32, y: i32, z: i32) -> Option<StateId> {
        Some(match self.placed.get(&(x, y, z)) {
            Some(&state) => state,
            None if y <= -61 => self.floor,
            None => self.air,
        })
    }
}

struct Setup {
    table: BlockTable,
}

fn setup() -> Option<Setup> {
    let bytes = fs::read(BLOCKS).ok().or_else(|| {
        eprintln!("note: {BLOCKS} is absent (lcer-build first)");
        None
    })?;
    Some(Setup {
        table: BlockTable::from_bytes(&bytes).unwrap(),
    })
}

impl Setup {
    fn state(&self, name: &str) -> StateId {
        self.table
            .default_state(self.table.block_by_name(name).unwrap())
    }

    /// A world with `blocks` placed across the lane z = -2..=2 at x and y.
    fn world(&self, blocks: &[(i32, i32, &str)]) -> World {
        let mut placed = HashMap::new();
        for &(x, y, name) in blocks {
            for z in -2..=2 {
                placed.insert((x, y, z), self.state(name));
            }
        }
        World {
            floor: self.state("minecraft:stone"),
            air: self.state("minecraft:air"),
            placed,
        }
    }

    /// Walks east from x = 0.5 on the floor, pressing `keys`, for `ticks`; where it ends, and the
    /// highest it got on the way.
    fn walk_high(
        &self,
        world: &World,
        hop: bool,
        keys: Input,
        yaw: f32,
        ticks: u32,
    ) -> (Player, f64) {
        let env = Env {
            table: &self.table,
            blocks: world,
        };
        let mut player = Player::new(Vec3::new(0.5, -60.0, 0.5), yaw);
        player.auto_jump = hop;
        let mut highest = player.position.y;
        for _ in 0..ticks {
            player.tick(&env, keys);
            highest = highest.max(player.position.y);
        }
        (player, highest)
    }

    fn walk(&self, world: &World, hop: bool, keys: Input, yaw: f32, ticks: u32) -> Player {
        self.walk_high(world, hop, keys, yaw, ticks).0
    }
}

const EAST: f32 = -90.0;

fn forward() -> Input {
    Input {
        forward: true,
        ..Input::default()
    }
}

#[test]
fn a_block_in_the_way_is_hopped_onto_with_the_option_on() {
    let Some(s) = setup() else { return };
    let world = s.world(&[(3, -60, "minecraft:stone")]);
    let (player, highest) = s.walk_high(&world, true, forward(), EAST, 40);
    // It went over the block and on (and down the far side), and was up on top of it on the way.
    assert!(player.position.x > 4.0, "x {}", player.position.x);
    assert!(highest >= -59.0, "highest {highest}");
}

#[test]
fn the_same_block_stops_a_player_with_the_option_off() {
    let Some(s) = setup() else { return };
    let world = s.world(&[(3, -60, "minecraft:stone")]);
    let player = s.walk(&world, false, forward(), EAST, 40);
    assert!(player.position.x < 3.0, "x {}", player.position.x);
    assert_eq!(player.position.y, -60.0);
}

#[test]
fn two_blocks_high_is_no_step() {
    let Some(s) = setup() else { return };
    let world = s.world(&[(3, -60, "minecraft:stone"), (3, -59, "minecraft:stone")]);
    let player = s.walk(&world, true, forward(), EAST, 40);
    assert!(player.position.x < 3.0, "x {}", player.position.x);
    assert_eq!(player.position.y, -60.0);
}

#[test]
fn a_slab_needs_no_hop_and_is_walked_up() {
    let Some(s) = setup() else { return };
    let world = s.world(&[(3, -60, "minecraft:stone_slab")]);
    let (player, highest) = s.walk_high(&world, true, forward(), EAST, 40);
    assert!(player.position.x > 4.0);
    // Stepped up to the slab's top and no higher: no hop.
    assert_eq!(highest, -59.5);
}

#[test]
fn sneaking_does_not_hop() {
    let Some(s) = setup() else { return };
    let world = s.world(&[(3, -60, "minecraft:stone")]);
    let keys = Input {
        shift: true,
        ..forward()
    };
    let player = s.walk(&world, true, keys, EAST, 80);
    assert!(player.position.x < 3.0, "x {}", player.position.x);
    assert_eq!(player.position.y, -60.0);
}

#[test]
fn walking_backwards_into_a_block_does_not_hop() {
    let Some(s) = setup() else { return };
    // Facing east, backing west into a block at x = -2.
    let world = s.world(&[(-3, -60, "minecraft:stone")]);
    let keys = Input {
        backward: true,
        ..Input::default()
    };
    let player = s.walk(&world, true, keys, EAST, 40);
    assert!(player.position.x > -2.0, "x {}", player.position.x);
    assert_eq!(player.position.y, -60.0);
}

#[test]
fn a_hop_comes_a_tick_after_the_move_that_found_the_block() {
    let Some(s) = setup() else { return };
    let world = s.world(&[(3, -60, "minecraft:stone")]);
    let env = Env {
        table: &s.table,
        blocks: &world,
    };
    let mut player = Player::new(Vec3::new(0.5, -60.0, 0.5), EAST);
    player.auto_jump = true;
    // Until it reaches the block it stays on the floor.
    let mut left_ground_at = None;
    for tick in 0..40 {
        player.tick(&env, forward());
        if left_ground_at.is_none() && player.position.y > -60.0 {
            left_ground_at = Some((tick, player.position.x));
        }
    }
    let (_, x) = left_ground_at.expect("it hopped");
    // The block's face is at x = 3 and the player's half-width 0.3, so it hops from about 2.7.
    assert!((2.3..2.8).contains(&x), "hopped from x {x}");
}
