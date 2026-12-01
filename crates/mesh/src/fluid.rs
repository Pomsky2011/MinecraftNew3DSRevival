//! Water and lava (DESIGN.md §7). They have no model: each block's fluid is a column whose four top
//! corners stand as high as the fluid around them pulls them, with its sides and bottom drawn only
//! where nothing hides them. The rules follow the game's (`LiquidBlockRenderer`, `FlowingFluid`):
//! corner heights from the neighbours, the flow direction turning the top's texture, a face left
//! out against the same fluid or a full block.
//!
//! Known gap: the game hides a fluid face behind any neighbour face that covers it, partial ones
//! included (a low flow beside a bottom slab); the table only knows whether a face is full, so only
//! those hide it.

use n3dsr_assets::modeldata::SpriteRef;
use n3dsr_core::block::{BlockTable, Face, Fluid, FluidKind, Layer, StateId, flags};
use n3dsr_core::mth;

use crate::{Assets, Quad, SectionMesh, World, colour, direction_shade};

/// The sprites fluid quads show, from the blocks atlas.
#[derive(Clone, Copy, Debug)]
pub struct FluidSprites {
    pub water_still: SpriteRef,
    pub water_flow: SpriteRef,
    /// A flat side drawn where water meets glass, ice or leaves (the game's `water_overlay`).
    pub water_overlay: SpriteRef,
    pub lava_still: SpriteRef,
    pub lava_flow: SpriteRef,
}

/// How high a source stands, nine eighths less one ninth: the game's `0.8888889`.
const SOURCE_HEIGHT: f32 = 0.888_888_9;
/// The gap kept between a fluid's faces and the neighbouring block's, against fighting for depth.
const GAP: f32 = 0.001;

/// What a fluid block looks at around itself.
struct Around<'a> {
    world: &'a dyn World,
    blocks: &'a BlockTable,
    kind: FluidKind,
    /// The block's own position.
    at: [i32; 3],
}

