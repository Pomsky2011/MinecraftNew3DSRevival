//! The sounds a walking player makes (DESIGN.md §13, 2026-12-02): steps by how far the body has
//! gone, a splash going into water, swimming strokes and a hard landing. The physics reports what
//! happened as `Event`s; this turns them into the game's sounds (`Entity.applyMovementEmissionAndPlaySound`
//! and the player's overrides), checked against the sounds the game's own player makes in the
//! movement traces.

use crate::block::{BlockTable, StateId, flags as block_flags};
use crate::blocksound::{BlockSounds, COMBINATION_STEP, Cue, INSIDE_STEP};
use crate::physics::{Blocks, Emission, Event};

/// A sound made by the player, ready to play where they are. The sounds the game gives a random
/// pitch (swimming, splashing) say so, since the caller owns the random numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub event: String,
    pub volume: f32,
    pub pitch: f32,
    /// The pitch is `1 + (random - random) * 0.4`, which the caller draws.
    pub random_pitch: bool,
}

impl Played {
    fn cue(cue: Cue) -> Self {
        Self {
            event: cue.event.to_string(),
            volume: cue.volume,
            pitch: cue.pitch,
            random_pitch: false,
        }
    }

    fn water(event: &str, volume: f32) -> Self {
        Self {
            event: event.to_string(),
            volume,
            pitch: 1.0,
            random_pitch: true,
        }
    }
}

/// What the steps count between moves.
#[derive(Clone, Debug, PartialEq)]
pub struct StepSounds {
    move_dist: f32,
    next_step: f32,
}

impl Default for StepSounds {
    fn default() -> Self {
        Self {
            move_dist: 0.0,
            next_step: 1.0,
        }
    }
}

type Pos = (i32, i32, i32);

/// A body's `getDeltaMovement` turned into the loudness of its water sounds, as both the splash and
/// the swim stroke do (`scale` is 0.2 for the splash, 0.35 for the stroke).
fn water_volume(v: crate::physics::Vec3, scale: f32) -> f32 {
    let speed =
        (v.x * v.x * f64::from(0.2_f32) + v.y * v.y + v.z * v.z * f64::from(0.2_f32)).sqrt();
    (speed as f32 * scale).min(1.0)
}

pub struct World<'a> {
    pub table: &'a BlockTable,
    pub blocks: &'a dyn Blocks,
    pub sounds: &'a BlockSounds,
}

impl World<'_> {
    fn state(&self, at: Pos) -> Option<StateId> {
        self.blocks.state(at.0, at.1, at.2)
    }

    fn air(&self, state: StateId) -> bool {
        self.table.has_flag(state, block_flags::AIR)
    }

    fn climbable(&self, state: StateId) -> bool {
        self.table.physics(state).climbable
            || self.table.name(self.table.block_of(state)) == "minecraft:powder_snow"
    }
}

impl StepSounds {
    /// The sounds the events of one tick make. `fall_damage` is whether this body takes damage from
    /// falling (not in creative), which is what its landing sounds follow.
    pub fn play(&mut self, world: &World, events: &[Event], fall_damage: bool) -> Vec<Played> {
        let mut out = Vec::new();
        for event in events {
            match event {
                Event::Splash(velocity) => {
                    let volume = water_volume(*velocity, 0.2);
                    out.push(Played::water("minecraft:entity.player.splash", volume));
                }
                Event::Step(e) => self.step(world, e, &mut out),
                Event::Fall {
                    distance, at, feet, ..
                } => {
                    if fall_damage {
                        landing(world, *distance, *at, *feet, &mut out);
                    }
                }
            }
        }
        out
    }

    /// `applyMovementEmissionAndPlaySound` for a player: nothing from a body that is crouched on the
    /// ground; otherwise the distance walked is counted, and past the next whole step the block
    /// under the feet sounds.
    fn step(&mut self, world: &World, e: &Emission, out: &mut Vec<Played>) {
        if e.on_ground && e.shift {
            return;
        }
        let length = e.moved.length();
        let horizontal = (e.moved.x * e.moved.x + e.moved.z * e.moved.z).sqrt();
        let g = (length * f64::from(0.6_f32)) as f32;
        let h = (horizontal * f64::from(0.6_f32)) as f32;
        let Some(on) = world.state(e.on_pos) else {
            return;
        };
        self.move_dist += if world.climbable(on) { g } else { h };
        if self.move_dist > self.next_step && !world.air(on) {
            let same = e.on_pos == e.legacy;
            let mut stepped = false;
            if let Some(state) = world.state(e.legacy) {
                stepped |= emits(world, e, e.legacy, state, true, out);
            }
            if !same {
                stepped |= emits(world, e, e.on_pos, on, false, out);
            }
            if stepped {
                self.next_step = (self.move_dist as i32 + 1) as f32;
            } else if e.in_water {
                self.next_step = (self.move_dist as i32 + 1) as f32;
                out.push(Played::water(
                    "minecraft:entity.player.swim",
                    water_volume(e.velocity, 0.35),
                ));
            }
        }
    }
}

