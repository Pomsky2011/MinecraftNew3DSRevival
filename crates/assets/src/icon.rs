//! An item as an inventory icon (DESIGN.md §13, 2026-12-02): its baked model put through the game's
//! GUI path (`GuiGraphics.renderItem`): moved to the slot's middle, scaled to the slot with y
//! flipped, the model's own `display.gui` transform, about the model's middle; each quad shaded by
//! the two lights the game sets for items (`Lighting`, from the side for blocks, the front for flat
//! items) on its facing. Pure arithmetic, so the 3DS draws what is checked here.

use std::f32::consts::{FRAC_PI_4, FRAC_PI_8};

use crate::modeldata::{BakedModel, FIXED_ONE, ItemTransform, SpriteRef};

/// One quad of an icon: corners in screen pixels about the slot's middle (x right, y down; z
/// towards the viewer), sprite-local texture coordinates, and its shade and tint index.
#[derive(Clone, Debug, PartialEq)]
pub struct IconQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub sprite: SpriteRef,
    pub shade: f32,
    pub tint: i8,
}

type Mat3 = [[f32; 3]; 3];

fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    out
}

fn apply(m: &Mat3, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

fn rot_x(a: f32) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn rot_y(a: f32) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn rot_z(a: f32) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / l)
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The game's two item lights in the slot's space: `(0.2, 1, -0.7)` and `(-0.2, 1, 0.7)`, turned
/// for 3D items (`rotateYXZ(-22.5°, 135°, 0)`) or flat ones (`scaling(1, -1, 1).rotateYXZ(62°,
/// 185.5°, 0)`).
fn lights(front: bool) -> [[f32; 3]; 2] {
    let base = [normalize([0.2, 1.0, -0.7]), normalize([-0.2, 1.0, 0.7])];
    let m = if front {
        let flip = [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]];
        mul(&flip, &mul(&rot_y(1.082_104_1), &rot_x(3.237_585_8)))
    } else {
        mul(&rot_y(-FRAC_PI_8), &rot_x(3.0 * FRAC_PI_4))
    };
    base.map(|l| normalize(apply(&m, l)))
}

/// The model's GUI rotation and scale as one matrix (`rotationXYZ`, then the scale), and its move.
fn transform(gui: Option<&ItemTransform>) -> (Mat3, [f32; 3]) {
    let Some(t) = gui else {
        return (
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [0.0; 3],
        );
    };
    let [rx, ry, rz] = t.rotation.map(f32::to_radians);
    let rotation = mul(&rot_x(rx), &mul(&rot_y(ry), &rot_z(rz)));
    let scale = [
        [t.scale[0], 0.0, 0.0],
        [0.0, t.scale[1], 0.0],
        [0.0, 0.0, t.scale[2]],
    ];
    (mul(&rotation, &scale), t.translation)
}

/// The model's quads as an icon `size` pixels across (16 in the game's GUI).
pub fn icon(model: &BakedModel, size: f32) -> Vec<IconQuad> {
    let (m, t) = transform(model.gui.as_ref());
    // The model's space, then the slot's: y flipped (screen y runs down) and scaled.
    let to_screen = |p: [f32; 3]| {
        let q = apply(&m, p.map(|c| c - 0.5));
        let q = [q[0] + t[0], q[1] + t[1], q[2] + t[2]];
        [q[0] * size, -q[1] * size, q[2] * size]
    };
    let [l0, l1] = lights(model.gui_light_front);
    model
        .quads
        .iter()
        .map(|quad| {
            let positions = quad
                .positions
                .map(|p| to_screen(p.map(|c| f32::from(c) / FIXED_ONE)));
            let n = quad.facing().normal().map(|c| c as f32);
            // The normal as the slot sees it (the same flip of y), for the lights.
            let n = normalize(apply(&m, n));
            let n = [n[0], -n[1], n[2]];
            // Flat items are lit so their faces show at full brightness.
            let shade = if model.gui_light_front {
                1.0
            } else {
                ((dot(l0, n).max(0.0) + dot(l1, n).max(0.0)) * 0.6 + 0.4).min(1.0)
            };
            IconQuad {
                positions,
                uvs: quad.uvs.map(|uv| uv.map(|c| f32::from(c) / FIXED_ONE)),
                sprite: quad.sprite,
                shade,
                tint: quad.tint,
            }
        })
        .collect()
}

