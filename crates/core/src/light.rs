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

    /// After the block at (`x`, `y`, `z`) changed in `chunk`'s data: brings the light up to what a
    /// fresh `compute` of the window would give, working only where it can have changed. Returns the
    /// box of cells whose level changed, `(min, max)` inclusive in world coordinates, or none.
    ///
    /// The light is a fixed point of its sources, so a region round the change is worked out again
    /// from its own sources and what the light outside it feeds in; if the region's outermost layer
    /// came out as it was, nothing outside can have changed, and if not the region grows and it is
    /// done again, until it holds the whole change.
    pub fn update<'a>(
        &mut self,
        table: &BlockTable,
        chunk: impl Fn(i32, i32) -> Option<&'a Chunk>,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<([i32; 3], [i32; 3])> {
        let (w, d) = (self.width as i32 * 16, self.depth as i32 * 16);
        let h = self.height as i32;
        let (lx, ly, lz) = (x - self.min_cx * 16, y - self.min_y, z - self.min_cz * 16);
        if !(0..w).contains(&lx) || !(0..d).contains(&lz) || !(0..h).contains(&ly) {
            return None;
        }
        // The region, inclusive, in window cells; light travels at most 15 cells from a change but
        // sky light can go straight down any distance, so it starts 15 round and grows.
        let mut lo = [(lx - 15).max(0), (ly - 15).max(0), (lz - 15).max(0)];
        let mut hi = [
            (lx + 15).min(w - 1),
            (ly + 15).min(h - 1),
            (lz + 15).min(d - 1),
        ];
        let original;
        loop {
            let before = self.snapshot(lo, hi);
            self.relight(table, &chunk, lo, hi);
            let whole = lo == [0, 0, 0] && hi == [w - 1, h - 1, d - 1];
            if whole || !self.edge_changed(&before, lo, hi) {
                original = (before, lo, hi);
                break;
            }
            // Put it back, and grow: a little sideways, and a lot up and down.
            self.restore(&before, lo, hi);
            lo = [(lo[0] - 8).max(0), (lo[1] - 16).max(0), (lo[2] - 8).max(0)];
            hi = [
                (hi[0] + 8).min(w - 1),
                (hi[1] + 16).min(h - 1),
                (hi[2] + 8).min(d - 1),
            ];
        }
        let (before, lo, hi) = original;
        let mut changed: Option<([i32; 3], [i32; 3])> = None;
        let mut i = 0;
        for cy in lo[1]..=hi[1] {
            for cz in lo[2]..=hi[2] {
                for cx in lo[0]..=hi[0] {
                    let at = self.cell(cx as usize, cy as usize, cz as usize);
                    if (self.sky[at], self.block[at]) != before[i] {
                        let p = [
                            cx + self.min_cx * 16,
                            cy + self.min_y,
                            cz + self.min_cz * 16,
                        ];
                        changed = Some(match changed {
                            None => (p, p),
                            Some((a, b)) => (
                                [a[0].min(p[0]), a[1].min(p[1]), a[2].min(p[2])],
                                [b[0].max(p[0]), b[1].max(p[1]), b[2].max(p[2])],
                            ),
                        });
                    }
                    i += 1;
                }
            }
        }
        changed
    }

    /// The levels (sky, block) of a region, inclusive, row by row.
    fn snapshot(&self, lo: [i32; 3], hi: [i32; 3]) -> Vec<(u8, u8)> {
        let mut out = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let at = self.cell(x as usize, y as usize, z as usize);
                    out.push((self.sky[at], self.block[at]));
                }
            }
        }
        out
    }

    fn restore(&mut self, saved: &[(u8, u8)], lo: [i32; 3], hi: [i32; 3]) {
        let mut i = 0;
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let at = self.cell(x as usize, y as usize, z as usize);
                    (self.sky[at], self.block[at]) = saved[i];
                    i += 1;
                }
            }
        }
    }

    /// Whether any cell on the region's faces that has a neighbour outside it (within the window)
    /// now differs from `before`.
    fn edge_changed(&self, before: &[(u8, u8)], lo: [i32; 3], hi: [i32; 3]) -> bool {
        let (w, d, h) = (
            self.width as i32 * 16,
            self.depth as i32 * 16,
            self.height as i32,
        );
        let mut i = 0;
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let on_edge = (x == lo[0] && lo[0] > 0)
                        || (x == hi[0] && hi[0] < w - 1)
                        || (y == lo[1] && lo[1] > 0)
                        || (y == hi[1] && hi[1] < h - 1)
                        || (z == lo[2] && lo[2] > 0)
                        || (z == hi[2] && hi[2] < d - 1);
                    if on_edge {
                        let at = self.cell(x as usize, y as usize, z as usize);
                        if (self.sky[at], self.block[at]) != before[i] {
                            return true;
                        }
                    }
                    i += 1;
                }
            }
        }
        false
    }

    /// Works the light of a region out again: its own sources, the top of the world over it, and
    /// what the light just outside it gives it; then relaxed within it.
    fn relight<'a>(
        &mut self,
        table: &BlockTable,
        chunk: &impl Fn(i32, i32) -> Option<&'a Chunk>,
        lo: [i32; 3],
        hi: [i32; 3],
    ) {
        let (w, d, h) = (
            self.width as i32 * 16,
            self.depth as i32 * 16,
            self.height as i32,
        );
        // What each cell of the region and the ring round it is: its opacity and its emission.
        let (ox, oy, oz) = (lo[0] - 1, lo[1] - 1, lo[2] - 1);
        let (sx, sy, sz) = (
            (hi[0] - lo[0] + 3) as usize,
            (hi[1] - lo[1] + 3) as usize,
            (hi[2] - lo[2] + 3) as usize,
        );
        let mut opacity = vec![0u8; sx * sy * sz];
        let mut emission = vec![0u8; sx * sy * sz];
        let local = |x: i32, y: i32, z: i32| {
            ((y - oy) as usize * sz + (z - oz) as usize) * sx + (x - ox) as usize
        };
        for y in oy..=hi[1] + 1 {
            for z in oz..=hi[2] + 1 {
                for x in ox..=hi[0] + 1 {
                    if !(0..w).contains(&x) || !(0..d).contains(&z) || !(0..h).contains(&y) {
                        continue;
                    }
                    let (wx, wy, wz) = (x + self.min_cx * 16, y + self.min_y, z + self.min_cz * 16);
                    let Some(c) = chunk(wx >> 4, wz >> 4) else {
                        continue;
                    };
                    let Some(state) = c.block((wx & 15) as usize, wy, (wz & 15) as usize) else {
                        continue;
                    };
                    opacity[local(x, y, z)] = table.light_block(state);
                    emission[local(x, y, z)] = table.light_emission(state);
                }
            }
        }
        let inside = |x: i32, y: i32, z: i32| {
            (lo[0]..=hi[0]).contains(&x)
                && (lo[1]..=hi[1]).contains(&y)
                && (lo[2]..=hi[2]).contains(&z)
        };
        let in_window = |x: i32, y: i32, z: i32| {
            (0..w).contains(&x) && (0..d).contains(&z) && (0..h).contains(&y)
        };
        // What a level `from` gives the cell it steps into: less its opacity (at least one), except
        // sky light going straight down from full through nothing that dims it.
        let step = |from: u8, down: bool, o: u8, sky: bool| -> u8 {
            if sky && down && from == 15 && o == 0 {
                15
            } else {
                from.saturating_sub(o.max(1))
            }
        };
        // Clear the region, then seed it.
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let at = self.cell(x as usize, y as usize, z as usize);
                    self.sky[at] = 0;
                    self.block[at] = emission[local(x, y, z)];
                }
            }
        }
        const SIDES: [(i32, i32, i32); 6] = [
            (-1, 0, 0),
            (1, 0, 0),
            (0, 0, -1),
            (0, 0, 1),
            (0, -1, 0),
            (0, 1, 0),
        ];
        let mut sky_queue = Vec::new();
        let mut block_queue = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let at = self.cell(x as usize, y as usize, z as usize);
                    let o = opacity[local(x, y, z)];
                    // The top of the world: sky light of 15 comes in from above it.
                    if y == h - 1 {
                        self.sky[at] = step(15, true, o, true).max(self.sky[at]);
                    }
                    for (dx, dy, dz) in SIDES {
                        let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                        if inside(nx, ny, nz) || !in_window(nx, ny, nz) {
                            continue;
                        }
                        let nat = self.cell(nx as usize, ny as usize, nz as usize);
                        // The neighbour above feeds down into this cell.
                        let down = dy == 1;
                        self.sky[at] = self.sky[at].max(step(self.sky[nat], down, o, true));
                        self.block[at] = self.block[at].max(step(self.block[nat], false, o, false));
                    }
                    if self.sky[at] > 1 {
                        sky_queue.push(at);
                    }
                    if self.block[at] > 1 {
                        block_queue.push(at);
                    }
                }
            }
        }
        for (sky, queue) in [(true, sky_queue), (false, block_queue)] {
            let mut queue = queue;
            while let Some(at) = queue.pop() {
                let level = if sky { self.sky[at] } else { self.block[at] };
                if level <= 1 {
                    continue;
                }
                let (cw, cd) = (self.width * 16, self.depth * 16);
                let (x, z, y) = (
                    (at % cw) as i32,
                    (at / cw % cd) as i32,
                    (at / (cw * cd)) as i32,
                );
                for (dx, dy, dz) in SIDES {
                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                    if !inside(nx, ny, nz) {
                        continue;
                    }
                    let next = self.cell(nx as usize, ny as usize, nz as usize);
                    let new = step(level, dy == -1, opacity[local(nx, ny, nz)], sky);
                    let levels = if sky { &mut self.sky } else { &mut self.block };
                    if new > levels[next] {
                        levels[next] = new;
                        queue.push(next);
                    }
                }
            }
        }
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