impl Around<'_> {
    fn pos(&self, dx: i32, dy: i32, dz: i32) -> [i32; 3] {
        [self.at[0] + dx, self.at[1] + dy, self.at[2] + dz]
    }

    fn state(&self, p: [i32; 3]) -> StateId {
        self.world.state(p[0], p[1], p[2])
    }

    fn fluid(&self, p: [i32; 3]) -> Option<Fluid> {
        self.blocks.fluid(self.state(p))
    }

    /// Whether the block at `p` holds this kind of fluid (`Fluid.isSame`).
    fn same(&self, p: [i32; 3]) -> bool {
        self.fluid(p).is_some_and(|f| f.kind == self.kind)
    }

    /// How high the fluid stands at `p`, whole under more of itself; 0 for something it can flow
    /// into and -1 for something solid, which doesn't pull the corners down.
    fn height(&self, p: [i32; 3]) -> f32 {
        let state = self.state(p);
        match self.blocks.fluid(state) {
            Some(f) if f.kind == self.kind => {
                if self.same([p[0], p[1] + 1, p[2]]) {
                    1.0
                } else {
                    f.own_height()
                }
            }
            _ if self.blocks.has_flag(state, flags::SOLID) => -1.0,
            _ => 0.0,
        }
    }

    /// A corner's height: the average of the heights of the blocks meeting there (`centre`, the two
    /// beside it, `a` and `b`, and the one diagonal, at `diagonal`), the fuller ones counting ten
    /// times as much; whole if either neighbour beside is.
    fn corner(&self, centre: f32, a: f32, b: f32, diagonal: [i32; 3]) -> f32 {
        if a >= 1.0 || b >= 1.0 {
            return 1.0;
        }
        let (mut sum, mut weight) = (0.0f32, 0.0f32);
        let mut add = |h: f32| {
            if h >= 0.8 {
                sum += h * 10.0;
                weight += 10.0;
            } else if h >= 0.0 {
                sum += h;
                weight += 1.0;
            }
        };
        if a > 0.0 || b > 0.0 {
            let d = self.height(diagonal);
            if d >= 1.0 {
                return 1.0;
            }
            add(d);
        }
        add(centre);
        add(b);
        add(a);
        sum / weight
    }

    /// Whether the block `state` beside the fluid, in direction `face` from it, has a full face
    /// toward it that hides the fluid's face (`height` is how far up that face reaches: only a
    /// whole-height fluid is hidden by a block over it).
    fn hidden_by(&self, face: Face, height: f32, state: StateId) -> bool {
        self.blocks.face_full(state, face.opposite()) && (face != Face::Up || height == 1.0)
    }

    /// The direction the fluid flows in the plane, as a unit vector (`FlowingFluid.getFlow`).
    fn flow(&self, fluid: Fluid) -> [f64; 2] {
        let (mut x, mut z) = (0.0f64, 0.0f64);
        for face in [Face::North, Face::South, Face::West, Face::East] {
            let (dx, _, dz) = face.offset();
            let p = self.pos(dx, 0, dz);
            // Empty space or this fluid pulls; anything else doesn't count.
            let there = self.fluid(p);
            if there.is_some_and(|f| f.kind != self.kind) {
                continue;
            }
            let own = there.map_or(0.0, Fluid::own_height);
            let mut pull = 0.0f32;
            if own == 0.0 {
                let state = self.state(p);
                let blocks_motion = self.blocks.has_flag(state, flags::SOLID)
                    || self.blocks.has_flag(state, flags::OCCLUDES);
                if !blocks_motion {
                    let below = self.fluid([p[0], p[1] - 1, p[2]]);
                    if below.is_none_or(|f| f.kind == self.kind) {
                        let below_height = below.map_or(0.0, Fluid::own_height);
                        if below_height > 0.0 {
                            pull = fluid.own_height() - (below_height - SOURCE_HEIGHT);
                        }
                    }
                }
            } else {
                pull = fluid.own_height() - own;
            }
            if pull != 0.0 {
                x += f64::from(dx) * f64::from(pull);
                z += f64::from(dz) * f64::from(pull);
            }
        }
        let mut y = 0.0f64;
        if fluid.falling {
            // Falling past a solid wall bends the flow down.
            let walled = [Face::North, Face::South, Face::West, Face::East]
                .into_iter()
                .any(|face| {
                    let (dx, _, dz) = face.offset();
                    let p = self.pos(dx, 0, dz);
                    self.solid_face(p, face) || self.solid_face([p[0], p[1] + 1, p[2]], face)
                });
            if walled {
                let (nx, nz) = normalize2(x, z);
                (x, y, z) = (nx, -6.0, nz);
            }
        }
        let length = (x * x + y * y + z * z).sqrt();
        if length < 1.0e-5 {
            [0.0, 0.0]
        } else {
            [x / length, z / length]
        }
    }

    /// Whether the block at `p` has a solid face toward the fluid beside it (the game's
    /// `isSolidFace`): not another of this fluid, and not ice.
    fn solid_face(&self, p: [i32; 3], face: Face) -> bool {
        let state = self.state(p);
        if self.same(p) {
            return false;
        }
        if face == Face::Up {
            return true;
        }
        !self.blocks.half_transparent(self.blocks.block_of(state))
            && self.blocks.face_full(state, face.opposite())
    }
}

fn normalize2(x: f64, z: f64) -> (f64, f64) {
    let length = (x * x + z * z).sqrt();
    if length < 1.0e-5 {
        (0.0, 0.0)
    } else {
        (x / length, z / length)
    }
}

/// A position in a sprite, as a quad's UVs have it (1/4096 of the sprite).
fn uv(u: f32, v: f32) -> [i16; 2] {
    [(u * 4096.0).round() as i16, (v * 4096.0).round() as i16]
}

