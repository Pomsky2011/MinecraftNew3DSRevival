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
    /// The ramp the fog blends by: texel i has alpha i (texture unit 2).
    fog_ramp: Texture,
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
        let mut fog_ramp = Texture::new(TextureParameters {
            width: 256,
            height: 8,
            max_level: 0,
            format: ColorFormat::Rgba8,
            mode: Mode::Tex2D,
            on_vram: false,
        })
        .map_err(|e| format!("fog ramp: {e:?}"))?;
        let mut ramp = vec![0u8; 256 * 8 * 4];
        for y in 0..8u32 {
            for x in 0..256u32 {
                let at = texel_index(256, x, y) * 4;
                ramp[at..at + 4].copy_from_slice(&[x as u8, 255, 255, 255]);
            }
        }
        fog_ramp
            .load_image_at_mipmap_level(&ramp, Face::default(), 0)
            .map_err(|e| format!("fog ramp: {e:?}"))?;
        crate::data::flush_texture(&fog_ramp);
        // Each fragment's blend is between two texels' alphas, so it slides smoothly.
        fog_ramp.set_filter(Filter::Linear, Filter::Linear);
        fog_ramp.set_wrap(Wrap::ClampToEdge, Wrap::ClampToEdge);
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
            fog_ramp,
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

    /// The music and ambience of the place `at` (world coordinates), which the game reads from the
    /// biome of the cell there, not blended: what it plays, its music volume, its ambient sounds.
    pub fn audio(
        &self,
        at: [f64; 3],
        chunks: &ChunkBlocks,
    ) -> (
        lcer_core::sky::BackgroundMusic,
        f32,
        lcer_core::sky::AmbientSounds,
    ) {
        use lcer_core::sky::Value;
        let environment = self.environment();
        let cell = at.map(|c| (c.floor() as i32) >> 2);
        let biome = self
            .biome_map
            .get(usize::from(
                chunks.biome_at_quart(cell[0], cell[1], cell[2]).0,
            ))
            .copied()
            .flatten();
        let day_time = self.time.day_time;
        let get = |name: &str| environment.value_in(name, day_time, biome);
        let music = match get("minecraft:audio/background_music") {
            Some(Value::Music(m)) => m,
            _ => Default::default(),
        };
        let volume = match get("minecraft:audio/music_volume") {
            Some(Value::Float(v)) => v,
            _ => 1.0,
        };
        let ambient = match get("minecraft:audio/ambient_sounds") {
            Some(Value::Ambient(a)) => a,
            _ => Default::default(),
        };
        (music, volume, ambient)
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
        crate::data::flush_texture(&self.lightmap);
    }

    /// The ramp texture the fog blends by.
    pub fn fog_ramp(&self) -> &Texture {
        &self.fog_ramp
    }

    /// The fog for the vertex shader: where the haze starts and one over how far it takes to thicken,
    /// then the same for the render distance's fade. Nothing at all if `off`.
    pub fn fog_params(&self, off: bool) -> [f32; 4] {
        let Some(fog) = self.fog.filter(|_| !off) else {
            return [1.0e9, 0.0, 1.0e9, 0.0];
        };
        let inverse = |start: f32, end: f32| 1.0 / (end - start).max(1.0e-3);
        [
            fog.environmental_start,
            inverse(fog.environmental_start, fog.environmental_end),
            fog.render_start,
            inverse(fog.render_start, fog.render_end),
        ]
    }

    /// The fog colour as a texture stage's constant, 0xAABBGGRR.
    pub fn fog_constant(&self) -> u32 {
        let [r, g, b] = self.fog.map_or([0.5, 0.7, 1.0], |f| f.colour);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        0xFF00_0000 | byte(b) << 16 | byte(g) << 8 | byte(r)
    }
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