/// `vibrationAndSoundEffectsFromBlock`: whether the body is on something it steps on, and if
/// `sounds`, the step.
fn emits(
    world: &World,
    e: &Emission,
    at: Pos,
    state: StateId,
    sounds: bool,
    out: &mut Vec<Played>,
) -> bool {
    if world.air(state) {
        return false;
    }
    let grounded = e.on_ground || world.climbable(state) || (e.crouching && e.moved.y == 0.0);
    if !grounded || e.swimming {
        return false;
    }
    if sounds {
        player_step(world, e, at, state, out);
    }
    true
}

/// `Player.playStepSound`: in water a stroke and a muffled step; otherwise the block under the
/// feet, or what lies on it (snow, a carpet's combination).
fn player_step(world: &World, e: &Emission, at: Pos, state: StateId, out: &mut Vec<Played>) {
    let sounds = world.sounds;
    if e.in_water {
        out.push(Played::water(
            "minecraft:entity.player.swim",
            water_volume(e.velocity, 0.35),
        ));
        out.push(Played::cue(sounds.muffled_step(state)));
        return;
    }
    let above = (at.0, at.1 + 1, at.2);
    let covering = world
        .state(above)
        .filter(|s| sounds.flags(*s) & (INSIDE_STEP | COMBINATION_STEP) != 0);
    match covering {
        Some(cover) if sounds.flags(cover) & COMBINATION_STEP != 0 => {
            out.push(Played::cue(sounds.step(cover)));
            out.push(Played::cue(sounds.muffled_step(state)));
        }
        Some(cover) => out.push(Played::cue(sounds.step(cover))),
        None => out.push(Played::cue(sounds.step(state))),
    }
}

/// What the body lands on does the first thing (`Block.fallOn`), most blocks letting the fall hurt
/// as it is, some softening it (hay, honey, a bed), some taking it all (a slime block), powder snow
/// only making its own sound.
fn landing(world: &World, distance: f64, at: Pos, feet: Pos, out: &mut Vec<Played>) {
    let Some(state) = world.state(at) else {
        return;
    };
    let name = world.table.name(world.table.block_of(state));
    let plain = |event: &str| Played {
        event: event.to_string(),
        volume: 1.0,
        pitch: 1.0,
        random_pitch: false,
    };
    match name {
        "minecraft:slime_block" => {}
        "minecraft:powder_snow" => {
            if distance >= 4.0 {
                out.push(plain(if distance < 7.0 {
                    "minecraft:entity.player.small_fall"
                } else {
                    "minecraft:entity.player.big_fall"
                }));
            }
        }
        "minecraft:hay_block" => {
            hurt_sounds(world, distance, 0.2, feet, out);
        }
        "minecraft:honey_block" => {
            out.push(plain("minecraft:block.honey_block.slide"));
            if hurt_sounds(world, distance, 0.2, feet, out) {
                out.push(Played::cue(world.sounds.fall(state)));
            }
        }
        n if n.ends_with("_bed") => {
            hurt_sounds(world, distance * 0.5, 1.0, feet, out);
        }
        _ => {
            hurt_sounds(world, distance, 1.0, feet, out);
        }
    }
}

/// `LivingEntity.causeFallDamage`: a fall of more than three blocks (scaled by what it landed on)
/// hurts, with the sound of a small or a big fall and the landing sound of the block the feet are in.
/// Whether it did.
fn hurt_sounds(world: &World, distance: f64, scale: f32, feet: Pos, out: &mut Vec<Played>) -> bool {
    let damage = ((distance + 1.0e-6 - 3.0) * f64::from(scale)).floor() as i32;
    if damage <= 0 {
        return false;
    }
    out.push(Played {
        event: if damage > 4 {
            "minecraft:entity.player.big_fall"
        } else {
            "minecraft:entity.player.small_fall"
        }
        .to_string(),
        volume: 1.0,
        pitch: 1.0,
        random_pitch: false,
    });
    if let Some(state) = world.state(feet)
        && !world.air(state)
    {
        out.push(Played::cue(world.sounds.fall(state)));
    }
    true
}
