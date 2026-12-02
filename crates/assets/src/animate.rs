//! Animated sprites kept current inside an atlas page in the GPU's layout (`pica`). A sprite's frames
//! all sit on the page, and the world's quads always name its first frame's place (its slot): to
//! animate, the frame to show is copied over the slot, at every mip level, and only the tiles that
//! changed are handed back to be uploaded. No vertex changes, so nothing is re-meshed.
//!
//! This is only the page's bytes; copying them to the GPU is the client's.

use std::collections::BTreeSet;

use crate::pica::texel_index;

/// 8 x 8 texels of 2 bytes.
const TILE_BYTES: usize = 128;

struct Level {
    /// Byte offset of the level in the page body.
    offset: usize,
    width: u32,
}

struct Slot {
    width: u32,
    height: u32,
    /// Where the sprite's first frame is, and where the frame shown now is.
    at: [u32; 2],
    shown: [u32; 2],
    /// The first frame's texels per level, row by row, from before any copy over it.
    first: Vec<Vec<u16>>,
}

/// A stretch of one level's bytes that changed, to be copied to the same place in the GPU's texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upload {
    pub level: usize,
    /// Bytes from the start of the level.
    pub offset: usize,
    pub len: usize,
}

pub struct PageAnim {
    /// The page's levels one after another, as `lcer-build` wrote them (no header).
    body: Vec<u8>,
    levels: Vec<Level>,
    height: u32,
    slots: Vec<Slot>,
    /// (level, tile) pairs changed since the last `take_uploads`.
    dirty: BTreeSet<(usize, usize)>,
}

impl PageAnim {
    /// Over a page `width` x `height` whose levels are `body`.
    pub fn new(body: Vec<u8>, width: u32, height: u32) -> Result<Self, String> {
        let mut levels = Vec::new();
        let mut offset = 0;
        for level in 0.. {
            let (w, h) = (width >> level, height >> level);
            if w == 0 || h == 0 || offset + (w * h * 2) as usize > body.len() {
                break;
            }
            levels.push(Level { offset, width: w });
            offset += (w * h * 2) as usize;
        }
        if levels.is_empty() || offset != body.len() {
            return Err(format!(
                "a {width}x{height} page isn't {} bytes of whole levels",
                body.len()
            ));
        }
        Ok(Self {
            body,
            levels,
            height,
            slots: Vec::new(),
            dirty: BTreeSet::new(),
        })
    }

    fn get(&self, level: usize, x: u32, y: u32) -> u16 {
        let l = &self.levels[level];
        let at = l.offset + texel_index(l.width, x, y) * 2;
        u16::from_le_bytes([self.body[at], self.body[at + 1]])
    }

    fn set(&mut self, level: usize, x: u32, y: u32, texel: u16) {
        let l = &self.levels[level];
        let at = l.offset + texel_index(l.width, x, y) * 2;
        self.body[at..at + 2].copy_from_slice(&texel.to_le_bytes());
    }

    /// The size of a `width` x `height` sprite at a level, none when it has no texels there.
    fn size_at(&self, level: usize, width: u32, height: u32) -> Option<(u32, u32)> {
        let (w, h) = (width >> level, height >> level);
        (level < self.levels.len() && w > 0 && h > 0).then_some((w, h))
    }

    /// Registers a sprite whose first frame is at `at` (top-left, in texels of the page), returning
    /// its slot number.
    pub fn add(&mut self, width: u32, height: u32, at: [u32; 2]) -> usize {
        let mut first = Vec::new();
        for level in 0..self.levels.len() {
            let Some((w, h)) = self.size_at(level, width, height) else {
                break;
            };
            let (ox, oy) = (at[0] >> level, at[1] >> level);
            let mut texels = Vec::with_capacity((w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    texels.push(self.get(level, ox + x, oy + y));
                }
            }
            first.push(texels);
        }
        self.slots.push(Slot {
            width,
            height,
            at,
            shown: at,
            first,
        });
        self.slots.len() - 1
    }

    /// Makes the slot show the frame whose top-left is `frame`; whether that changed anything.
    pub fn show(&mut self, slot: usize, frame: [u32; 2]) -> bool {
        if self.slots[slot].shown == frame {
            return false;
        }
        let (width, height, at) = {
            let s = &self.slots[slot];
            (s.width, s.height, s.at)
        };
        for level in 0..self.levels.len() {
            let Some((w, h)) = self.size_at(level, width, height) else {
                break;
            };
            let (dx, dy) = (at[0] >> level, at[1] >> level);
            let (sx, sy) = (frame[0] >> level, frame[1] >> level);
            for y in 0..h {
                for x in 0..w {
                    // The first frame's own texels were copied over, so they come from the copy.
                    let texel = if frame == at {
                        self.slots[slot].first[level][(y * w + x) as usize]
                    } else {
                        self.get(level, sx + x, sy + y)
                    };
                    self.set(level, dx + x, dy + y, texel);
                }
            }
            let tiles_across = (self.levels[level].width / 8) as usize;
            for ty in dy / 8..=(dy + h - 1) / 8 {
                for tx in dx / 8..=(dx + w - 1) / 8 {
                    self.dirty
                        .insert((level, ty as usize * tiles_across + tx as usize));
                }
            }
        }
        self.slots[slot].shown = frame;
        true
    }

