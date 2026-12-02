//! Clouds (DESIGN.md §13, 2026-12-02): a grid of cells from the game's `clouds.png` (a cell is empty
//! where the picture is nearly clear), each a box 12 blocks across and 4 high at the dimension's
//! cloud height, drifting 0.6 blocks a second, drawn "fancy" (with sides, as the game's Fancy
//! clouds). This module holds the grid, where the camera is in it, and which faces of which cells
//! are drawn (the game's rules: only those facing the camera, and the inside of the nearest cells
//! when the camera is in a cloud); the client turns that into triangles.

use serde::{Deserialize, Serialize};

/// A cell's side in blocks, and its height.
pub const CELL_SIZE: f32 = 12.0;
pub const CELL_HEIGHT: f32 = 4.0;
/// The picture's width in cells is how many 400-tick steps a lap of the drift takes.
const TICKS_PER_CELL: i64 = 400;
/// How far the clouds drift each tick (0.6 blocks a second), as a float, as the game's.
const DRIFT_PER_TICK: f32 = 0.030000001;
/// The picture's alpha under which a cell counts as empty.
const EMPTY_BELOW: u8 = 10;

/// A face of a cell, in the game's order (which the client's vertex tables follow).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// A face to draw: of the cell this far (in cells) east and south of the camera's, and whether it
/// is the inside of a cloud the camera is in (drawn turned about, the top's brightness).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub x: i32,
    pub z: i32,
    pub side: Side,
    pub inside: bool,
}

/// Where the camera is against the cloud layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Above,
    Inside,
    Below,
}

impl Level {
    /// `height` is the cloud layer's bottom less the camera's height.
    pub fn of(height: f32) -> Level {
        if height + CELL_HEIGHT < 0.0 {
            Level::Above
        } else if height > 0.0 {
            Level::Below
        } else {
            Level::Inside
        }
    }
}

/// Which cells hold cloud: `clouds.bin`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudGrid {
    pub width: u32,
    pub height: u32,
    /// One bit a cell, rows of `width`, low bit first.
    bits: Vec<u8>,
}

