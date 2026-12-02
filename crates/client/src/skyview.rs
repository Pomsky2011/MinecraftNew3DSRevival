//! The sky and light the world is drawn in (DESIGN.md §13, 2026-12-02): the world time, the light
//! table the faces read (a 16 by 16 texture rebuilt as the day goes), and the PICA200's fog set from
//! the game's fog rules. `lcer-core` works the numbers out; this holds them and puts them on the
//! GPU.

use citro3d::texture::{ColorFormat, Face, Filter, Mode, Texture, TextureParameters, Wrap};
use lcer_assets::pica::texel_index;
use lcer_core::biome::BiomeTable;
use lcer_core::block::{BlockTable, FluidKind};
use lcer_core::fog::{self, Fog, FogView};
use lcer_core::lightmap::{Flicker, LightmapInputs, light_table};
use lcer_core::physics::Blocks;
use lcer_core::sky::{Blend, Environment, SkyData, Value};
use lcer_core::time::{self, WorldTime};

use crate::data;
use crate::world::ChunkBlocks;

/// The only dimension there is for now.
const DIMENSION: &str = "minecraft:overworld";

/// The day times the debug dial steps through: sunrise, noon, sunset, midnight.
pub const PRESETS: [i64; 4] = [0, time::NOON, 12500, time::MIDNIGHT];

/// Day-time ticks that pass in a game tick while the debug dial is held: 60 times as fast.
const FAST: i64 = 60;

/// The world projection's planes, which the fog table is laid out over (`main.rs`'s `world_eyes`).
pub const NEAR: f32 = 0.1;
pub const FAR: f32 = 200.0;

/// What the sky is drawn from this frame (the game's sky render state).
#[derive(Clone, Debug)]
pub struct Celestial {
    pub sky_colour: [f32; 3],
    /// The sun's, moon's and stars' turns about the world, in radians.
    pub sun_angle: f32,
    pub moon_angle: f32,
    pub star_angle: f32,
    pub star_brightness: f32,
    /// The sunrise and sunset glow, as ARGB (clear when it isn't dawn or dusk).
    pub sunrise: i32,
    pub moon_phase: String,
    /// The clouds' colour (ARGB, alpha and all) and the height of their underside.
    pub cloud_colour: i32,
    pub cloud_height: f32,
}

pub struct SkyView {
    data: SkyData,
    /// For each of the biome table's biomes, its place among the sky's biomes with attributes.
    biome_map: Vec<Option<usize>>,
    pub time: WorldTime,
    flicker: Flicker,
    brightness: f32,
    /// How many ticks the eyes have been under water, for how clearly they see there.
    water_ticks: i32,
    lightmap: Texture,
    last_light: Option<LightmapInputs>,
    /// The fog the last `prepare` set, for the readout.
    pub fog: Option<Fog>,
    /// The sky the last `prepare` worked out.
    pub celestial: Option<Celestial>,
    lut: Box<citro3d_sys::C3D_FogLut>,
    /// The debug dial's step.
    preset: usize,
    /// Don't rewrite the light table (a way to tell if rewriting it is what glitches).
    pub freeze_light: bool,
}

impl SkyView {
    pub fn new(biomes: &BiomeTable, brightness: f32) -> Result<SkyView, String> {
        let path = format!("{}sky.bin", data::root());
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let data = SkyData::from_bytes(&bytes).map_err(|e| format!("sky.bin: {e}"))?;
        let biome_map = (0..biomes.len())
            .map(|i| data.biome_index(&biomes.get(lcer_core::biome::BiomeId(i as u16)).name))
            .collect();
        let mut lightmap = Texture::new(TextureParameters {
            width: 16,
            height: 16,
            max_level: 0,
            format: ColorFormat::Rgba8,
            mode: Mode::Tex2D,
            on_vram: false,
        })
        .map_err(|e| format!("light table: {e:?}"))?;
        // Each face reads the middle of one texel: no blending between levels.
        lightmap.set_filter(Filter::Nearest, Filter::Nearest);
        lightmap.set_wrap(Wrap::ClampToEdge, Wrap::ClampToEdge);
        // SAFETY: a plain value type, which the fog functions fill before it is read.
        let lut = Box::new(unsafe { std::mem::zeroed::<citro3d_sys::C3D_FogLut>() });
        Ok(SkyView {
            data,
            biome_map,
            time: WorldTime::new(0),
            flicker: Flicker::new(0x4C43_4552),
            brightness,
            water_ticks: 0,
            lightmap,
            last_light: None,
            fog: None,
            celestial: None,
            lut,
            preset: 0,
            freeze_light: false,
        })
    }

    /// How far the sky's own fade to the fog reaches, from the attribute, not from the render
    /// distance (which is only the few chunks that are loaded): the dome stays the sky's colour
    /// until near the horizon, as it does at the game's usual render distances.
    pub fn sky_fog_end(&self) -> f32 {
        match self.environment().value(
            "minecraft:visual/sky_fog_end_distance",
            self.time.day_time,
            None,
        ) {
            Some(Value::Float(f)) => f,
            other => panic!("sky_fog_end_distance: {other:?}"),
        }
    }