    /// Everything changed since the last call as stretches of whole tiles, none longer than `max`
    /// bytes. Changed tiles at most `gap` tiles apart share a stretch (the tiles between go too, as
    /// they are now): a copy to the GPU costs about as much to start as to move a few KB.
    pub fn take_uploads(&mut self, max: usize, gap: usize) -> Vec<Upload> {
        let per = (max / TILE_BYTES).max(1);
        let mut out: Vec<Upload> = Vec::new();
        let mut run: Option<(usize, usize, usize)> = None; // level, first tile, tiles
        let flush = |run: &mut Option<(usize, usize, usize)>, out: &mut Vec<Upload>| {
            if let Some((level, first, count)) = run.take() {
                out.push(Upload {
                    level,
                    offset: first * TILE_BYTES,
                    len: count * TILE_BYTES,
                });
            }
        };
        for (level, tile) in std::mem::take(&mut self.dirty) {
            match &mut run {
                Some((l, first, count))
                    if *l == level
                        && tile - (*first + *count) <= gap
                        && tile + 1 - *first <= per =>
                {
                    *count = tile + 1 - *first;
                }
                _ => {
                    flush(&mut run, &mut out);
                    run = Some((level, tile, 1));
                }
            }
        }
        flush(&mut run, &mut out);
        out
    }

    /// The bytes of an upload, as they are now.
    /// How many levels the page has.
    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// A level's bytes as the animator holds them, and its width.
    pub fn level(&self, level: usize) -> (&[u8], u32) {
        let l = &self.levels[level];
        let end = self
            .levels
            .get(level + 1)
            .map_or(self.body.len(), |next| next.offset);
        (&self.body[l.offset..end], l.width)
    }

    pub fn bytes(&self, upload: &Upload) -> &[u8] {
        let at = self.levels[upload.level].offset + upload.offset;
        &self.body[at..at + upload.len]
    }

