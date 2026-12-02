//! Animated sprites in the world: each tick the frame a sprite shows is copied over its first
//! frame's place in the atlas page (`lcer_assets::animate` does the page's bytes and says what
//! changed), and only those tiles go to the GPU. The world's vertices never change.
//!
//! citro3d's `Texture` keeps its raw `C3D_Tex` private, so it is found inside the wrapper by what
//! we know of it (its parameter word and size); if that isn't exactly one place, nothing animates.

use std::ffi::c_void;
use std::time::Instant;

use citro3d::texture::Texture;
use citro3d_sys::C3D_Tex;
use ctru::linear::LinearAllocator;
use lcer_assets::animate::{PageAnim, Upload};

use crate::data::Atlas;

/// The most bytes one copy to the GPU carries; the scratch buffer in linear memory is this big.
const SCRATCH: usize = 64 * 1024;

/// Changed tiles this close (in tiles of 128 bytes) share one copy: starting a copy costs about
/// what moving 4 KB does.
const GAP: usize = 32;

/// What an update did, for the readout.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub changed: u32,
    pub copies: u32,
    pub bytes: u32,
    pub micros: u32,
}

struct Page {
    anim: PageAnim,
    tex: *mut C3D_Tex,
}

struct Sprite {
    /// Its index in the atlas's sprites.
    placement: usize,
    page: usize,
    slot: usize,
    /// Whether the world on screen shows it: only those are played.
    active: bool,
}

pub struct Animator {
    pages: Vec<Page>,
    sprites: Vec<Sprite>,
    scratch: Vec<u8, LinearAllocator>,
    pub last: Stats,
    /// The first place a page's texture was found to differ from the animator's own copy (which
    /// it always should match), and when (frames since start); for the debug readout.
    pub mismatch: Option<(String, u32)>,
    /// What the last check found, if anything.
    pub latest: Option<(String, u32)>,
    checks: u32,
}

/// The `C3D_Tex` inside a wrapper texture, found by its parameter word and size matching the
/// wrapper's own: none unless exactly one place in it does.
pub fn raw_texture(texture: &Texture) -> Option<*mut C3D_Tex> {
    let tex_size = std::mem::size_of::<C3D_Tex>();
    let base = texture as *const Texture as *const u8;
    let mut found = None;
    let mut at = 0;
    while at + tex_size <= std::mem::size_of::<Texture>() {
        // SAFETY: inside the wrapper's own bytes, at a multiple of 4 (the alignment of both): read
        // as plain integers, and only used if they match what the wrapper says of itself.
        let candidate = unsafe { &*(base.add(at) as *const C3D_Tex) };
        let (width, height, data) = unsafe {
            (
                candidate.__bindgen_anon_2.__bindgen_anon_1.width,
                candidate.__bindgen_anon_2.__bindgen_anon_1.height,
                candidate.__bindgen_anon_1.data,
            )
        };
        if candidate.param == texture.param()
            && width == texture.width()
            && height == texture.height()
            && !data.is_null()
            && found
                .replace(candidate as *const C3D_Tex as *mut C3D_Tex)
                .is_some()
        {
            return None;
        }
        at += 4;
    }
    found
}

/// Whether an address is in the GPU's own memory, which only a DMA copy can write well.
fn in_vram(address: *const u8) -> bool {
    (0x1F00_0000..0x1F60_0000).contains(&(address as usize))
}