/// Where an item's tint index takes its colour from (`ItemTintSource`), for the model an icon is
/// drawn with: a fixed colour, the grass colour map at a temperature and downfall, or a source the
/// stack decides (a dye, a potion) at its default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TintSource {
    Constant(u32),
    Grass { temperature: f32, downfall: f32 },
    Default(u32),
}

/// The tints of the first model an item definition names (the one [`crate::modeldata::ItemData`]
/// lists first), in tint-index order: tint index `i` takes source `i`, an index past the list none.
pub fn first_model_tints(definition: &str) -> Vec<TintSource> {
    fn find(v: &serde_json::Value) -> Option<&serde_json::Value> {
        match v {
            serde_json::Value::Object(o) => {
                if o.get("type").and_then(|t| t.as_str()) == Some("minecraft:model") {
                    return Some(v);
                }
                o.values().find_map(find)
            }
            serde_json::Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    let Ok(json) = serde_json::from_str::<serde_json::Value>(definition) else {
        return Vec::new();
    };
    let Some(model) = find(&json) else {
        return Vec::new();
    };
    let argb = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_i64()).unwrap_or(-1) as u32;
    model["tints"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| match t["type"].as_str() {
            Some("minecraft:constant") => TintSource::Constant(argb(t.get("value"))),
            Some("minecraft:grass") => TintSource::Grass {
                temperature: t["temperature"].as_f64().unwrap_or(0.5) as f32,
                downfall: t["downfall"].as_f64().unwrap_or(1.0) as f32,
            },
            _ => TintSource::Default(argb(t.get("default"))),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The faces of a full cube that a block item in a slot shows.
    #[test]
    fn tints_are_the_first_models() {
        let grass = r#"{"model":{"type":"minecraft:model","model":"minecraft:block/grass_block","tints":[{"type":"minecraft:grass","downfall":1.0,"temperature":0.5}]}}"#;
        assert_eq!(
            first_model_tints(grass),
            vec![TintSource::Grass {
                temperature: 0.5,
                downfall: 1.0
            }]
        );
        let leaves = r#"{"model":{"type":"minecraft:model","model":"minecraft:block/oak_leaves","tints":[{"type":"minecraft:constant","value":-12012264}]}}"#;
        assert_eq!(
            first_model_tints(leaves),
            vec![TintSource::Constant(-12012264i32 as u32)]
        );
        let torch = r#"{"model":{"type":"minecraft:model","model":"minecraft:item/torch"}}"#;
        assert!(first_model_tints(torch).is_empty());
    }

    #[test]
    fn a_block_icon_shows_its_top_brightest() {
        let gui = ItemTransform {
            rotation: [30.0, 225.0, 0.0],
            translation: [0.0; 3],
            scale: [0.625; 3],
        };
        let (m, _) = transform(Some(&gui));
        let [l0, l1] = lights(false);
        let shade = |n: [f32; 3]| {
            let n = normalize(apply(&m, n));
            let n = [n[0], -n[1], n[2]];
            ((dot(l0, n).max(0.0) + dot(l1, n).max(0.0)) * 0.6 + 0.4).min(1.0)
        };
        let (up, north, west) = (
            shade([0.0, 1.0, 0.0]),
            shade([0.0, 0.0, -1.0]),
            shade([-1.0, 0.0, 0.0]),
        );
        // The three faces seen are lit differently, the top the most.
        assert!(up > north && up > west, "up {up} north {north} west {west}");
        assert!((north - west).abs() > 0.05, "north {north} west {west}");
        // The cube fits the slot: 0.625 of 16 across its faces, its corners within the slot.
        let corner = apply(&m, [0.5, 0.5, 0.5]);
        assert!(corner.iter().all(|c| c.abs() * 16.0 <= 9.0), "{corner:?}");
    }
}