    /// The page's height, as given.
    pub fn height(&self) -> u32 {
        self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Image;
    use crate::pica::{Format, tile};

    /// Three levels of a 64 x 32 page of arbitrary 4-bit-exact texels.
    fn levels() -> Vec<Image> {
        let mut seed = 12345u32;
        (0..3)
            .map(|l| {
                let mut image = Image::new(64 >> l, 32 >> l);
                for y in 0..image.height {
                    for x in 0..image.width {
                        let mut c = [0u8; 4];
                        for v in &mut c {
                            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                            *v = (seed >> 16 & 15) as u8 * 17;
                        }
                        image.set(x, y, c);
                    }
                }
                image
            })
            .collect()
    }

    fn body(levels: &[Image]) -> Vec<u8> {
        levels.iter().flat_map(|l| tile(l, Format::Rgba4)).collect()
    }

    /// What the page should be with a 16 x 16 slot at (0, 0) showing the frame at `frame`.
    fn expected(levels: &[Image], frame: [u32; 2]) -> Vec<u8> {
        let mut shown: Vec<Image> = levels
            .iter()
            .map(|l| {
                let mut copy = Image::new(l.width, l.height);
                for y in 0..l.height {
                    for x in 0..l.width {
                        copy.set(x, y, l.texel(x, y));
                    }
                }
                copy
            })
            .collect();
        for (level, image) in shown.iter_mut().enumerate() {
            let size = 16 >> level;
            for y in 0..size {
                for x in 0..size {
                    let texel =
                        levels[level].texel((frame[0] >> level) + x, (frame[1] >> level) + y);
                    image.set(x, y, texel);
                }
            }
        }
        body(&shown)
    }

    #[test]
    fn showing_a_frame_copies_it_over_the_slot_at_every_level_and_back() {
        let images = levels();
        let original = body(&images);
        let mut page = PageAnim::new(original.clone(), 64, 32).unwrap();
        let slot = page.add(16, 16, [0, 0]);

        assert!(!page.show(slot, [0, 0]), "already showing the first frame");
        assert!(page.show(slot, [16, 0]));
        assert_eq!(page.body, expected(&images, [16, 0]));
        assert!(page.show(slot, [32, 16]));
        assert_eq!(page.body, expected(&images, [32, 16]));
        // Back to the first frame, from the copy kept of it.
        assert!(page.show(slot, [0, 0]));
        assert_eq!(page.body, original);
    }

    #[test]
    fn the_uploads_cover_every_changed_byte_and_only_whole_tiles() {
        let images = levels();
        let original = body(&images);
        let mut page = PageAnim::new(original.clone(), 64, 32).unwrap();
        let slot = page.add(16, 16, [0, 0]);
        page.show(slot, [16, 0]);
        let uploads = page.take_uploads(1 << 14, 0);
        assert!(!uploads.is_empty());
        let mut covered = vec![false; original.len()];
        let offsets: Vec<usize> = {
            let mut o = 0;
            (0..3)
                .map(|l| {
                    let at = o;
                    o += (64usize >> l) * (32usize >> l) * 2;
                    at
                })
                .collect()
        };
        for u in &uploads {
            assert_eq!(u.offset % TILE_BYTES, 0);
            assert_eq!(u.len % TILE_BYTES, 0);
            assert_eq!(
                page.bytes(u),
                &page.body[offsets[u.level] + u.offset..][..u.len]
            );
            covered[offsets[u.level] + u.offset..][..u.len].fill(true);
        }
        for (i, (&was, &is)) in original.iter().zip(&page.body).enumerate() {
            assert!(
                was == is || covered[i],
                "byte {i} changed but isn't in an upload"
            );
        }
        assert!(page.take_uploads(1 << 14, 0).is_empty(), "taken once");
    }

    #[test]
    fn uploads_are_split_at_the_limit_and_neighbours_joined() {
        let images = levels();
        let mut page = PageAnim::new(body(&images), 64, 32).unwrap();
        // Two slots side by side share tile rows: their tiles join into one stretch per level.
        let a = page.add(16, 16, [0, 0]);
        let b = page.add(16, 16, [16, 0]);
        page.show(a, [32, 0]);
        page.show(b, [32, 16]);
        let joined = page.take_uploads(1 << 14, 0);
        let level0: Vec<_> = joined.iter().filter(|u| u.level == 0).collect();
        // Level 0: two rows of tiles, four tiles each, 64 wide so 8 tiles a row: each row one stretch.
        assert_eq!(level0.len(), 2);
        assert!(level0.iter().all(|u| u.len == 4 * TILE_BYTES));
        // The same again under a limit of two tiles splits each stretch in two.
        let mut page = PageAnim::new(body(&images), 64, 32).unwrap();
        let a = page.add(16, 16, [0, 0]);
        let b = page.add(16, 16, [16, 0]);
        page.show(a, [32, 0]);
        page.show(b, [32, 16]);
        let split = page.take_uploads(2 * TILE_BYTES, 0);
        assert!(split.iter().all(|u| u.len <= 2 * TILE_BYTES));
        assert_eq!(
            split
                .iter()
                .filter(|u| u.level == 0)
                .map(|u| u.len)
                .sum::<usize>(),
            2 * 4 * TILE_BYTES
        );
    }

    #[test]
    fn changed_tiles_a_few_apart_share_a_stretch_and_the_gap_is_sent_as_it_is() {
        let images = levels();
        let show = |gap| {
            let mut page = PageAnim::new(body(&images), 64, 32).unwrap();
            // Two 16 x 16 slots on the same two tile rows of an 8-tile-wide level: tiles 0 1 6 7
            // and 8 9 14 15 (7 and 8 touch, being the end of one row and the start of the next).
            let a = page.add(16, 16, [0, 0]);
            let b = page.add(16, 16, [48, 0]);
            page.show(a, [16, 0]);
            page.show(b, [32, 16]);
            let uploads = page.take_uploads(1 << 14, gap);
            let level0: Vec<Upload> = uploads.into_iter().filter(|u| u.level == 0).collect();
            (page, level0)
        };
        // No gap: tiles 0-1, 6-9 (the row's end joins the next row's start), 14-15.
        let (_, apart) = show(0);
        let lens: Vec<_> = apart.iter().map(|u| u.len / TILE_BYTES).collect();
        assert_eq!(lens, [2, 4, 2]);
        // Gaps of up to four tiles: one stretch from tile 0 to tile 15, the tiles between sent as
        // they are now.
        let (page, joined) = show(4);
        assert_eq!(joined.len(), 1);
        assert_eq!((joined[0].offset, joined[0].len), (0, 16 * TILE_BYTES));
        assert_eq!(page.bytes(&joined[0]).len(), 16 * TILE_BYTES);
    }

    #[test]
    fn a_body_that_isnt_whole_levels_is_refused() {
        assert!(PageAnim::new(vec![0; 100], 64, 32).is_err());
    }
}