    pub fn lightmap(&self) -> &Texture {
        &self.lightmap
    }

    /// Steps the debug dial to the next time of day.
    pub fn next_preset(&mut self) {
        self.preset = (self.preset + 1) % PRESETS.len();
        let day = self.time.days();
        self.time.day_time = day * time::DAY_TICKS + PRESETS[self.preset];
    }

    /// One game tick: the clock (60 times as fast while `fast`), the torch flicker, and how long
    /// the eyes have been under.
    pub fn tick(&mut self, fast: bool, eye_in_water: bool) {
        self.time.tick(true);
        if fast {
            self.time.day_time += FAST - 1;
        }
        self.flicker.tick();
        self.water_ticks = fog::step_water_vision(self.water_ticks, eye_in_water, false);
    }

    fn environment(&self) -> Environment<'_> {
        Environment {
            data: &self.data,
            dimension: self
                .data
                .dimension(DIMENSION)
                .expect("sky.bin has the Overworld"),
        }
    }

    /// The fog colour as 0xRRGGBBAA, for the clear.
    pub fn clear_colour(&self) -> u32 {
        let c = self.fog.map_or([0.5, 0.7, 1.0], |f| f.colour);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        byte(c[0]) << 24 | byte(c[1]) << 16 | byte(c[2]) << 8 | 0xFF
    }

    /// Works out what this frame is drawn in: the light table (uploaded if the day or the flicker
    /// changed it) and the fog and its depth table. Not within a frame: the upload is a copy.
    pub fn prepare(&mut self, camera: &Camera, blocks: &BlockTable) {
        let day_time = self.time.day_time;
        let environment = self.environment();
        // The biomes round the eye, blended as the game blends them.
        let blend = Blend::around(camera.eye, |x, y, z| {
            let biome = camera.chunks.biome_at_quart(x, y, z);
            self.biome_map.get(usize::from(biome.0)).copied().flatten()
        });
        let fluid = camera_fluid(camera, blocks);
        let view = FogView {
            render_distance: camera.render_distance,
            camera_y: camera.eye[1],
            forward_x: camera.forward[0],
            fluid,
            water_vision: fog::water_vision(self.water_ticks, camera.eye_in_water),
        };
        let fog = Fog::compute(&environment, day_time, &blend, &view);

        // The light table, from the same attributes at the eye.
        let float = |name: &str| match environment.value(name, day_time, Some(&blend)) {
            Some(Value::Float(f)) => f,
            other => panic!("{name}: {other:?}"),
        };
        let sky_colour =
            match environment.value("minecraft:visual/sky_light_color", day_time, Some(&blend)) {
                Some(Value::Colour(c)) => c,
                other => panic!("sky_light_color: {other:?}"),
            };
        let inputs = LightmapInputs {
            ambient: environment.dimension.ambient_light,
            sky_factor: float("minecraft:visual/sky_light_factor"),
            block_factor: self.flicker.block_factor(),
            sky_colour: [16, 8, 0]
                .map(|shift| ((sky_colour as u32) >> shift & 0xFF) as f32 / 255.0),
            brightness: self.brightness,
            ..LightmapInputs::default()
        };
        let colour = |name: &str| match environment.value(name, day_time, Some(&blend)) {
            Some(Value::Colour(c)) => c,
            other => panic!("{name}: {other:?}"),
        };
        let degrees = (std::f64::consts::PI / 180.0) as f32;
        let sky = colour("minecraft:visual/sky_color");
        let celestial = Celestial {
            sky_colour: [16, 8, 0].map(|shift| ((sky as u32) >> shift & 0xFF) as f32 / 255.0),
            sun_angle: float("minecraft:visual/sun_angle") * degrees,
            moon_angle: float("minecraft:visual/moon_angle") * degrees,
            star_angle: float("minecraft:visual/star_angle") * degrees,
            star_brightness: float("minecraft:visual/star_brightness"),
            sunrise: colour("minecraft:visual/sunrise_sunset_color"),
            moon_phase: match environment.value("minecraft:visual/moon_phase", day_time, None) {
                Some(Value::Name(n)) => n,
                other => panic!("moon_phase: {other:?}"),
            },
            cloud_colour: colour("minecraft:visual/cloud_color"),
            cloud_height: float("minecraft:visual/cloud_height"),
        };
        if !self.freeze_light && self.last_light != Some(inputs) {
            self.last_light = Some(inputs);
            self.upload_lightmap(&inputs);
        }
        self.celestial = Some(celestial);
        self.fog = Some(fog);
        self.fill_lut(&fog);
    }

    fn upload_lightmap(&mut self, inputs: &LightmapInputs) {
        let table = light_table(inputs);
        // Tiled as the GPU reads it, four bytes a texel (alpha, blue, green, red). The row of a sky
        // level counts down from the top, so the coordinate (level + 1/2) / 16 finds it.
        let mut bytes = [0u8; 16 * 16 * 4];
        for (sky, row) in table.iter().enumerate() {
            for (block, [r, g, b]) in row.iter().enumerate() {
                let at = texel_index(16, block as u32, 15 - sky as u32) * 4;
                bytes[at..at + 4].copy_from_slice(&[255, *b, *g, *r]);
            }
        }
        if let Err(e) = self
            .lightmap
            .load_image_at_mipmap_level(&bytes, Face::default(), 0)
        {
            println!("light table: {e:?}");
        }
    }

    /// The fog's depth table: 129 steps of the depth buffer, each how much of the scene shows
    /// through (1 minus the fog), over the projection's near and far planes, with the differences
    /// between steps, as `FogLut_FromArray` takes them.
    fn fill_lut(&mut self, fog: &Fog) {
        let mut values = [0.0f32; 129];
        for (i, v) in values.iter_mut().enumerate() {
            let depth = i as f32 / 128.0;
            // `FogLut_CalcZ`: the eye distance a depth-buffer fraction stands for.
            let distance = FAR * NEAR / (depth * (FAR - NEAR) + NEAR);
            *v = 1.0 - fog.amount(distance);
        }
        let mut table = [0.0f32; 256];
        for i in 0..128 {
            table[i] = values[i];
            table[i + 128] = values[i + 1] - values[i];
        }
        // SAFETY: `table` is the 256 floats the function reads, and `lut` is ours.
        unsafe { citro3d_sys::FogLut_FromArray(&mut *self.lut, table.as_ptr()) };
    }

    /// Turns the fog on for what is drawn next. Within a frame (state calls only).
    pub fn bind_fog(&self) {
        let [r, g, b] = self.fog.map_or([0.5, 0.7, 1.0], |f| f.colour);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        // SAFETY: plain state calls within a frame; `lut` lives as long as the frame (it is ours).
        unsafe {
            citro3d_sys::C3D_FogGasMode(ctru_sys::GPU_FOG, ctru_sys::GPU_PLAIN_DENSITY, false);
            citro3d_sys::C3D_FogColor(byte(b) << 16 | byte(g) << 8 | byte(r));
            citro3d_sys::C3D_FogLutBind(&*self.lut as *const _ as *mut _);
        }
    }
}

