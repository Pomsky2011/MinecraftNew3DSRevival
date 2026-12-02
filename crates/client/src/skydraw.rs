//! Drawing the sky (DESIGN.md §13, 2026-12-02): the game's layers in its order, behind the world with
//! no depth: the sky disc fading to the fog colour, the sunrise and sunset glow, the sun, the moon in
//! its phase and the stars, and, when the camera is under the horizon, a dark disc. The shapes are
//! built once (their colours are constants of the texture stages, which change each frame); the
//! numbers come from `skyview`.

use citro3d::math::Matrix4;
use citro3d::render::effect::CullMode;
use citro3d::{attrib, buffer, texenv};
use ctru::linear::LinearAllocator;
use lcer_core::sky::stars;

use crate::data::{self, Atlas};
use crate::skyview::Celestial;
use crate::viewer::{FULL_LIGHT, Vertex};

/// How far out the sun and moon are, and how big (half a side): the game's.
const SUN_HEIGHT: f32 = 100.0;
const SUN_SIZE: f32 = 30.0;
const MOON_SIZE: f32 = 20.0;
/// The disc's radius, how far above the camera it is, and the dark disc's below.
const DISC_RADIUS: f32 = 512.0;
const DISC_HEIGHT: f32 = 16.0;
const DARK_DISC_HEIGHT: f32 = -4.0;

/// The moon's phases in the game's order, by the name of their sprite.
const MOON_PHASES: [&str; 8] = [
    "full_moon",
    "waning_gibbous",
    "third_quarter",
    "waning_crescent",
    "new_moon",
    "waxing_crescent",
    "first_quarter",
    "waxing_gibbous",
];

/// A shape on the GPU: its buffer, and the page of the atlas it takes its texture from, if any.
struct Shape {
    info: buffer::Info,
    page: usize,
}

pub struct SkyDraw {
    atlas: Atlas,
    disc: Shape,
    dark_disc: Shape,
    sunrise: Shape,
    sun: Shape,
    /// By index into `MOON_PHASES`.
    moons: Vec<Shape>,
    stars: Shape,
    // The texture stages.
    fog_colour: texenv::TexEnv,
    fade_to_sky: texenv::TexEnv,
    tinted: texenv::TexEnv,
    textured_tinted: texenv::TexEnv,
    flat: texenv::TexEnv,
}

fn vertex(position: [f32; 3], uv: [f32; 2], colour: [f32; 4]) -> Vertex {
    Vertex {
        position,
        uv,
        colour,
    }
}

/// A triangle fan (a centre then a ring, closed) as triangles.
fn fan(centre: Vertex, ring: &[Vertex]) -> Vec<Vertex> {
    let mut out = Vec::new();
    for pair in ring.windows(2) {
        out.extend([centre, pair[0], pair[1]]);
    }
    out
}

/// A disc of rings round the camera's vertical, at `height`, whose vertex colour is a grey that
/// falls from 1 at the centre as the fog the game applies rises (`distance / sky_end`, reaching 1 at
/// `sky_end`): rings where it is a quarter, half, three quarters and all, so the fade is straight
/// where the game's is.
fn disc(height: f32, sky_end: f32) -> Vec<Vertex> {
    let grey = |distance: f32| {
        let v = 1.0 - (distance / sky_end).min(1.0);
        [v, v, v, 1.0]
    };
    let mut radii = Vec::new();
    for quarter in 1..=4 {
        let distance = sky_end * quarter as f32 / 4.0;
        let r2 = distance * distance - height * height;
        if r2 > 1.0 {
            radii.push(r2.sqrt());
        }
    }
    radii.push(DISC_RADIUS);
    let segments = 8;
    let ring = |r: f32| -> Vec<Vertex> {
        (0..=segments)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / segments as f32;
                let (x, z) = (r * angle.cos(), r * angle.sin());
                let distance = (r * r + height * height).sqrt();
                vertex([x, height, z], [0.0, 0.0], grey(distance))
            })
            .collect()
    };
    let centre = vertex([0.0, height, 0.0], [0.0, 0.0], grey(height.abs()));
    let mut out = fan(centre, &ring(radii[0]));
    for pair in radii.windows(2) {
        let (inner, outer) = (ring(pair[0]), ring(pair[1]));
        for i in 0..segments {
            out.extend([
                inner[i],
                outer[i],
                outer[i + 1],
                inner[i],
                outer[i + 1],
                inner[i + 1],
            ]);
        }
    }
    out
}

