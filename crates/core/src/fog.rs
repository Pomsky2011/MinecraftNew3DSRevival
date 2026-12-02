//! Fog (DESIGN.md §13, 2026-12-02): the colour the distance fades into and how far away it starts
//! and ends, as the game's fog renderer sets them from the sky attributes and what the camera is
//! in. The game's shader fades by the larger of two straight-line fades, one by distance from the
//! eye (the environment: haze, water, lava) and one by distance across the ground (the render
//! distance). The PICA200's fog unit fades by depth only, so [`Fog::amount`] is the larger of the
//! two as a function of depth (PARITY.md).

use crate::block::FluidKind;
use crate::mth;
use crate::sky::{Blend, Environment, Value, srgb_lerp};

/// Lava's fog colour, whatever the biome.
const LAVA_COLOUR: i32 = -6743808;

/// How far down the void begins to darken the fog, from `min_y` (the game's default level data).
pub const VOID_DARKNESS_RANGE: f32 = 32.0;

/// What the fog depends on besides the time of day and the biomes round the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogView {
    /// The render distance in chunks (the game's option, 2 to 32).
    pub render_distance: i32,
    pub camera_y: f64,
    /// The x of the unit vector the camera looks along (the sunrise glow tints the fog toward it).
    pub forward_x: f32,
    /// What the camera is in.
    pub fluid: Option<FluidKind>,
    /// 0 to 1, how well the player sees underwater (`LocalPlayer.getWaterVision`).
    pub water_vision: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// Red, green and blue, 0 to 1.
    pub colour: [f32; 3],
    pub environmental_start: f32,
    pub environmental_end: f32,
    pub render_start: f32,
    pub render_end: f32,
    pub sky_end: f32,
    pub cloud_end: f32,
}

fn channels(argb: i32) -> [f32; 3] {
    let c = |shift: u32| ((argb as u32) >> shift & 0xFF) as f32 / 255.0;
    [c(16), c(8), c(0)]
}

fn float(value: Option<Value>) -> f32 {
    match value {
        Some(Value::Float(f)) => f,
        other => panic!("not a float attribute: {other:?}"),
    }
}

fn colour(value: Option<Value>) -> i32 {
    match value {
        Some(Value::Colour(c)) => c,
        other => panic!("not a colour attribute: {other:?}"),
    }
}

/// `LocalPlayer.getWaterVision`, from how many ticks the eyes have been under (0 to 600).
pub fn water_vision(ticks_under: i32, eye_in_water: bool) -> f32 {
    if !eye_in_water {
        return 0.0;
    }
    if ticks_under >= 600 {
        return 1.0;
    }
    let ramp = mth::clamp(ticks_under as f32 / 100.0, 0.0, 1.0);
    let slow = if ticks_under < 100 {
        0.0
    } else {
        mth::clamp((ticks_under as f32 - 100.0) / 500.0, 0.0, 1.0)
    };
    ramp * 0.6 + slow * 0.39999998
}

/// Steps how long the eyes have been under water by a tick (`LocalPlayer.aiStep`): up a tick at a
/// time (ten for a spectator) while under, down ten while not.
pub fn step_water_vision(ticks_under: i32, eye_in_water: bool, spectator: bool) -> i32 {
    if eye_in_water {
        (ticks_under + if spectator { 10 } else { 1 }).clamp(0, 600)
    } else {
        (ticks_under - 10).clamp(0, 600)
    }
}

