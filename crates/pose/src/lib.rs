//! Entity models posed as Java poses them (DESIGN.md §3.8): each part's pose starts at its baked
//! rest pose, keyframe animations add to it (`keyframe`), and each model's own code moves it
//! (procedural animation, reimplemented here per model family). Nothing here draws or knows the
//! 3DS: the client draws the poses, and the PC tests them against the game's own, bit for bit.

use lcer_assets::entitymodel::Layer;

pub mod ease;
pub mod hand;
pub mod keyframe;
pub mod model;
pub mod state;

/// A part's pose, as `ModelPart` holds it: position (pixels), rotation (radians), scale; whether
/// it's shown (with the parts under it), and whether its own cubes are skipped while the parts
/// under it are still drawn (an armadillo's body, when it's rolled into its shell).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartPose {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
    pub visible: bool,
    pub skip_draw: bool,
}

/// Every part's baked pose, in the layer's `parts` order.
pub fn rest(layer: &Layer) -> Vec<PartPose> {
    layer
        .parts
        .iter()
        .map(|p| PartPose {
            position: p.position,
            rotation: p.rotation,
            scale: p.scale,
            visible: p.visible,
            skip_draw: false,
        })
        .collect()
}

/// A part by name as `ModelPart.createPartLookup` finds it: `root` the root; otherwise the first
/// match taking each part's children in order, all of them before any grandchildren.
pub fn find(layer: &Layer, name: &str) -> Option<usize> {
    if name == "root" {
        return Some(0);
    }
    fn search(layer: &Layer, part: usize, name: &str) -> Option<usize> {
        let children: Vec<usize> = (0..layer.parts.len())
            .filter(|&c| layer.parts[c].parent == Some(part as u16))
            .collect();
        children
            .iter()
            .copied()
            .find(|&c| layer.parts[c].path.rsplit('/').next() == Some(name))
            .or_else(|| children.iter().find_map(|&c| search(layer, c, name)))
    }
    search(layer, 0, name)
}

/// A part's own child by name, as `ModelPart.getChild` finds it.
pub fn child(layer: &Layer, parent: usize, name: &str) -> Option<usize> {
    (parent + 1..layer.parts.len()).find(|&c| {
        layer.parts[c].parent == Some(parent as u16)
            && layer.parts[c].path.rsplit('/').next() == Some(name)
    })
}