/// Turns the fog off, for what isn't the world.
pub fn unbind_fog() {
    // SAFETY: plain state calls within a frame.
    unsafe {
        citro3d_sys::C3D_FogGasMode(ctru_sys::GPU_NO_FOG, ctru_sys::GPU_PLAIN_DENSITY, false)
    };
}

/// Where the camera is, for what depends on it.
pub struct Camera<'a> {
    /// The eye in world coordinates.
    pub eye: [f64; 3],
    /// The unit vector it looks along.
    pub forward: [f32; 3],
    pub fov_degrees: f32,
    pub eye_in_water: bool,
    /// The render distance the fog is set by, in chunks.
    pub render_distance: i32,
    pub chunks: &'a ChunkBlocks,
}

/// What the camera is in (`Camera.getFluidInCamera`): water if its block's water stands above the
/// eye, else lava if the eye or any of the four corners of the near plane is in it.
fn camera_fluid(camera: &Camera, table: &BlockTable) -> Option<FluidKind> {
    let [x, y, z] = camera.eye;
    let height = |bx: i32, by: i32, bz: i32| -> Option<(FluidKind, f64)> {
        let state = camera.chunks.state(bx, by, bz)?;
        let fluid = table.fluid(state)?;
        let above_same = camera
            .chunks
            .state(bx, by + 1, bz)
            .and_then(|s| table.fluid(s))
            .is_some_and(|f| f.kind == fluid.kind);
        let own = f64::from(fluid.amount) / 9.0;
        Some((fluid.kind, if above_same { 1.0 } else { own }))
    };
    let cell = |c: f64| c.floor() as i32;
    if let Some((FluidKind::Water, h)) = height(cell(x), cell(y), cell(z)) {
        if y < f64::from(cell(y)) + h {
            return Some(FluidKind::Water);
        }
    }
    // The near plane's centre and corners, 0.05 ahead of the eye.
    let [fx, fy, fz] = camera.forward.map(f64::from);
    let half_height = 0.05 * f64::from(camera.fov_degrees).to_radians().tan() / 2.0;
    let half_width = half_height * 400.0 / 240.0;
    // Left and up, from the forward vector (the camera has no roll).
    let flat = (fx * fx + fz * fz).sqrt().max(1e-6);
    let left = [fz / flat, 0.0, -fx / flat];
    let up = [-fx * fy / flat, flat, -fz * fy / flat];
    let mut points = vec![[fx * 0.05, fy * 0.05, fz * 0.05]];
    for (sl, su) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        points.push([
            fx * 0.05 + left[0] * half_width * sl + up[0] * half_height * su,
            fy * 0.05 + left[1] * half_width * sl + up[1] * half_height * su,
            fz * 0.05 + left[2] * half_width * sl + up[2] * half_height * su,
        ]);
    }
    for [dx, dy, dz] in points {
        let (px, py, pz) = (x + dx, y + dy, z + dz);
        if let Some((FluidKind::Lava, h)) = height(cell(px), cell(py), cell(pz)) {
            if py <= f64::from(cell(py)) + h {
                return Some(FluidKind::Lava);
            }
        }
    }
    None
}