/// A quad in the x-z plane at height 0, side two, split into two triangles; `uvs` for the corners
/// `(-1,-1) (1,-1) (1,1) (-1,1)` in x and z.
fn plane_quad(uvs: [[f32; 2]; 4]) -> Vec<Vertex> {
    let corners = [
        [-1.0, 0.0, -1.0],
        [1.0, 0.0, -1.0],
        [1.0, 0.0, 1.0],
        [-1.0, 0.0, 1.0],
    ];
    let white = [1.0, 1.0, 1.0, FULL_LIGHT];
    [0, 1, 2, 0, 2, 3]
        .map(|i| vertex(corners[i], uvs[i], white))
        .to_vec()
}

/// The sunrise glow's fan: opaque at its centre over the sun's place, clear all round.
fn sunrise_fan() -> Vec<Vertex> {
    let centre = vertex([0.0, 100.0, 0.0], [0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
    let ring: Vec<Vertex> = (0..=16)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 16.0;
            vertex(
                [
                    angle.sin() * 120.0,
                    angle.cos() * 120.0,
                    -angle.cos() * 40.0,
                ],
                [0.0, 0.0],
                [1.0, 1.0, 1.0, 0.0],
            )
        })
        .collect();
    fan(centre, &ring)
}

fn star_quads() -> Vec<Vertex> {
    let mut out = Vec::new();
    for quad in stars() {
        for i in [0, 1, 2, 0, 2, 3] {
            out.push(vertex(quad[i], [0.0, 0.0], [1.0; 4]));
        }
    }
    out
}

/// 0xAABBGGRR, as the texture stages' constants are.
fn constant(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    byte(a) << 24 | byte(b) << 16 | byte(g) << 8 | byte(r)
}