impl Fog {
    pub fn compute(environment: &Environment, day_time: i64, blend: &Blend, view: &FogView) -> Fog {
        let get = |attribute: &str| environment.value(attribute, day_time, Some(blend));
        let render_blocks = (view.render_distance * 16) as f32;

        // The colour the fog starts from, by what the camera is in.
        let base = match view.fluid {
            Some(FluidKind::Lava) => LAVA_COLOUR,
            Some(FluidKind::Water) => colour(get("minecraft:visual/water_fog_color")),
            None => {
                let mut fog = colour(get("minecraft:visual/fog_color"));
                if view.render_distance >= 4 {
                    // Toward the sun's side of the sky, the sunrise or sunset glow reaches the fog.
                    let sun = float(get("minecraft:visual/sun_angle"))
                        * (std::f64::consts::PI / 180.0) as f32;
                    let side = if mth::sin(f64::from(sun)) > 0.0 {
                        -1.0
                    } else {
                        1.0
                    };
                    let facing = view.forward_x * side;
                    if facing > 0.0 {
                        let glow = colour(get("minecraft:visual/sunrise_sunset_color"));
                        let alpha = ((glow as u32) >> 24) as f32 / 255.0;
                        if alpha > 0.0 {
                            fog = srgb_lerp(facing * alpha, fog, glow | (0xFF << 24));
                        }
                    }
                }
                let sky = colour(get("minecraft:visual/sky_color"));
                let reach = (float(get("minecraft:visual/sky_fog_end_distance")) / 16.0)
                    .min(view.render_distance as f32);
                let blend_to_sky = mth::clamped_lerp(reach / 32.0, 0.25, 1.0);
                let blend_to_sky = 1.0 - mth::pow(f64::from(blend_to_sky), 0.25) as f32;
                srgb_lerp(blend_to_sky, fog, sky)
            }
        };
        let mut c = channels(base);

        // Below the world the void darkens it.
        let onset = VOID_DARKNESS_RANGE;
        let min_y = environment.dimension.min_y as f32;
        let dark = mth::clamp((onset + min_y - view.camera_y as f32) / onset, 0.0, 1.0);
        if dark > 0.0 && view.fluid != Some(FluidKind::Lava) {
            let scale = (1.0 - dark) * (1.0 - dark);
            c = c.map(|v| v * scale);
        }
        // Underwater, the colour brightens as the eyes adjust.
        let vision = if view.fluid == Some(FluidKind::Water) {
            view.water_vision
        } else {
            0.0
        };
        if c.iter().all(|&v| v != 0.0) {
            let scale = 1.0 / c[0].max(c[1]).max(c[2]);
            c = c.map(|v| mth::lerp(vision, v, v * scale));
        }

        let (environmental_start, environmental_end, sky_end, cloud_end) = match view.fluid {
            Some(FluidKind::Lava) => (0.25, 1.0, 1.0, 1.0),
            Some(FluidKind::Water) => {
                let end = float(get("minecraft:visual/water_fog_end_distance"))
                    * mth::java_max(0.25, view.water_vision);
                (
                    float(get("minecraft:visual/water_fog_start_distance")),
                    end,
                    end,
                    end,
                )
            }
            None => (
                float(get("minecraft:visual/fog_start_distance")),
                float(get("minecraft:visual/fog_end_distance")),
                mth::java_min(
                    render_blocks,
                    float(get("minecraft:visual/sky_fog_end_distance")),
                ),
                float(get("minecraft:visual/cloud_fog_end_distance")),
            ),
        };
        Fog {
            colour: c,
            environmental_start,
            environmental_end,
            render_start: render_blocks - mth::clamp(render_blocks / 10.0, 4.0, 64.0),
            render_end: render_blocks,
            sky_end,
            cloud_end,
        }
    }

