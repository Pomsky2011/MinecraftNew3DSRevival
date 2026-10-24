//! The model viewer: picks a block or item from `models.bin` and turns its quads into vertices,
//! one batch per atlas page.

use n3dsr_assets::model::Direction;
use n3dsr_assets::modeldata::{FIXED_ONE, ModelData, SpriteRef};

use crate::data::Atlas;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub colour: [f32; 3],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Blocks,
    Items,
}

/// Which atlas a batch draws from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    Blocks,
    Items,
}

/// A run of the selection's quads on one page of one atlas.
pub struct Batch {
    pub sheet: Sheet,
    pub page: usize,
    pub vertices: Vec<Vertex>,
}

/// What's shown, for the bottom screen.
pub struct Shown {
    pub name: String,
    pub detail: String,
    pub quads: usize,
    /// The first quad's atlas, page, sprite and where its frame sits on the page.
    pub first: Option<String>,
}

/// A fixed plains-like green for tinted faces, until biomes give real tints.
const TINT: [f32; 3] = [
    0x91 as f32 / 255.0,
    0xBD as f32 / 255.0,
    0x59 as f32 / 255.0,
];

/// Java's directional face shading, for faces with `shade`.
fn shading(facing: Direction) -> f32 {
    match facing {
        Direction::Down => 0.5,
        Direction::Up => 1.0,
        Direction::North | Direction::South => 0.8,
        Direction::West | Direction::East => 0.6,
    }
}

pub fn count(data: &ModelData, mode: Mode) -> usize {
    match mode {
        Mode::Blocks => data.blockstates.len(),
        Mode::Items => data.items.len(),
    }
}

/// The models a selection shows: a block's first variant, or its multipart parts (each part's
/// first choice); an item's first model.
fn models(data: &ModelData, mode: Mode, index: usize) -> (Shown, Vec<u32>) {
    match mode {
        Mode::Blocks => {
            let state = &data.blockstates[index];
            if let Some((key, choices)) = state.variants.first() {
                let shown = Shown {
                    name: state.id.clone(),
                    detail: if key.is_empty() {
                        "(every state)".into()
                    } else {
                        key.clone()
                    },
                    quads: 0,
                    first: None,
                };
                (
                    shown,
                    choices.first().map(|c| c.model).into_iter().collect(),
                )
            } else {
                let parts = state
                    .multipart
                    .iter()
                    .filter_map(|(_, choices)| choices.first().map(|c| c.model))
                    .collect();
                let shown = Shown {
                    name: state.id.clone(),
                    detail: format!("multipart, all {} parts", state.multipart.len()),
                    quads: 0,
                    first: None,
                };
                (shown, parts)
            }
        }
        Mode::Items => {
            let item = &data.items[index];
            let shown = Shown {
                name: item.id.clone(),
                detail: item
                    .models
                    .first()
                    .map_or("(no model)".into(), |(m, _)| m.clone()),
                quads: 0,
                first: None,
            };
            (
                shown,
                item.models.first().map(|(_, i)| *i).into_iter().collect(),
            )
        }
    }
}

/// The selection's batches at `ticks` into its animations.
pub fn build(
    data: &ModelData,
    blocks: &Atlas,
    items: &Atlas,
    mode: Mode,
    index: usize,
    ticks: u32,
) -> (Shown, Vec<Batch>) {
    let (mut shown, model_indices) = models(data, mode, index);
    let mut batches: Vec<Batch> = Vec::new();
    for model in model_indices {
        for quad in &data.models[model as usize].quads {
            shown.quads += 1;
            let (sheet, atlas, sprite) = match quad.sprite {
                SpriteRef::Blocks(i) => (Sheet::Blocks, blocks, i as usize),
                SpriteRef::Items(i) => (Sheet::Items, items, i as usize),
                // The missing texture is each atlas's first sprite.
                SpriteRef::Missing => (Sheet::Blocks, blocks, 0),
            };
            let placement = &atlas.sprites[sprite];
            let (page_w, page_h) = atlas.sizes[placement.page];
            let [x, y] = placement.frame_at(ticks);
            if shown.first.is_none() {
                let atlas_name = if sheet == Sheet::Blocks {
                    "blocks"
                } else {
                    "items"
                };
                shown.first = Some(format!(
                    "{atlas_name}-{} #{sprite} {}\nat {x},{y} {}x{}",
                    placement.page, placement.id, placement.width, placement.height
                ));
            }
            let shade = if quad.shade() {
                shading(quad.facing())
            } else {
                1.0
            };
            let colour = if quad.tint >= 0 {
                TINT.map(|c| c * shade)
            } else {
                [shade; 3]
            };
            let corner = |i: usize| {
                let p = quad.positions[i].map(|c| c as f32 / FIXED_ONE - 0.5);
                let [u, v] = quad.uvs[i].map(|c| c as f32 / FIXED_ONE);
                // Sprite-local (v down) to the page's texture coordinates (v up).
                let pu = (x as f32 + u * placement.width as f32) / page_w as f32;
                let pv = 1.0 - (y as f32 + v * placement.height as f32) / page_h as f32;
                Vertex {
                    position: p,
                    uv: [pu, pv],
                    colour,
                }
            };
            // A new batch at each change of page, so quads draw in the model's order: an overlay
            // after the face it covers, as Java draws them.
            let batch = match batches.last_mut() {
                Some(last) if last.sheet == sheet && last.page == placement.page => last,
                _ => {
                    batches.push(Batch {
                        sheet,
                        page: placement.page,
                        vertices: Vec::new(),
                    });
                    batches.last_mut().unwrap()
                }
            };
            for i in [0, 1, 2, 0, 2, 3] {
                batch.vertices.push(corner(i));
            }
        }
    }
    (shown, batches)
}

/// Every atlas page, for the page view.
pub fn pages(blocks: &Atlas, items: &Atlas) -> Vec<(Sheet, usize)> {
    let blocks = (0..blocks.pages.len()).map(|p| (Sheet::Blocks, p));
    blocks
        .chain((0..items.pages.len()).map(|p| (Sheet::Items, p)))
        .collect()
}

/// One atlas page whole, as a flat 2×1 rectangle facing the camera (top of the image at the top).
pub fn page((sheet, page): (Sheet, usize)) -> (Shown, Vec<Batch>) {
    let name = if sheet == Sheet::Blocks {
        "blocks"
    } else {
        "items"
    };
    let corner = |x: f32, y: f32| Vertex {
        position: [x * 2.0 - 1.0, 0.5 - y, 0.0],
        uv: [x, 1.0 - y],
        colour: [1.0; 3],
    };
    let [mut a, b, c, d] = [
        corner(0.0, 0.0),
        corner(0.0, 1.0),
        corner(1.0, 1.0),
        corner(1.0, 0.0),
    ];
    // The top-left corner red, from the geometry alone: tells a turned texture from a turned view.
    a.colour = [1.0, 0.0, 0.0];
    let shown = Shown {
        name: format!("page view: {name}-{page}"),
        detail: "red corner = geometry's top left".into(),
        quads: 1,
        first: None,
    };
    (
        shown,
        vec![Batch {
            sheet,
            page,
            vertices: vec![a, b, c, a, c, d],
        }],
    )
}