impl SkyDraw {
    /// Builds the shapes; `sky_end` is how far the sky's fade reaches (blocks).
    pub fn new(attributes: &attrib::Info, sky_end: f32) -> Result<SkyDraw, String> {
        let atlas = data::load_atlas("celestials")?;
        let shape = |vertices: Vec<Vertex>, page: usize| -> Result<Shape, String> {
            let mut linear = Vec::with_capacity_in(vertices.len(), LinearAllocator);
            linear.extend_from_slice(&vertices);
            let mut info = buffer::Info::new();
            info.add(
                buffer::Buffer::new_in_linear(linear),
                attributes.permutation(),
            )
            .map_err(|e| format!("sky buffer: {e:?}"))?;
            Ok(Shape { info, page })
        };
        // A sprite's frame on its page, as the page's own texture coordinates for the corners.
        let sprite = |name: &str| -> Result<(usize, [f32; 4]), String> {
            let placement = atlas
                .sprites
                .iter()
                .find(|s| s.id == format!("minecraft:{name}"))
                .ok_or_else(|| format!("celestials has no {name}"))?;
            let (pw, ph) = atlas.sizes[placement.page];
            let [x, y] = placement.frame_at(0);
            let (u0, u1) = (
                x as f32 / pw as f32,
                (x + placement.width) as f32 / pw as f32,
            );
            // Sprite-local rows count down; the page's texture coordinates count up.
            let (v0, v1) = (
                1.0 - y as f32 / ph as f32,
                1.0 - (y + placement.height) as f32 / ph as f32,
            );
            Ok((placement.page, [u0, v0, u1, v1]))
        };
        let (sun_page, [u0, v0, u1, v1]) = sprite("sun")?;
        let sun = shape(
            plane_quad([[u0, v0], [u1, v0], [u1, v1], [u0, v1]]),
            sun_page,
        )?;
        let mut moons = Vec::new();
        for phase in MOON_PHASES {
            let (page, [u0, v0, u1, v1]) = sprite(&format!("moon/{phase}"))?;
            // The moon's quad is drawn turned over from the sun's.
            moons.push(shape(
                plane_quad([[u1, v1], [u0, v1], [u0, v0], [u1, v0]]),
                page,
            )?);
        }
        let textured_tinted = texenv::TexEnv::new()
            .src(
                texenv::Mode::BOTH,
                texenv::Source::Texture0,
                Some(texenv::Source::Constant),
                None,
            )
            .func(texenv::Mode::BOTH, texenv::CombineFunc::Modulate);
        let tinted = texenv::TexEnv::new()
            .src(
                texenv::Mode::BOTH,
                texenv::Source::PrimaryColor,
                Some(texenv::Source::Constant),
                None,
            )
            .func(texenv::Mode::BOTH, texenv::CombineFunc::Modulate);
        let fog_colour = texenv::TexEnv::new()
            .src(texenv::Mode::BOTH, texenv::Source::Constant, None, None)
            .func(texenv::Mode::BOTH, texenv::CombineFunc::Replace);
        // Interpolate: the stage's own constant (the sky) by the vertex's grey, over what is
        // before it (the fog colour) by one minus that.
        let fade_to_sky = texenv::TexEnv::new()
            .src(
                texenv::Mode::RGB,
                texenv::Source::Constant,
                Some(texenv::Source::Previous),
                Some(texenv::Source::PrimaryColor),
            )
            .op_rgb(
                texenv::RGBOp::SrcColor,
                Some(texenv::RGBOp::SrcColor),
                Some(texenv::RGBOp::SrcColor),
            )
            .func(texenv::Mode::RGB, texenv::CombineFunc::Interpolate)
            .src(texenv::Mode::ALPHA, texenv::Source::Previous, None, None)
            .func(texenv::Mode::ALPHA, texenv::CombineFunc::Replace);
        let flat = texenv::TexEnv::new()
            .src(texenv::Mode::BOTH, texenv::Source::Constant, None, None)
            .func(texenv::Mode::BOTH, texenv::CombineFunc::Replace);
        Ok(SkyDraw {
            disc: shape(disc(DISC_HEIGHT, sky_end), 0)?,
            dark_disc: shape(disc(DARK_DISC_HEIGHT, sky_end), 0)?,
            sunrise: shape(sunrise_fan(), 0)?,
            stars: shape(star_quads(), 0)?,
            sun,
            moons,
            atlas,
            fog_colour,
            fade_to_sky,
            tinted,
            textured_tinted,
            flat,
        })
    }

