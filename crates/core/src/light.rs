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
    /// What each cell dims light by and gives off, kept so an edit needn't read the chunks again.
    opacity: Vec<u8>,
    emission: Vec<u8>,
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
            opacity: Vec::new(),
            emission: Vec::new(),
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
        light.opacity = opacity;
        light.emission = emission;
        light
    }

    /// After the block at (`x`, `y`, `z`) changed in `chunk`'s data: brings the light up to what a
    /// fresh `compute` of the window would give, touching only the cells it can have changed.
    /// Returns the box of cells whose level changed, `(min, max)` inclusive in world coordinates, or
    /// none.
    ///
    /// The way light engines do it: the light that came by way of the changed cell is taken away (a
    /// cell is its neighbour's level less its own dimming, so those it was derived from can be
    /// told), then what is left spreads back into the gap, along with the changed cell's own light.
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
        let at = self.cell(lx as usize, ly as usize, lz as usize);
        let (opacity, emission) = chunk(x >> 4, z >> 4)
            .and_then(|c| c.block((x & 15) as usize, y, (z & 15) as usize))
            .map_or((0, 0), |s| (table.light_block(s), table.light_emission(s)));
        self.opacity[at] = opacity;
        self.emission[at] = emission;

        // The levels of every cell touched, as they were the first time.
        let mut first: std::collections::HashMap<usize, (u8, u8)> =
            std::collections::HashMap::new();
        for sky in [false, true] {
            self.relight_cell(at, ly == h - 1, sky, &mut first);
        }
        let mut changed: Option<([i32; 3], [i32; 3])> = None;
        let (cw, cd) = (self.width * 16, self.depth * 16);
        for (cell, was) in first {
            if (self.sky[cell], self.block[cell]) == was {
                continue;
            }
            let p = [
                (cell % cw) as i32 + self.min_cx * 16,
                (cell / (cw * cd)) as i32 + self.min_y,
                (cell / cw % cd) as i32 + self.min_cz * 16,
            ];
            changed = Some(match changed {
                None => (p, p),
                Some((a, b)) => (
                    [a[0].min(p[0]), a[1].min(p[1]), a[2].min(p[2])],
                    [b[0].max(p[0]), b[1].max(p[1]), b[2].max(p[2])],
                ),
            });
        }
        changed
    }

    /// The neighbours of a cell, with whether stepping to each is a step down.
    fn neighbours(&self, at: usize) -> [(Option<usize>, bool); 6] {
        let (w, d) = (self.width * 16, self.depth * 16);
        let layer = w * d;
        let (x, z, y) = (at % w, at / w % d, at / layer);
        [
            ((x > 0).then(|| at - 1), false),
            ((x + 1 < w).then(|| at + 1), false),
            ((z > 0).then(|| at - w), false),
            ((z + 1 < d).then(|| at + w), false),
            ((y > 0).then(|| at - layer), true),
            ((y + 1 < self.height).then(|| at + layer), false),
        ]
    }

    /// What a level `from` gives the cell it steps into: less that cell's dimming (at least one),
    /// except sky light going straight down from full through nothing that dims it.
    fn step(&self, from: u8, down: bool, into: usize, sky: bool) -> u8 {
        let o = self.opacity[into];
        if sky && down && from == 15 && o == 0 {
            15
        } else {
            from.saturating_sub(o.max(1))
        }
    }

    /// Works one kind of light out again after the cell `at` changed.
    fn relight_cell(
        &mut self,
        at: usize,
        top: bool,
        sky: bool,
        first: &mut std::collections::HashMap<usize, (u8, u8)>,
    ) {
        use std::collections::VecDeque;
        let level = |s: &Self, cell: usize| if sky { s.sky[cell] } else { s.block[cell] };
        // Record a cell as it is before it is first changed.
        macro_rules! set {
            ($self:ident, $cell:expr, $value:expr) => {{
                let cell = $cell;
                first
                    .entry(cell)
                    .or_insert(($self.sky[cell], $self.block[cell]));
                if sky {
                    $self.sky[cell] = $value;
                } else {
                    $self.block[cell] = $value;
                }
            }};
        }
        // Take away the light that came by way of the cell: those one step down from its old level
        // were derived from it (so go, and take theirs), those with more got theirs another way.
        let mut spread: VecDeque<usize> = VecDeque::new();
        let old = level(self, at);
        let mut removal: VecDeque<(usize, u8)> = VecDeque::new();
        if old > 0 {
            set!(self, at, 0);
            removal.push_back((at, old));
        }
        while let Some((cell, lv)) = removal.pop_front() {
            for (next, down) in self.neighbours(cell) {
                let Some(next) = next else { continue };
                let nl = level(self, next);
                if nl == 0 {
                    continue;
                }
                let derived = self.step(lv, down, next, sky);
                if derived > 0 && nl <= derived {
                    set!(self, next, 0);
                    removal.push_back((next, nl));
                } else {
                    spread.push_back(next);
                }
            }
        }
        // The cell's own sources, and its neighbours' light into it.
        if !sky && self.emission[at] > 0 {
            let e = self.emission[at].max(level(self, at));
            set!(self, at, e);
            spread.push_back(at);
        }
        if sky && top {
            let v = self.step(15, true, at, true).max(level(self, at));
            set!(self, at, v);
            spread.push_back(at);
        }
        for (next, _) in self.neighbours(at) {
            if let Some(next) = next {
                spread.push_back(next);
            }
        }
        // Let it all spread back.
        while let Some(cell) = spread.pop_front() {
            let lv = level(self, cell);
            if lv <= 1 {
                continue;
            }
            for (next, down) in self.neighbours(cell) {
                let Some(next) = next else { continue };
                let new = self.step(lv, down, next, sky);
                if new > level(self, next) {
                    set!(self, next, new);
                    spread.push_back(next);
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