#[cfg(test)]
mod update_tests {
    use super::*;
    use crate::block::StateId;
    use crate::nbt::Compound;
    use crate::random::JavaRandom;
    use std::collections::HashMap;
    use std::fs;

    const BLOCKS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/1.21.11/romfs/blocks.bin"
    );

    /// A window of 3 by 3 chunks, 64 layers from 0.
    const MIN_CX: i32 = -1;
    const MIN_CZ: i32 = -1;
    const HEIGHT: usize = 64;

    fn table() -> Option<BlockTable> {
        let Ok(bytes) = fs::read(BLOCKS) else {
            eprintln!("note: {BLOCKS} is absent (lcer-build first)");
            return None;
        };
        Some(BlockTable::from_bytes(&bytes).unwrap())
    }

    fn full(table: &BlockTable, chunks: &HashMap<(i32, i32), Chunk>) -> Light {
        Light::compute(
            table,
            |x, z| chunks.get(&(x, z)),
            MIN_CX,
            MIN_CZ,
            3,
            3,
            0,
            HEIGHT,
        )
    }

    fn state(table: &BlockTable, name: &str) -> StateId {
        table.default_state(table.block_by_name(name).unwrap())
    }

    /// The same either way: the light brought up to date by `update` after each of many random
    /// edits to terrain with caves, lights, glass and leaves is what a fresh computation of the whole
    /// window gives.
    #[test]
    fn updating_after_an_edit_equals_computing_afresh() {
        let Some(table) = table() else { return };
        let air = state(&table, "minecraft:air");
        // What edits make: nothing, solid rock, lights, things that let light through, and things
        // that dim it a little.
        let palette: Vec<StateId> = [
            "minecraft:air",
            "minecraft:stone",
            "minecraft:glowstone",
            "minecraft:torch",
            "minecraft:glass",
            "minecraft:oak_leaves",
            "minecraft:water",
            "minecraft:lava",
            "minecraft:dirt",
            "minecraft:ice",
        ]
        .iter()
        .map(|n| state(&table, n))
        .collect();

        let mut random = JavaRandom::new(2026);
        let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
        for cz in MIN_CZ..MIN_CZ + 3 {
            for cx in MIN_CX..MIN_CX + 3 {
                chunks.insert(
                    (cx, cz),
                    Chunk {
                        x: cx,
                        z: cz,
                        data_version: 0,
                        sections: Vec::new(),
                        rest: Compound::default(),
                    },
                );
            }
        }
        // Terrain: rock up to a height that varies, with holes, and a few lights.
        for x in -16..32 {
            for z in -16..32 {
                let top = 12 + random.next_int_bounded(24);
                for y in 0..top {
                    let s = if random.next_int_bounded(100) < 12 {
                        air
                    } else {
                        palette[1]
                    };
                    let c = chunks.get_mut(&(x >> 4, z >> 4)).unwrap();
                    c.set_block((x & 15) as usize, y, (z & 15) as usize, s, air);
                }
            }
        }
        let mut light = full(&table, &chunks);
        let mut edits = 0;
        for round in 0..400 {
            let (x, z) = (
                random.next_int_bounded(48) - 16,
                random.next_int_bounded(48) - 16,
            );
            let y = random.next_int_bounded(HEIGHT as i32);
            let s = palette[random.next_int_bounded(palette.len() as i32) as usize];
            chunks.get_mut(&(x >> 4, z >> 4)).unwrap().set_block(
                (x & 15) as usize,
                y,
                (z & 15) as usize,
                s,
                air,
            );
            light.update(&table, |cx, cz| chunks.get(&(cx, cz)), x, y, z);
            let fresh = full(&table, &chunks);
            assert!(
                light.sky == fresh.sky,
                "sky light differs after edit {round}: {x} {y} {z} to {s:?}"
            );
            assert!(
                light.block == fresh.block,
                "block light differs after edit {round}: {x} {y} {z} to {s:?}"
            );
            edits += 1;
        }
        eprintln!("{edits} edits: the light always equalled a fresh computation");
    }
}