    /// The sky for one eye: `view` is the camera's turn (no position), `eye` the projection. Draws
    /// into the frame with no depth and no fog, in the game's order. The caller restores the world's
    /// state after.
    pub fn draw<'f>(
        &'f self,
        frame: &mut citro3d::render::Frame<'f>,
        transform: citro3d::uniform::Index,
        eye: &Matrix4,
        turn: impl Fn(&mut Matrix4),
        sky: &Celestial,
        fog_colour: [f32; 3],
        below_horizon: bool,
    ) {
        use texenv::Source;
        let _ = Source::Constant;
        frame.set_cull_face(CullMode::None);
        let matrix = |model: &dyn Fn(&mut Matrix4)| {
            let mut m = Matrix4::identity();
            model(&mut m);
            turn(&mut m);
            eye * m
        };
        // SAFETY (all of the state calls here): plain state calls within the frame.
        let blend = |src: u8, dst: u8| unsafe {
            citro3d_sys::C3D_AlphaTest(false, ctru_sys::GPU_GREATER, 0);
            citro3d_sys::C3D_AlphaBlend(
                ctru_sys::GPU_BLEND_ADD,
                ctru_sys::GPU_BLEND_ADD,
                src,
                dst,
                ctru_sys::GPU_ONE,
                ctru_sys::GPU_ZERO,
            );
        };
        let [fr, fg, fb] = fog_colour;
        let [sr, sg, sb] = sky.sky_colour;

        // The disc: opaque, the sky's colour fading to the fog's.
        blend(ctru_sys::GPU_ONE, ctru_sys::GPU_ZERO);
        let fade = |toward: [f32; 3]| {
            [
                self.fog_colour.clone().color(constant(fr, fg, fb, 1.0)),
                self.fade_to_sky
                    .clone()
                    .color(constant(toward[0], toward[1], toward[2], 1.0)),
            ]
        };
        frame.set_texenvs(&fade([sr, sg, sb]));
        frame.bind_vertex_uniform(transform, matrix(&|_| {}));
        frame
            .draw_arrays(buffer::Primitive::Triangles, &self.disc.info, None)
            .unwrap();

        // The glow at sunrise and sunset, over the disc.
        let alpha = ((sky.sunrise as u32) >> 24) as f32 / 255.0;
        if alpha > 0.001 {
            let rgb = [16, 8, 0].map(|s| ((sky.sunrise as u32) >> s & 0xFF) as f32 / 255.0);
            blend(ctru_sys::GPU_SRC_ALPHA, ctru_sys::GPU_ONE_MINUS_SRC_ALPHA);
            frame.set_texenvs(&[self
                .tinted
                .clone()
                .color(constant(rgb[0], rgb[1], rgb[2], alpha))]);
            // The fan is turned to lie along the sun's path, flat to the glow's strength in z.
            let flip = if sky.sun_angle.sin() < 0.0 {
                180.0_f32
            } else {
                0.0
            };
            frame.bind_vertex_uniform(
                transform,
                matrix(&|m| {
                    m.scale(1.0, 1.0, alpha);
                    m.rotate_z((flip + 90.0).to_radians());
                    m.rotate_x(90.0_f32.to_radians());
                }),
            );
            frame
                .draw_arrays(buffer::Primitive::Triangles, &self.sunrise.info, None)
                .unwrap();
        }

        // The sun, the moon and the stars, added to what is behind. Each turns about the world's
        // axis by its angle after the sky's quarter turn.
        blend(ctru_sys::GPU_SRC_ALPHA, ctru_sys::GPU_ONE);
        let celestial = |angle: f32, size: f32| {
            move |m: &mut Matrix4| {
                m.scale(size, 1.0, size);
                m.translate(0.0, SUN_HEIGHT, 0.0);
                m.rotate_x(angle);
                m.rotate_y(-std::f32::consts::FRAC_PI_2);
            }
        };
        let rain = 1.0; // no weather yet
        frame.set_texenvs(&[self
            .textured_tinted
            .clone()
            .color(constant(1.0, 1.0, 1.0, rain))]);
        frame.bind_texture(texture_unit(), &self.atlas.pages[self.sun.page]);
        frame.bind_vertex_uniform(transform, matrix(&celestial(sky.sun_angle, SUN_SIZE)));
        frame
            .draw_arrays(buffer::Primitive::Triangles, &self.sun.info, None)
            .unwrap();

        let phase = MOON_PHASES
            .iter()
            .position(|p| *p == sky.moon_phase.trim_start_matches("minecraft:"))
            .unwrap_or(0);
        let moon = &self.moons[phase];
        frame.bind_texture(texture_unit(), &self.atlas.pages[moon.page]);
        frame.bind_vertex_uniform(transform, matrix(&celestial(sky.moon_angle, MOON_SIZE)));
        frame
            .draw_arrays(buffer::Primitive::Triangles, &moon.info, None)
            .unwrap();

        if sky.star_brightness > 0.0 {
            let b = sky.star_brightness * rain;
            frame.set_texenvs(&[self.flat.clone().color(constant(b, b, b, b))]);
            frame.bind_vertex_uniform(
                transform,
                matrix(&|m| {
                    m.rotate_x(sky.star_angle);
                    m.rotate_y(-std::f32::consts::FRAC_PI_2);
                }),
            );
            frame
                .draw_arrays(buffer::Primitive::Triangles, &self.stars.info, None)
                .unwrap();
        }

        // Under the horizon, a dark disc below: black fading to the fog.
        if below_horizon {
            blend(ctru_sys::GPU_ONE, ctru_sys::GPU_ZERO);
            frame.set_texenvs(&fade([0.0, 0.0, 0.0]));
            frame.bind_vertex_uniform(transform, matrix(&|_| {}));
            frame
                .draw_arrays(buffer::Primitive::Triangles, &self.dark_disc.info, None)
                .unwrap();
        }
    }
}

fn texture_unit() -> citro3d::texture::Index {
    citro3d::texture::Index::Texture0
}