impl CloudGrid {
    /// From the picture's alpha, `width * height` of them, a row at a time.
    pub fn from_alpha(width: u32, height: u32, alpha: impl IntoIterator<Item = u8>) -> CloudGrid {
        let mut bits = vec![0u8; (width * height).div_ceil(8) as usize];
        for (i, a) in alpha.into_iter().enumerate() {
            if a >= EMPTY_BELOW {
                bits[i / 8] |= 1 << (i % 8);
            }
        }
        CloudGrid {
            width,
            height,
            bits,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<CloudGrid, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    /// Whether the cell is cloud; the grid repeats in both directions.
    pub fn occupied(&self, x: i32, z: i32) -> bool {
        let x = x.rem_euclid(self.width as i32) as u32;
        let z = z.rem_euclid(self.height as i32) as u32;
        let i = (z * self.width + x) as usize;
        self.bits[i / 8] >> (i % 8) & 1 != 0
    }

    /// The camera's cell and where it is within it, as the game works it out: the clouds drift with
    /// the game time (and the part of a tick drawn between), and the grid starts a little north.
    pub fn locate(&self, camera_x: f64, camera_z: f64, game_time: i64, partial: f32) -> Place {
        let lap = i64::from(self.width) * TICKS_PER_CELL;
        let drift = (game_time % lap) as f32 + partial;
        let mut x = camera_x + f64::from(drift * DRIFT_PER_TICK);
        let mut z = camera_z + f64::from(3.96_f32);
        let (w, h) = (f64::from(self.width) * 12.0, f64::from(self.height) * 12.0);
        x -= (x / w).floor() * w;
        z -= (z / h).floor() * h;
        let (cell_x, cell_z) = ((x / 12.0).floor() as i32, (z / 12.0).floor() as i32);
        Place {
            cell_x,
            cell_z,
            offset_x: (x - f64::from(cell_x as f32 * 12.0)) as f32,
            offset_z: (z - f64::from(cell_z as f32 * 12.0)) as f32,
        }
    }

    /// The faces to draw of the cells within `radius` cells of the camera's, nearest first.
    pub fn faces(&self, cell_x: i32, cell_z: i32, radius: i32, level: Level) -> Vec<Face> {
        let mut out = Vec::new();
        for n in 0..=2 * radius {
            for o in -n..=n {
                let p = n - o.abs();
                if p >= 0 && p <= radius && o * o + p * p <= radius * radius {
                    if p != 0 {
                        self.cell_faces(&mut out, cell_x, cell_z, o, -p, level);
                    }
                    self.cell_faces(&mut out, cell_x, cell_z, o, p, level);
                }
            }
        }
        out
    }

    fn cell_faces(&self, out: &mut Vec<Face>, cx: i32, cz: i32, o: i32, m: i32, level: Level) {
        let (x, z) = (cx + o, cz + m);
        if !self.occupied(x, z) {
            return;
        }
        let mut push = |side, inside| {
            out.push(Face {
                x: o,
                z: m,
                side,
                inside,
            })
        };
        if level != Level::Below {
            push(Side::Up, false);
        }
        if level != Level::Above {
            push(Side::Down, false);
        }
        // A side shows only where the next cell is clear and it faces the camera.
        if !self.occupied(x, z - 1) && m > 0 {
            push(Side::North, false);
        }
        if !self.occupied(x, z + 1) && m < 0 {
            push(Side::South, false);
        }
        if !self.occupied(x - 1, z) && o > 0 {
            push(Side::West, false);
        }
        if !self.occupied(x + 1, z) && o < 0 {
            push(Side::East, false);
        }
        // Inside a cloud, the faces round the camera show from within.
        if o.abs() <= 1 && m.abs() <= 1 {
            for side in [
                Side::Down,
                Side::Up,
                Side::North,
                Side::South,
                Side::West,
                Side::East,
            ] {
                push(side, true);
            }
        }
    }
}

/// The camera's cell and its place in it (blocks from the cell's north-west corner).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub cell_x: i32,
    pub cell_z: i32,
    pub offset_x: f32,
    pub offset_z: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64 by 64 grid (big enough that it doesn't repeat within a small radius) with cloud at
    /// the given cells.
    fn grid(cells: &[(u32, u32)]) -> CloudGrid {
        CloudGrid::from_alpha(
            64,
            64,
            (0..64 * 64).map(|i| u8::from(cells.contains(&(i % 64, i / 64))) * 255),
        )
    }

    #[test]
    fn nearly_clear_cells_are_empty() {
        let g = CloudGrid::from_alpha(2, 1, [9, 10]);
        assert!(!g.occupied(0, 0) && g.occupied(1, 0));
        assert!(g.occupied(3, 0) && g.occupied(-1, 0), "the grid repeats");
    }

    #[test]
    fn the_layer_is_above_inside_or_below_the_camera() {
        assert_eq!(Level::of(10.0), Level::Below);
        assert_eq!(Level::of(-2.0), Level::Inside);
        assert_eq!(Level::of(-4.5), Level::Above);
    }

    #[test]
    fn the_clouds_drift_west_with_time() {
        let g = grid(&[]);
        let a = g.locate(0.0, 0.0, 0, 0.0);
        let b = g.locate(0.0, 0.0, 1000, 0.0);
        // 1000 ticks at 0.03 a tick is 30 blocks along: 2.5 cells.
        let x = |p: Place| p.cell_x as f32 * 12.0 + p.offset_x;
        assert!((x(b) - x(a) - 30.0).abs() < 0.01, "{} {}", x(a), x(b));
    }

    #[test]
    fn a_lone_cell_two_east_seen_from_inside_shows_top_bottom_and_its_near_side() {
        let g = grid(&[(2, 0)]);
        let faces = g.faces(0, 0, 4, Level::Inside);
        let sides: Vec<Side> = faces.iter().map(|f| f.side).collect();
        assert_eq!(sides, [Side::Up, Side::Down, Side::West]);
        assert!(faces.iter().all(|f| (f.x, f.z, f.inside) == (2, 0, false)));
    }

    #[test]
    fn from_above_there_are_no_undersides_and_from_below_no_tops() {
        let g = grid(&[(2, 0)]);
        let above: Vec<Side> = g
            .faces(0, 0, 4, Level::Above)
            .iter()
            .map(|f| f.side)
            .collect();
        let below: Vec<Side> = g
            .faces(0, 0, 4, Level::Below)
            .iter()
            .map(|f| f.side)
            .collect();
        assert_eq!(above, [Side::Up, Side::West]);
        assert_eq!(below, [Side::Down, Side::West]);
    }

    #[test]
    fn the_cell_the_camera_is_in_shows_six_inside_faces() {
        let g = grid(&[(0, 0)]);
        let faces = g.faces(0, 0, 4, Level::Inside);
        let inside = faces.iter().filter(|f| f.inside).count();
        assert_eq!(inside, 6);
    }

    #[test]
    fn nothing_beyond_the_radius_is_drawn() {
        let g = CloudGrid::from_alpha(64, 64, std::iter::repeat_n(255, 64 * 64));
        let faces = g.faces(0, 0, 5, Level::Below);
        assert!(faces.iter().all(|f| f.x * f.x + f.z * f.z <= 25));
        // Near the camera first.
        assert_eq!((faces[0].x, faces[0].z), (0, 0));
    }
}