    /// How much of the fog colour a thing `depth` blocks in front of the camera takes: 0 clear, 1
    /// all fog.
    pub fn amount(&self, depth: f32) -> f32 {
        let fade = |start: f32, end: f32| {
            if depth <= start {
                0.0
            } else if depth >= end {
                1.0
            } else {
                (depth - start) / (end - start)
            }
        };
        fade(self.environmental_start, self.environmental_end)
            .max(fade(self.render_start, self.render_end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::{Dimension, Entry, Modifier, SkyData};

    fn overworld() -> (SkyData, Dimension) {
        let colour = |c: u32| Entry {
            modifier: Modifier::Override,
            argument: Value::Colour(c as i32),
        };
        let dimension = Dimension {
            name: "minecraft:overworld".into(),
            ambient_light: 0.0,
            min_y: -64,
            attributes: vec![
                ("minecraft:visual/fog_color".into(), colour(0xFFC0D8FF)),
                ("minecraft:visual/sky_color".into(), colour(0xFF78A7FF)),
            ],
            timelines: vec![],
        };
        (SkyData::default(), dimension)
    }

    fn view() -> FogView {
        FogView {
            render_distance: 12,
            camera_y: 70.0,
            forward_x: 0.0,
            fluid: None,
            water_vision: 0.0,
        }
    }

    #[test]
    fn the_render_distance_fog_ends_at_the_edge_and_starts_a_tenth_before() {
        let (data, dimension) = overworld();
        let fog = Fog::compute(
            &Environment {
                data: &data,
                dimension: &dimension,
            },
            0,
            &Blend::default(),
            &view(),
        );
        assert_eq!((fog.render_start, fog.render_end), (192.0 - 19.2, 192.0));
        // Short of it only the haze of the environment's own fade (0 to 1024 here) shows.
        assert!((fog.amount(100.0) - 100.0 / 1024.0).abs() < 1e-6);
        assert_eq!(fog.amount(192.0), 1.0);
        assert!((fog.amount(182.4) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn lava_is_thick_and_water_has_its_own_reach() {
        let (data, dimension) = overworld();
        let environment = Environment {
            data: &data,
            dimension: &dimension,
        };
        let lava = Fog::compute(
            &environment,
            0,
            &Blend::default(),
            &FogView {
                fluid: Some(FluidKind::Lava),
                ..view()
            },
        );
        assert_eq!(
            (lava.environmental_start, lava.environmental_end),
            (0.25, 1.0)
        );
        assert_eq!(lava.amount(2.0), 1.0);
        let water = Fog::compute(
            &environment,
            0,
            &Blend::default(),
            &FogView {
                fluid: Some(FluidKind::Water),
                ..view()
            },
        );
        // The default reach of 96, scaled by how well the eyes see (a quarter at the start).
        assert_eq!(water.environmental_end, 24.0);
    }

    #[test]
    fn the_fog_colour_sits_between_the_fog_and_the_sky() {
        let (data, dimension) = overworld();
        let fog = Fog::compute(
            &Environment {
                data: &data,
                dimension: &dimension,
            },
            0,
            &Blend::default(),
            &view(),
        );
        // Red falls from the fog's 0xC0 toward the sky's 0x78, blue stays at 0xFF.
        assert!(fog.colour[0] < 192.0 / 255.0 && fog.colour[0] > 120.0 / 255.0);
        assert_eq!(fog.colour[2], 1.0);
    }

    #[test]
    fn below_the_world_the_fog_goes_dark() {
        // Halfway down the 32 blocks of darkening: a quarter of the colour.
        let (data, dimension) = overworld();
        let environment = Environment {
            data: &data,
            dimension: &dimension,
        };
        let sunk = Fog::compute(
            &environment,
            0,
            &Blend::default(),
            &FogView {
                camera_y: -48.0,
                ..view()
            },
        );
        let above = Fog::compute(&environment, 0, &Blend::default(), &view());
        assert!((sunk.colour[0] / above.colour[0] - 0.25).abs() < 1e-3);
    }

    #[test]
    fn water_vision_ramps_to_one_in_600_ticks() {
        assert_eq!(water_vision(0, true), 0.0);
        assert!((water_vision(100, true) - 0.6).abs() < 1e-6);
        assert_eq!(water_vision(600, true), 1.0);
        assert_eq!(water_vision(300, false), 0.0);
        assert_eq!(step_water_vision(599, true, false), 600);
        assert_eq!(step_water_vision(5, false, false), 0);
        assert_eq!(step_water_vision(595, true, true), 600);
    }
}