/// Meshes the fluid in the block at `local` of a section (absolute position `at`), if it has one.
pub fn mesh_fluid(
    mesh: &mut SectionMesh,
    world: &dyn World,
    assets: &Assets,
    sprites: &FluidSprites,
    state: StateId,
    local: [i32; 3],
    at: [i32; 3],
) {
    let blocks = assets.blocks;
    let Some(fluid) = blocks.fluid(state) else {
        return;
    };
    let lava = fluid.kind == FluidKind::Lava;
    let (still, flowing) = if lava {
        (sprites.lava_still, sprites.lava_flow)
    } else {
        (sprites.water_still, sprites.water_flow)
    };
    let layer = if lava {
        Layer::Solid
    } else {
        Layer::Translucent
    };
    let here = Around {
        world,
        blocks,
        kind: fluid.kind,
        at,
    };
    let rgb = if lava {
        [255; 3]
    } else {
        colour::water(world, assets, at[0], at[1], at[2])
    };

    let above = here.pos(0, 1, 0);
    let below = here.pos(0, -1, 0);
    let below_state = here.state(below);
    let hidden_own = |face: Face| blocks.face_full(state, face);
    let shows = |face: Face| {
        let (dx, dy, dz) = face.offset();
        !hidden_own(face) && !here.same(here.pos(dx, dy, dz))
    };
    let top = !here.same(above);
    let bottom = shows(Face::Down) && !here.hidden_by(Face::Down, SOURCE_HEIGHT, below_state);
    let sides = [Face::North, Face::South, Face::West, Face::East].map(shows);
    if !top && !bottom && !sides.contains(&true) {
        return;
    }

    // The corners: north-west, south-west, south-east, north-east.
    let centre = here.height(at);
    let [mut nw, mut sw, mut se, mut ne] = [1.0f32; 4];
    if centre < 1.0 {
        let north = here.height(here.pos(0, 0, -1));
        let south = here.height(here.pos(0, 0, 1));
        let east = here.height(here.pos(1, 0, 0));
        let west = here.height(here.pos(-1, 0, 0));
        ne = here.corner(centre, north, east, here.pos(1, 0, -1));
        nw = here.corner(centre, north, west, here.pos(-1, 0, -1));
        se = here.corner(centre, south, east, here.pos(1, 0, 1));
        sw = here.corner(centre, south, west, here.pos(-1, 0, 1));
    }

    let (x, y, z) = (local[0] as f32, local[1] as f32, local[2] as f32);
    let floor = if bottom { GAP } else { 0.0 };
    // The game lights a fluid face by the brighter of its block and the one above.
    let light = |p: [i32; 3]| {
        let a = world.light(p[0], p[1], p[2]);
        let b = world.light(p[0], p[1] + 1, p[2]);
        (a.0.max(b.0), a.1.max(b.1))
    };
    let shaded = |face: Face| rgb.map(|c| (f32::from(c) * direction_shade(face)).round() as u8);
    let mut put = |positions: [[f32; 3]; 4],
                   uvs: [[i16; 2]; 4],
                   sprite: SpriteRef,
                   face: Face,
                   lit: (u8, u8)| {
        mesh.layer_mut(layer).push(Quad {
            positions,
            uvs,
            sprite,
            colour: shaded(face),
            sky: lit.0,
            block: lit.1,
            leaves: false,
            overlay: false,
        });
    };

    let min_top = nw.min(sw).min(se.min(ne));
    if top && !here.hidden_by(Face::Up, min_top, here.state(above)) {
        // The surface sits a hair under the block's top, so the one above doesn't fight it.
        nw -= GAP;
        sw -= GAP;
        se -= GAP;
        ne -= GAP;
        let [fx, fz] = here.flow(fluid);
        let (sprite, uvs) = if fx == 0.0 && fz == 0.0 {
            (
                still,
                [uv(0.0, 0.0), uv(0.0, 1.0), uv(1.0, 1.0), uv(1.0, 0.0)],
            )
        } else {
            // The flow's texture runs along the flow: turned to it about the sprite's middle.
            let angle = mth::real_atan2(fz, fx) as f32 - std::f32::consts::FRAC_PI_2;
            let s = mth::sin(f64::from(angle)) * 0.25;
            let c = mth::cos(f64::from(angle)) * 0.25;
            (
                flowing,
                [
                    uv(0.5 + (-c - s), 0.5 + (-c + s)),
                    uv(0.5 + (-c + s), 0.5 + (c + s)),
                    uv(0.5 + (c + s), 0.5 + (c - s)),
                    uv(0.5 + (c - s), 0.5 + (-c - s)),
                ],
            )
        };
        let lit = light(at);
        let up = [
            [x, y + nw, z],
            [x, y + sw, z + 1.0],
            [x + 1.0, y + se, z + 1.0],
            [x + 1.0, y + ne, z],
        ];
        put(up, uvs, sprite, Face::Up, lit);
        // Seen from underneath too, when there is somewhere to see it from.
        if backward_up_face(&here, above) {
            put(
                [up[0], up[3], up[2], up[1]],
                [uvs[0], uvs[3], uvs[2], uvs[1]],
                sprite,
                Face::Up,
                lit,
            );
        }
    }

    if bottom {
        put(
            [
                [x, y + floor, z + 1.0],
                [x, y + floor, z],
                [x + 1.0, y + floor, z],
                [x + 1.0, y + floor, z + 1.0],
            ],
            [uv(0.0, 1.0), uv(0.0, 0.0), uv(1.0, 0.0), uv(1.0, 1.0)],
            still,
            Face::Down,
            light(below),
        );
    }

    let lit = light(at);
    // Each side from its first corner to its second, seen from outside.
    let walls = [
        (Face::North, nw, ne, [x, z + GAP], [x + 1.0, z + GAP]),
        (
            Face::South,
            se,
            sw,
            [x + 1.0, z + 1.0 - GAP],
            [x, z + 1.0 - GAP],
        ),
        (Face::West, sw, nw, [x + GAP, z + 1.0], [x + GAP, z]),
        (
            Face::East,
            ne,
            se,
            [x + 1.0 - GAP, z],
            [x + 1.0 - GAP, z + 1.0],
        ),
    ];
    for (i, (face, ha, hb, a, b)) in walls.into_iter().enumerate() {
        let (dx, _, dz) = face.offset();
        let beside = here.pos(dx, 0, dz);
        if !sides[i] || here.hidden_by(face, ha.max(hb), here.state(beside)) {
            continue;
        }
        // Water against glass, ice or leaves gets a flat one-sided overlay instead.
        let overlay = !lava && {
            let block = blocks.block_of(here.state(beside));
            blocks.half_transparent(block) || blocks.is_leaves(block)
        };
        let sprite = if overlay {
            sprites.water_overlay
        } else {
            flowing
        };
        let v = |h: f32| (1.0 - h) * 0.5;
        let wall = [
            [a[0], y + ha, a[1]],
            [b[0], y + hb, b[1]],
            [b[0], y + floor, b[1]],
            [a[0], y + floor, a[1]],
        ];
        let uvs = [uv(0.0, v(ha)), uv(0.5, v(hb)), uv(0.5, 0.5), uv(0.0, 0.5)];
        put(wall, uvs, sprite, face, lit);
        if !overlay {
            put(
                [wall[3], wall[2], wall[1], wall[0]],
                [uvs[3], uvs[2], uvs[1], uvs[0]],
                sprite,
                face,
                lit,
            );
        }
    }
}

/// Whether the surface needs a second face looking down: some block around the one above is
/// neither this fluid nor a solid block, so the surface can be seen from below.
fn backward_up_face(here: &Around, above: [i32; 3]) -> bool {
    (-1..=1).any(|dz| {
        (-1..=1).any(|dx| {
            let p = [above[0] + dx, above[1], above[2] + dz];
            let state = here.state(p);
            !here.same(p)
                && !(here.blocks.has_flag(state, flags::OCCLUDES)
                    && Face::ALL.iter().all(|&f| here.blocks.face_full(state, f)))
        })
    })
}
