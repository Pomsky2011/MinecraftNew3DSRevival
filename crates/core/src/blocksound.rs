//! The sounds blocks make (DESIGN.md §13, 2026-12-02): each state has a sound type (the game's
//! `SoundType`: a volume and pitch and five events, for breaking, stepping, placing, hitting and
//! falling), and what is played, how loud and how high, is arithmetic on those the game does where
//! the sound happens. `lcer-build` writes `blocksounds.bin` from the game's own dump.

use serde::{Deserialize, Serialize};

use crate::block::StateId;

/// One sound type.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SoundType {
    pub volume: f32,
    pub pitch: f32,
    pub breaking: String,
    pub step: String,
    pub place: String,
    pub hit: String,
    pub fall: String,
}

/// Tags that change how a block sounds under a walker.
pub const INSIDE_STEP: u8 = 1;
pub const COMBINATION_STEP: u8 = 2;
pub const CRYSTAL: u8 = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockSounds {
    pub types: Vec<SoundType>,
    /// By state id: its sound type.
    pub state_type: Vec<u8>,
    /// By state id: the tags above that it is in.
    pub flags: Vec<u8>,
}

/// A sound to play: the event, and the volume and pitch the game asks for it with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue<'a> {
    pub event: &'a str,
    pub volume: f32,
    pub pitch: f32,
}

impl BlockSounds {
    pub fn from_bytes(bytes: &[u8]) -> Result<BlockSounds, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    pub fn sound_type(&self, state: StateId) -> &SoundType {
        &self.types[self.state_type[state.0 as usize] as usize]
    }

    pub fn flags(&self, state: StateId) -> u8 {
        self.flags[state.0 as usize]
    }

    /// Placing a block (`BlockItem.place`).
    pub fn placed(&self, state: StateId) -> Cue<'_> {
        let t = self.sound_type(state);
        Cue {
            event: &t.place,
            volume: (t.volume + 1.0) / 2.0,
            pitch: t.pitch * 0.8,
        }
    }

    /// Breaking one (level event 2001).
    pub fn broken(&self, state: StateId) -> Cue<'_> {
        let t = self.sound_type(state);
        Cue {
            event: &t.breaking,
            volume: (t.volume + 1.0) / 2.0,
            pitch: t.pitch * 0.8,
        }
    }

    /// Hitting one while mining it (every fourth tick of `continueDestroyBlock`).
    pub fn hit(&self, state: StateId) -> Cue<'_> {
        let t = self.sound_type(state);
        Cue {
            event: &t.hit,
            volume: (t.volume + 1.0) / 8.0,
            pitch: t.pitch * 0.5,
        }
    }

    /// A step on it (`Entity.playStepSound`).
    pub fn step(&self, state: StateId) -> Cue<'_> {
        let t = self.sound_type(state);
        Cue {
            event: &t.step,
            volume: t.volume * 0.15,
            pitch: t.pitch,
        }
    }

    /// A step made quieter, as through water or a carpet over it (`playMuffledStepSound`).
    pub fn muffled_step(&self, state: StateId) -> Cue<'_> {
        let t = self.sound_type(state);
        Cue {
            event: &t.step,
            volume: t.volume * 0.05,
            pitch: t.pitch * 0.8,
        }
    }

    /// Landing hard on it (`playBlockFallSound`).
    pub fn fall(&self, state: StateId) -> Cue<'_> {
        let t = self.sound_type(state);
        Cue {
            event: &t.fall,
            volume: t.volume * 0.5,
            pitch: t.pitch * 0.75,
        }
    }
}