impl Animator {
    /// Takes the page bytes `load_atlas` kept; none if the atlas has nothing animated or a page
    /// can't be found in its texture.
    pub fn new(atlas: &mut Atlas) -> Result<Option<Self>, String> {
        let mut pages = Vec::new();
        let mut page_of = vec![usize::MAX; atlas.pages.len()];
        for (index, body) in atlas.bodies.iter_mut().enumerate() {
            let Some(body) = body.take() else { continue };
            let (width, height) = atlas.sizes[index];
            let tex = raw_texture(&atlas.pages[index])
                .ok_or_else(|| format!("page {index}: its texture wasn't found"))?;
            page_of[index] = pages.len();
            pages.push(Page {
                anim: PageAnim::new(body, width, height)?,
                tex,
            });
        }
        let mut sprites = Vec::new();
        for (placement, sprite) in atlas.sprites.iter().enumerate() {
            let page = page_of.get(sprite.page).copied().unwrap_or(usize::MAX);
            if page == usize::MAX || !sprite.is_animated() {
                continue;
            }
            // The world's quads show `frame_at(0)`: that is the slot.
            let slot = pages[page]
                .anim
                .add(sprite.width, sprite.height, sprite.frame_at(0));
            sprites.push(Sprite {
                placement,
                page,
                slot,
                active: false,
            });
        }
        if sprites.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            pages,
            sprites,
            scratch: Vec::with_capacity_in(SCRATCH, LinearAllocator),
            last: Stats::default(),
            mismatch: None,
            latest: None,
            checks: 0,
        }))
    }

    /// How many sprites it can play, and how many of them are played now.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.sprites.iter().filter(|s| s.active).count(),
            self.sprites.len(),
        )
    }

    /// Plays only the sprites (atlas indices, sorted) that a world just built shows: the rest of
    /// the atlas's animated sprites (cauldron levels and so on) would cost copies for nothing.
    pub fn activate(&mut self, atlas: &Atlas, used: &[usize]) {
        self.reset(atlas);
        for sprite in &mut self.sprites {
            sprite.active = used.binary_search(&sprite.placement).is_ok();
        }
    }

    /// Shows the active sprites' frames at game tick `tick`, uploading what changed. Never inside
    /// a citro3d frame: there the copies are only queued, and libctru's queue panics when it fills.
    pub fn update(&mut self, atlas: &Atlas, tick: u32) {
        self.show_all(atlas, true, |s| s.frame_at(tick));
    }

    /// Compares every page's texture with the animator's copy of it, level by level: the first
    /// place they differ (texels in level-0 coordinates), when, and how much of each page differs
    /// now. Something other than the animator writing into a page shows up here.
    pub fn check(&mut self, frame: u32) {
        self.checks += 1;
        let mut now = Vec::new();
        for (p, page) in self.pages.iter().enumerate() {
            let (mut bytes, mut low, mut high, mut first) = (0usize, usize::MAX, 0usize, None);
            let mut vram = false;
            let mut offset = 0;
            for level in 0..page.anim.level_count() {
                let (ours, width) = page.anim.level(level);
                let mut size = 0u32;
                // SAFETY: the texture is alive as long as the atlas; reading its memory is plain.
                let gpu = unsafe {
                    let at = citro3d_sys::C3D_Tex2DGetImagePtr(page.tex, level as i32, &mut size)
                        as *const u8;
                    if at.is_null() || (size as usize) < ours.len() {
                        continue;
                    }
                    vram = in_vram(at);
                    // Drop any of it the CPU's cache holds from the last check: the animator's DMA
                    // has written frames behind the cache's back since.
                    let _ = ctru_sys::GSPGPU_InvalidateDataCache(at as *const _, size);
                    std::slice::from_raw_parts(at, ours.len())
                };
                for (i, (a, b)) in ours.iter().zip(gpu).enumerate() {
                    if a != b {
                        bytes += 1;
                        low = low.min(offset + i);
                        high = high.max(offset + i);
                        if first.is_none() {
                            let (x, y) = lcer_assets::pica::texel_position(width, i / 2);
                            first = Some(format!("L{level} ({}, {})", x << level, y << level));
                        }
                    }
                }
                offset += ours.len();
            }
            if let Some(first) = first {
                let place = if vram { "vram" } else { "main" };
                now.push(format!(
                    "p{p} {place} {bytes} B in {low:#x}..{high:#x}, first {first}"
                ));
            }
        }
        if !now.is_empty() {
            let summary = now.join("; ");
            if self.mismatch.is_none() {
                println!("Texture check (tick {frame}): {summary}");
                self.mismatch = Some((summary.clone(), frame));
            }
            self.latest = Some((summary, frame));
        }
    }

    /// How many checks have run.
    pub fn checks(&self) -> u32 {
        self.checks
    }

    /// Back to every sprite's first frame, which the viewer's own frames count on.
    pub fn reset(&mut self, atlas: &Atlas) {
        self.show_all(atlas, false, |s| s.frame_at(0));
    }

    fn show_all(
        &mut self,
        atlas: &Atlas,
        only_active: bool,
        frame: impl Fn(&crate::data::Placement) -> [u32; 2],
    ) {
        let started = Instant::now();
        let mut stats = Stats::default();
        for sprite in &self.sprites {
            if only_active && !sprite.active {
                continue;
            }
            let at = frame(&atlas.sprites[sprite.placement]);
            if self.pages[sprite.page].anim.show(sprite.slot, at) {
                stats.changed += 1;
            }
        }
        for page in &mut self.pages {
            for upload in page.anim.take_uploads(SCRATCH, GAP) {
                let bytes = page.anim.bytes(&upload);
                // SAFETY: the texture is alive as long as the atlas, which outlives the animator.
                unsafe { copy_to_gpu(page.tex, &mut self.scratch, &upload, bytes) };
                stats.copies += 1;
                stats.bytes += upload.len as u32;
            }
        }
        stats.micros = started.elapsed().as_micros() as u32;
        self.last = stats;
    }
}

/// Copies `bytes` to `upload`'s place in the texture: by DMA for the GPU's memory (from linear
/// memory, the only kind it reads), by the CPU for main memory.
///
/// # Safety
/// `tex` must be a live 2D texture the upload lies within.
unsafe fn copy_to_gpu(
    tex: *mut C3D_Tex,
    scratch: &mut Vec<u8, LinearAllocator>,
    upload: &Upload,
    bytes: &[u8],
) {
    let mut size = 0u32;
    let level = unsafe { citro3d_sys::C3D_Tex2DGetImagePtr(tex, upload.level as i32, &mut size) }
        as *mut u8;
    if level.is_null() || upload.offset + upload.len > size as usize {
        return;
    }
    let to = unsafe { level.add(upload.offset) };
    if in_vram(to) {
        scratch.clear();
        scratch.extend_from_slice(bytes);
        unsafe {
            let _ = ctru_sys::GSPGPU_FlushDataCache(
                scratch.as_ptr() as *const c_void,
                scratch.len() as u32,
            );
            // Flat copy (no dimensions), as citro3d's own upload does it.
            citro3d_sys::C3D_SyncTextureCopy(
                scratch.as_mut_ptr() as *mut u32,
                0,
                to as *mut u32,
                0,
                scratch.len() as u32,
                8,
            );
        }
    } else {
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            let _ = ctru_sys::GSPGPU_FlushDataCache(to as *const c_void, bytes.len() as u32);
        }
    }
}
