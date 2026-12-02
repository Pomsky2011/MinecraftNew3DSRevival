//! Block shapes for aiming and placing (DESIGN.md §13, 2026-12-02): the outline a player points at,
//! the interaction shape that overrides which face is hit (composters, cauldrons), whether a block
//! can be built over, and how a block's position shifts it. `lcer-build` writes `shapes.bin` from the
//! game's own dump of them; the shapes are as the game gives them at the origin.

use std::borrow::Cow;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::block::StateId;

/// One box of a shape: `[min x, min y, min z, max x, max y, max z]` within the block.
pub type Box6 = [f64; 6];

/// What a state has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateShape {
    /// Indexes of its outline and its interaction shape among the table's shapes.
    pub outline: u32,
    pub interaction: u32,
    /// How far the game's offset function shifts the block at the origin; the outline below has
    /// that shift in it when `moves` is set. All zero for a block with no offset function.
    pub offset: [f64; 3],
    /// Whether the outline follows the offset (flowers, bamboo), rather than the offset being only
    /// how the model is drawn (grass).
    pub moves: bool,
    /// Whether a block may be placed where this one is (tall grass, snow layers, water).
    pub replaceable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShapeTable {
    /// Distinct shapes; the first is empty.
    pub shapes: Vec<Vec<Box6>>,
    /// By dense state id.
    pub states: Vec<StateShape>,
}

impl ShapeTable {
    pub fn from_bytes(bytes: &[u8]) -> Result<ShapeTable, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    fn state(&self, state: StateId) -> &StateShape {
        &self.states[state.0 as usize]
    }

    /// The outline of `state` at the block (`x`, `z`), within the block: as at the origin, moved by
    /// the difference of the offset there and at the origin for a block whose outline follows it.
    pub fn outline(&self, state: StateId, x: i32, z: i32) -> Cow<'_, [Box6]> {
        let s = self.state(state);
        let boxes = &self.shapes[s.outline as usize];
        if !s.moves {
            return Cow::Borrowed(boxes);
        }
        let now = offset_at(s.offset, x, z);
        let d = [0, 1, 2].map(|i| now[i] - s.offset[i]);
        Cow::Owned(
            boxes
                .iter()
                .map(|b| {
                    [
                        b[0] + d[0],
                        b[1] + d[1],
                        b[2] + d[2],
                        b[3] + d[0],
                        b[4] + d[1],
                        b[5] + d[2],
                    ]
                })
                .collect(),
        )
    }

    pub fn interaction(&self, state: StateId) -> &[Box6] {
        &self.shapes[self.state(state).interaction as usize]
    }

    pub fn replaceable(&self, state: StateId) -> bool {
        self.state(state).replaceable
    }
}

/// `Mth.getSeed(x, 0, z)`: the game multiplies `x` as an int (so it wraps) and `z` as a long.
fn seed(x: i32, z: i32) -> i64 {
    let l = i64::from(x.wrapping_mul(3129871)) ^ (i64::from(z) * 116129781);
    let l = l
        .wrapping_mul(l)
        .wrapping_mul(42317861)
        .wrapping_add(l.wrapping_mul(11));
    l >> 16
}

/// The game's offset function at the block (`x`, `z`), for a block whose offset at the origin is
/// `at_origin`: the origin tells the limits (the horizontal one is minus its x, the vertical
/// maximum minus its y, as the formulas give at a seed of 0), and a block with no offset function
/// has none.
pub fn offset_at(at_origin: [f64; 3], x: i32, z: i32) -> [f64; 3] {
    if at_origin == [0.0; 3] {
        return [0.0; 3];
    }
    let limit = (-at_origin[0]) as f32;
    let l = seed(x, z);
    let nibble = |shift: u32| ((l >> shift & 15) as f32 / 15.0_f32) as f64;
    let clamp = |v: f64| mth_clamp(v, -f64::from(limit), f64::from(limit));
    let dx = clamp((nibble(0) - 0.5) * 0.5);
    let dz = clamp((nibble(8) - 0.5) * 0.5);
    let dy = if at_origin[1] != 0.0 {
        (nibble(4) - 1.0) * (-at_origin[1])
    } else {
        0.0
    };
    [dx, dy, dz]
}

