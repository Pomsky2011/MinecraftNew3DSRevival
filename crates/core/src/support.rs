//! What a block needs round it to stay (DESIGN.md §13, 2026-12-02): torches need something under
//! them, signs a wall or a floor, plants soil, and when that goes the game takes the block away. The
//! game's `canSurvive` says it block by block in code, so `lcer-build` writes it down from the game's
//! own answers: states that behave alike are a class, and for each class and each side, which
//! neighbour states change whether it stays. `core::neighbours` uses it when a neighbour changes.

use serde::{Deserialize, Serialize};

use crate::block::{Face, StateId};

/// What one kind of block needs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Class {
    /// The sides whose update asks (bit `Face as u8`): a torch asks when the block under it changes,
    /// a sapling whenever any neighbour does.
    pub triggers: u8,
    /// Whether it stays with nothing round it (a cactus does, till a block comes beside it).
    pub stays_on_air: bool,
    /// By side, the neighbour states (a bit each, by state id) that turn the answer round from the
    /// one it has with nothing round it: for a torch, what it can stand on.
    pub differs: [Vec<u64>; 6],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SupportTable {
    pub classes: Vec<Class>,
    /// By state id: its class, or 0 if it always stays.
    pub state_class: Vec<u16>,
}

fn has(bits: &[u64], state: StateId) -> bool {
    let i = state.0 as usize;
    bits.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
}

impl SupportTable {
    pub fn from_bytes(bytes: &[u8]) -> Result<SupportTable, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    fn class(&self, state: StateId) -> Option<&Class> {
        match self.state_class.get(state.0 as usize) {
            Some(&c) if c != 0 => Some(&self.classes[c as usize - 1]),
            _ => None,
        }
    }

    /// Whether `state` stays with `near(side)` beside it on each side (`BlockState.canSurvive`).
    /// A side that isn't known (the world isn't loaded there) counts as not asking for it to go.
    pub fn stays(&self, state: StateId, near: &dyn Fn(Face) -> Option<StateId>) -> bool {
        let Some(class) = self.class(state) else {
            return true;
        };
        let mut turned = false;
        for face in Face::ALL {
            let Some(n) = near(face) else {
                return true;
            };
            turned |= has(&class.differs[face as usize], n);
        }
        class.stays_on_air != turned
    }

    /// Whether the update from `side` takes `state` away: the side asks, and it doesn't stay.
    pub fn goes(&self, state: StateId, side: Face, near: &dyn Fn(Face) -> Option<StateId>) -> bool {
        self.class(state)
            .is_some_and(|c| c.triggers >> side as u8 & 1 != 0)
            && !self.stays(state, near)
    }
}
