//! What `lcer-build` converted, loaded from the SD card: `models.bin`, and the blocks and items
//! atlases (their GPU pages and index). For now from `sdmc:/3ds/lce-revival/<release>/`, the RomFS
//! layout; step 2h puts it in the app itself.

use std::collections::HashMap;
use std::fs;

use citro3d::texture::{ColorFormat, Face, Filter, Mode, Texture, TextureParameters, Wrap};
use lcer_assets::entitymodel::EntityModels;
use lcer_assets::modeldata::ModelData;
use serde::Deserialize;

#[cfg(feature = "mc1_21_11")]
pub const RELEASE: &str = "1.21.11";

pub fn root() -> String {
    format!("sdmc:/3ds/lce-revival/{RELEASE}/")
}

/// An atlas: its pages on the GPU, and where each sprite's frames are.
pub struct Atlas {
    pub pages: Vec<Texture>,
    pub sizes: Vec<(u32, u32)>,
    pub sprites: Vec<Placement>,
    /// A page's levels as the file has them (no header), kept for a page that has animated sprites
    /// so they can be played inside it (`anim.rs` takes them).
    pub bodies: Vec<Option<Vec<u8>>>,
}

/// The atlas index's per-sprite entry (`lcer_assets::stitch::Placement`).
#[derive(Deserialize)]
pub struct Placement {
    pub id: String,
    pub page: usize,
    pub width: u32,
    pub height: u32,
    /// (frame index, top-left on the page), by frame index.
    pub frames: Vec<(u32, [u32; 2])>,
    pub animation: Option<Animation>,
}

#[derive(Deserialize)]
pub struct Animation {
    /// (frame index, ticks), in order.
    pub steps: Vec<(u32, u32)>,
}

#[derive(Deserialize)]
struct Index {
    sprites: Vec<Placement>,
}

impl Placement {
    /// Whether it has more than one frame to show over time.
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1 && self.animation.as_ref().is_some_and(|a| a.steps.len() > 1)
    }

    /// The frame shown `ticks` game ticks into the animation (the first frame when still).
    pub fn frame_at(&self, ticks: u32) -> [u32; 2] {
        let index = match &self.animation {
            Some(animation) if !animation.steps.is_empty() => {
                let total: u32 = animation.steps.iter().map(|(_, t)| t).sum();
                let mut left = ticks % total.max(1);
                let mut index = animation.steps[0].0;
                for (frame, t) in &animation.steps {
                    if left < *t {
                        index = *frame;
                        break;
                    }
                    left -= t;
                }
                index
            }
            _ => self.frames[0].0,
        };
        self.frames
            .iter()
            .find(|(f, _)| *f == index)
            .map_or(self.frames[0].1, |(_, at)| *at)
    }
}

pub fn load_models() -> Result<ModelData, String> {
    let path = format!("{}models.bin", root());
    let bytes = fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    ModelData::from_bytes(&bytes)
}

pub fn load_entity_models() -> Result<EntityModels, String> {
    let path = format!("{}entity_models.bin", root());
    let bytes = fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    EntityModels::from_bytes(&bytes)
}

/// A standalone texture's size as drawn (`textures.json`), by `namespace:path`.
#[derive(Deserialize, Clone, Copy)]
pub struct TextureSize {
    pub width: u32,
    pub height: u32,
}

pub fn load_texture_index() -> Result<HashMap<String, TextureSize>, String> {
    let path = format!("{}textures.json", root());
    let bytes = fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("textures.json: {e}"))
}

/// The index key and file of a texture a renderer names (`minecraft:textures/entity/cow/x.png`).
pub fn texture_key(id: &str) -> Option<(String, String)> {
    let (namespace, path) = id.split_once(':')?;
    let stem = path.strip_prefix("textures/")?.strip_suffix(".png")?;
    Some((
        format!("{namespace}:{stem}"),
        format!("{}textures/{namespace}/{stem}.bin", root()),
    ))
}

/// A standalone texture (one page; entity textures are never strips) as a GPU texture.
pub fn load_texture(id: &str) -> Result<(Texture, (u32, u32)), String> {
    let (_, file) = texture_key(id).ok_or_else(|| format!("{id}: not a texture path"))?;
    let bytes = fs::read(&file).map_err(|e| format!("{file}: {e}"))?;
    page_texture(&bytes).map_err(|e| format!("{file}: {e}"))
}