/// `Mth.clamp(double, double, double)`.
fn mth_clamp(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

/// Builds a table from a state's shapes as it is read, sharing equal shapes.
#[derive(Default)]
pub struct ShapeBuilder {
    table: ShapeTable,
    seen: HashMap<Vec<[u64; 6]>, u32>,
}

impl ShapeBuilder {
    pub fn new(states: usize) -> ShapeBuilder {
        let mut b = ShapeBuilder::default();
        b.table.shapes.push(Vec::new());
        b.seen.insert(Vec::new(), 0);
        b.table.states = vec![
            StateShape {
                outline: 0,
                interaction: 0,
                offset: [0.0; 3],
                moves: false,
                replaceable: false,
            };
            states
        ];
        b
    }

    pub fn shape(&mut self, boxes: Vec<Box6>) -> u32 {
        let key: Vec<[u64; 6]> = boxes.iter().map(|b| b.map(f64::to_bits)).collect();
        if let Some(&i) = self.seen.get(&key) {
            return i;
        }
        let i = self.table.shapes.len() as u32;
        self.table.shapes.push(boxes);
        self.seen.insert(key, i);
        i
    }

    pub fn set(&mut self, state: StateId, shape: StateShape) {
        self.table.states[state.0 as usize] = shape;
    }

    pub fn finish(self) -> ShapeTable {
        self.table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_without_an_offset_function_has_none() {
        assert_eq!(offset_at([0.0; 3], 5, -7), [0.0; 3]);
    }

    #[test]
    fn the_offset_at_the_origin_is_the_one_it_was_read_from() {
        // A flower: a quarter back in x and z (the formulas at a seed of 0).
        let origin = [-0.25, 0.0, -0.25];
        assert_eq!(offset_at(origin, 0, 0), origin);
        // And one with a vertical range too (grass's 0.2, as a float widened).
        let tall = [-0.25, -f64::from(0.2_f32), -0.25];
        assert_eq!(offset_at(tall, 0, 0), tall);
    }

    #[test]
    fn offsets_stay_within_their_limits_and_vary() {
        let origin = [-0.25, 0.0, -0.25];
        let mut seen = std::collections::HashSet::new();
        for x in -20..20 {
            for z in -20..20 {
                let o = offset_at(origin, x, z);
                assert!(o[0].abs() <= 0.25 && o[2].abs() <= 0.25 && o[1] == 0.0);
                seen.insert((o[0].to_bits(), o[2].to_bits()));
            }
        }
        assert!(seen.len() > 50, "{}", seen.len());
    }

    #[test]
    fn a_smaller_limit_clamps() {
        // A limit of 0.125: no offset is farther than that.
        let origin = [-0.125, 0.0, -0.125];
        for x in -10..10 {
            let o = offset_at(origin, x, x * 3);
            assert!(o[0].abs() <= 0.125 && o[2].abs() <= 0.125);
        }
    }

    #[test]
    fn a_shape_that_follows_the_offset_moves_by_its_change() {
        let mut b = ShapeBuilder::new(1);
        let outline = b.shape(vec![[0.125, 0.0, 0.125, 0.875, 0.5, 0.875]]);
        b.set(
            StateId(0),
            StateShape {
                outline,
                interaction: 0,
                offset: [-0.25, 0.0, -0.25],
                moves: true,
                replaceable: false,
            },
        );
        let t = b.finish();
        // At the origin: as stored. Elsewhere: shifted by that place's offset less the origin's.
        assert_eq!(
            t.outline(StateId(0), 0, 0).as_ref(),
            &[[0.125, 0.0, 0.125, 0.875, 0.5, 0.875]]
        );
        let here = offset_at([-0.25, 0.0, -0.25], 3, 9);
        let moved = t.outline(StateId(0), 3, 9);
        assert_eq!(moved[0][0], 0.125 + (here[0] + 0.25));
        assert_eq!(moved[0][5], 0.875 + (here[2] + 0.25));
    }
}
