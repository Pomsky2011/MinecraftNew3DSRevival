//! Light (DESIGN.md §5): sky light and block light over a window of chunks, as the game's levels
//! 0..=15. A level passes to a neighbour less the neighbour's `light_block` (at least 1), except
//! straight down from full sky light through a block that dims nothing. Block light starts at each
//! state's emission; sky light at the top of the world, down every column.
//!
//! The levels are a fixed point, so any order of work gives the one answer; the game reaches the
//! same by incremental updates. Light seen in the window's outermost ring lacks what lies beyond
//! it, so ask for a ring of chunks around the ones you want.

use crate::block::BlockTable;
use crate::chunk::{Chunk, index};

pub struct Light {
    /// The window, in chunks: its first chunk and its size.
    pub min_cx: i32,
    pub min_cz: i32,
    pub width: usize,
    pub depth: usize,
    /// Lowest block y, and the number of block layers.
    pub min_y: i32,
    pub height: usize,
    sky: Vec<u8>,
    block: Vec<u8>,
}

impl Light {
    fn cell(&self, x: usize, y: usize, z: usize) -> usize {
        (y * self.depth * 16 + z) * self.width * 16 + x
    }

    /// The level at a block (absolute x, z), or none outside the window.
    pub fn sky(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        self.at(&self.sky, x, y, z)
    }

    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        self.at(&self.block, x, y, z)
    }

    fn at(&self, levels: &[u8], x: i32, y: i32, z: i32) -> Option<u8> {
        let (lx, lz) = (x - self.min_cx * 16, z - self.min_cz * 16);
        let ly = y - self.min_y;
        let inside = (0..self.width as i32 * 16).contains(&lx)
            && (0..self.depth as i32 * 16).contains(&lz)
            && (0..self.height as i32).contains(&ly);
        inside.then(|| levels[self.cell(lx as usize, ly as usize, lz as usize)])
    }

    /// Computes the light of the window of `width` x `depth` chunks from (`min_cx`, `min_cz`),
    /// taking each chunk from `chunk` (a chunk it doesn't have is all air). The world spans
    /// `height` block layers from `min_y`.
    #[allow(clippy::too_many_arguments)]
    pub fn compute<'a>(
        table: &BlockTable,
        chunk: impl Fn(i32, i32) -> Option<&'a Chunk>,
        min_cx: i32,
        min_cz: i32,
        width: usize,
        depth: usize,
        min_y: i32,
        height: usize,
    ) -> Self {
        let mut light = Self {
            min_cx,
            min_cz,
            width,
            depth,
            min_y,
            height,
            sky: Vec::new(),
            block: Vec::new(),
        };
        let cells = width * 16 * depth * 16 * height;
        let mut opacity = vec![0u8; cells];
        let mut emission = vec![0u8; cells];
        // What each distinct state is, looked up once.
        let mut sources = Vec::new();
        for cz in 0..depth {
            for cx in 0..width {
                let Some(chunk) = chunk(min_cx + cx as i32, min_cz + cz as i32) else {
                    continue;
                };
                for section in &chunk.sections {
                    let base = i32::from(section.y) * 16 - min_y;
                    if base < 0 || base as usize + 16 > height {
                        continue;
                    }
                    let used = section.blocks.used();
                    let transparent_dark = used.len() == 1
                        && table.light_block(used[0]) == 0
                        && table.light_emission(used[0]) == 0;
                    if transparent_dark {
                        continue;
                    }
                    for y in 0..16 {
                        for z in 0..16 {
                            for x in 0..16 {
                                let state = section.blocks.get(index(x, y, z));
                                let at = light.cell(cx * 16 + x, base as usize + y, cz * 16 + z);
                                opacity[at] = table.light_block(state);
                                let e = table.light_emission(state);
                                emission[at] = e;
                                if e > 0 {
                                    sources.push(at);
                                }
                            }
                        }
                    }
                }
            }
        }

        light.block = emission.clone();
        light.spread(&opacity, &mut Vec::from_iter(sources), false);

        // Sky light: each column, from the top, with nothing above to dim it.
        let (w, d) = (width * 16, depth * 16);
        light.sky = vec![0; cells];
        for z in 0..d {
            for x in 0..w {
                let mut level = 15u8;
                for y in (0..height).rev() {
                    let at = light.cell(x, y, z);
                    let o = opacity[at];
                    level = if level == 15 && o == 0 {
                        15
                    } else {
                        level.saturating_sub(o.max(1))
                    };
                    if level == 0 {
                        break;
                    }
                    light.sky[at] = level;
                }
            }
        }
        // Spreading only starts from the cells that could raise a side neighbour: one whose
        // neighbour is already within a step of it changes nothing, now or later (levels only
        // rise). Queueing every lit cell took a window's worth of them, tens of MB on the 3DS.
        let mut lit = Vec::new();
        for z in 0..d {
            for x in 0..w {
                for y in (0..height).rev() {
                    let at = light.cell(x, y, z);
                    let level = light.sky[at];
                    if level == 0 {
                        break;
                    }
                    let sides = [
                        (x > 0).then(|| at - 1),
                        (x + 1 < w).then(|| at + 1),
                        (z > 0).then(|| at - w),
                        (z + 1 < d).then(|| at + w),
                    ];
                    if level > 1
                        && sides
                            .into_iter()
                            .flatten()
                            .any(|next| light.sky[next] + 1 < level)
                    {
                        lit.push(at);
                    }
                }
            }
        }
        light.spread(&opacity, &mut lit, true);
        light
    }

    /// Relaxes the levels outward from `queue` until nothing improves.
    fn spread(&mut self, opacity: &[u8], queue: &mut Vec<usize>, sky: bool) {
        let (w, d) = (self.width * 16, self.depth * 16);
        let layer = w * d;
        while let Some(at) = queue.pop() {
            let level = if sky { self.sky[at] } else { self.block[at] };
            if level <= 1 {
                continue;
            }
            let (x, z, y) = (at % w, at / w % d, at / layer);
            let neighbours = [
                (x > 0).then(|| at - 1),
                (x + 1 < w).then(|| at + 1),
                (z > 0).then(|| at - w),
                (z + 1 < d).then(|| at + w),
                (y > 0).then(|| at - layer),
                (y + 1 < self.height).then(|| at + layer),
            ];
            for (direction, next) in neighbours.into_iter().enumerate() {
                let Some(next) = next else { continue };
                let o = opacity[next];
                // Direction 4 is down.
                let new = if sky && direction == 4 && level == 15 && o == 0 {
                    15
                } else {
                    level.saturating_sub(o.max(1))
                };
                let levels = if sky { &mut self.sky } else { &mut self.block };
                if new > levels[next] {
                    levels[next] = new;
                    queue.push(next);
                }
            }
        }
    }
}