pub fn load_atlas(name: &str) -> Result<Atlas, String> {
    let dir = format!("{}atlases/", root());
    let index =
        fs::read(format!("{dir}{name}.json")).map_err(|e| format!("{dir}{name}.json: {e}"))?;
    let index: Index = serde_json::from_slice(&index).map_err(|e| format!("{name}.json: {e}"))?;
    let mut pages = Vec::new();
    let mut sizes = Vec::new();
    let mut bodies = Vec::new();
    for page in 0.. {
        let Ok(bytes) = fs::read(format!("{dir}{name}-{page}.bin")) else {
            break;
        };
        // The blocks atlas is what the world's pixels read most: in the GPU's own memory it reads
        // far faster than from main memory. It may not all fit beside the render targets, so a
        // page that doesn't goes to main memory.
        let (texture, size) = (if name == "blocks" {
            page_texture_in(&bytes, true).or_else(|_| page_texture_in(&bytes, false))
        } else {
            page_texture(&bytes)
        })
        .map_err(|e| format!("{name}-{page}.bin: {e}"))?;
        if name == "blocks" {
            println!("blocks-{page}: {} bytes", bytes.len() - 10);
        }
        // Only the blocks atlas is animated in place so far, and only on the pages that need it.
        let animated = name == "blocks"
            && index
                .sprites
                .iter()
                .any(|s| s.page == page && s.is_animated());
        bodies.push(animated.then(|| bytes[10..].to_vec()));
        pages.push(texture);
        sizes.push(size);
    }
    if pages.is_empty() {
        return Err(format!("{dir}{name}-0.bin: missing"));
    }
    Ok(Atlas {
        pages,
        sizes,
        sprites: index.sprites,
        bodies,
    })
}

/// Writes a main-memory texture's data out of the CPU's cache, so the GPU reads what was loaded:
/// citro3d's `C3D_TexLoadImage` only copies (`C3D_TexFlush` does this in C, but isn't bound). A VRAM
/// texture needs its source flushed before the copy instead.
pub fn flush_texture(texture: &Texture) {
    let Some(raw) = crate::anim::raw_texture(texture) else {
        return;
    };
    let mut size = 0u32;
    // SAFETY: level -1 asks for the whole chain: its start and total size.
    unsafe {
        let data = citro3d_sys::C3D_Tex2DGetImagePtr(raw, -1, &mut size);
        if !data.is_null() {
            let _ = ctru_sys::GSPGPU_FlushDataCache(data as *const _, size);
        }
    }
}

/// An `N3TX` page (`lcer_assets::stitch::Page::to_bytes`) as a GPU texture, its levels as built.
pub fn page_texture(bytes: &[u8]) -> Result<(Texture, (u32, u32)), String> {
    page_texture_in(bytes, false)
}

/// As `page_texture`, in the GPU's own memory (VRAM) or main memory.
pub fn page_texture_in(bytes: &[u8], on_vram: bool) -> Result<(Texture, (u32, u32)), String> {
    if bytes.len() < 10 || &bytes[..4] != b"N3TX" {
        return Err("not an N3TX page".into());
    }
    let format = match bytes[4] {
        0 => ColorFormat::Rgb565,
        1 => ColorFormat::Rgba4,
        2 => ColorFormat::Rgba5551,
        f => return Err(format!("unknown format {f}")),
    };
    let levels = bytes[5];
    let width = u16::from_le_bytes([bytes[6], bytes[7]]);
    let height = u16::from_le_bytes([bytes[8], bytes[9]]);
    let mut texture = Texture::new(TextureParameters {
        width,
        height,
        max_level: levels - 1,
        format,
        mode: Mode::Tex2D,
        on_vram,
    })
    .map_err(|e| format!("{e:?}"))?;
    // A VRAM texture is filled by a DMA copy, which reads linear memory only: stage the page there.
    // (Main memory textures are copied by the CPU from anywhere, so those skip it.)
    let staged;
    let data: &[u8] = if on_vram {
        let mut linear = Vec::with_capacity_in(bytes.len() - 10, ctru::linear::LinearAllocator);
        linear.extend_from_slice(&bytes[10..]);
        // Out of the CPU's cache before the DMA reads it: citro3d's copy doesn't flush, and cache
        // lines not yet written back reached the texture as whatever the memory held before
        // (scattered spoiled texels, found on hardware 2026-12-02).
        // SAFETY: a plain cache operation on our own buffer.
        unsafe {
            let _ =
                ctru_sys::GSPGPU_FlushDataCache(linear.as_ptr() as *const _, linear.len() as u32);
        }
        staged = linear;
        &staged
    } else {
        &bytes[10..]
    };
    // Level 0 takes the whole chain (citro3d checks for it); then each smaller level from its offset.
    texture
        .load_image_at_mipmap_level(data, Face::default(), 0)
        .map_err(|e| format!("{e:?}"))?;
    let mut offset = width as usize * height as usize * 2;
    for level in 1..levels {
        texture
            .load_image_at_mipmap_level(&data[offset..], Face::default(), level)
            .map_err(|e| format!("level {level}: {e:?}"))?;
        offset += (width as usize >> level) * (height as usize >> level) * 2;
    }
    if !on_vram {
        flush_texture(&texture);
    }
    // Pixels stay square up close; mip levels blend at a distance.
    texture.set_filter(Filter::Nearest, Filter::Nearest);
    texture.set_filter_mipmap(Filter::Linear);
    texture.set_wrap(Wrap::ClampToEdge, Wrap::ClampToEdge);
    Ok((texture, (width as u32, height as u32)))
}
