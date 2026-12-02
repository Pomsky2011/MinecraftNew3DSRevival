//! The light table (DESIGN.md §13, 2026-12-02): how bright a face looks for its sky light and block
//! light, 16 by 16 levels, as the game's light texture makes it. Sky light is only ever 0 to 15 in
//! the world; what the time of day changes is how much of it shows and in what colour (the
//! timeline's sky light factor and colour), so the light table is rebuilt as the day goes and the
//! faces keep their two numbers. The formula is the game's lightmap shader's; it runs on the GPU
//! there, so unlike the sky's data it isn't compared bit for bit.

use crate::random::JavaRandom;

/// Everything the table depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightmapInputs {
    /// The dimension's `ambient_light`: how far the table goes to `ambient_colour` instead of
    /// the warm block light.
    pub ambient: f32,
    /// The sky light factor attribute (1 by day, 0.24 at night in the Overworld).
    pub sky_factor: f32,
    /// How strongly block light shows: 1.5 plus the torches' flicker.
    pub block_factor: f32,
    /// The sky light colour attribute, as 0 to 1 channels.
    pub sky_colour: [f32; 3],
    pub ambient_colour: [f32; 3],
    /// Night vision's scale, 0 to 1.
    pub night_vision: f32,
    /// The darkness effect's dip, 0 to 1.
    pub darkness: f32,
    /// How much a boss or the wither darkens the world, 0 to 1.
    pub darken_world: f32,
    /// The brightness option raised by `gamma` (0 to 1, the game's default 0.5), less the
    /// darkness effect.
    pub brightness: f32,
}

impl Default for LightmapInputs {
    /// An Overworld day, the game's default brightness.
    fn default() -> LightmapInputs {
        LightmapInputs {
            ambient: 0.0,
            sky_factor: 1.0,
            block_factor: 1.5,
            sky_colour: [1.0; 3],
            ambient_colour: [1.0; 3],
            night_vision: 0.0,
            darkness: 0.0,
            darken_world: 0.0,
            brightness: 0.5,
        }
    }
}

/// A light level's brightness: a curve from 0 up to 1, steep when dim.
fn level_brightness(level: f32) -> f32 {
    level / (4.0 - 3.0 * level)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// The colour of a face lit `sky` and `block` (each 0 to 15), 0 to 1 channels.
pub fn light_colour(inputs: &LightmapInputs, sky: u8, block: u8) -> [f32; 3] {
    let block_brightness = level_brightness(f32::from(block) / 15.0) * inputs.block_factor;
    let sky_brightness = level_brightness(f32::from(sky) / 15.0) * inputs.sky_factor;
    // The warm light of a torch: red first, blue only when strong.
    let mut c = [
        block_brightness,
        block_brightness * ((block_brightness * 0.6 + 0.4) * 0.6 + 0.4),
        block_brightness * (block_brightness * block_brightness * 0.6 + 0.4),
    ];
    for i in 0..3 {
        c[i] = mix(c[i], inputs.ambient_colour[i], inputs.ambient);
        c[i] += inputs.sky_colour[i] * sky_brightness;
        c[i] = mix(c[i], 0.75, 0.04);
    }
    if inputs.ambient == 0.0 {
        let darkened = [c[0] * 0.7, c[1] * 0.6, c[2] * 0.6];
        for i in 0..3 {
            c[i] = mix(c[i], darkened[i], inputs.darken_world);
        }
    }
    let brightest = c[0].max(c[1]).max(c[2]);
    if inputs.night_vision > 0.0 && brightest < 1.0 {
        for v in &mut c {
            *v = mix(*v, *v / brightest, inputs.night_vision);
        }
    }
    if inputs.ambient == 0.0 {
        for v in &mut c {
            *v -= inputs.darkness;
        }
    }
    for v in &mut c {
        *v = v.clamp(0.0, 1.0);
    }
    // The brightness option lifts the dim end: the brightest channel's distance from 1, to the fourth.
    let top = c[0].max(c[1]).max(c[2]);
    if top > 0.0 {
        let gap = 1.0 - top;
        let lifted = 1.0 - gap * gap * gap * gap;
        for v in &mut c {
            *v = mix(*v, *v * (lifted / top), inputs.brightness);
        }
    }
    for v in &mut c {
        *v = mix(*v, 0.75, 0.04);
    }
    c
}

/// The whole table, indexed `[sky][block]`, as bytes.
pub fn light_table(inputs: &LightmapInputs) -> [[[u8; 3]; 16]; 16] {
    let mut table = [[[0; 3]; 16]; 16];
    for (sky, row) in table.iter_mut().enumerate() {
        for (block, cell) in row.iter_mut().enumerate() {
            let c = light_colour(inputs, sky as u8, block as u8);
            *cell = c.map(|v| (v * 255.0 + 0.5) as u8);
        }
    }
    table
}

/// Torch light's red flicker: a random walk the game steps every tick (`LightTexture.tick`).
pub struct Flicker {
    random: JavaRandom,
    value: f32,
}

impl Flicker {
    pub fn new(seed: i64) -> Flicker {
        Flicker {
            random: JavaRandom::new(seed),
            value: 0.0,
        }
    }

    pub fn tick(&mut self) {
        let r = &mut self.random;
        let step = (r.next_float() - r.next_float()) * r.next_float() * r.next_float() * 0.1;
        self.value = (self.value + step) * 0.9;
    }

    /// The block factor to use: 1.5 and the flicker.
    pub fn block_factor(&self) -> f32 {
        self.value + 1.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn night() -> LightmapInputs {
        LightmapInputs {
            sky_factor: 0.24,
            sky_colour: [0.48, 0.48, 1.0],
            ..LightmapInputs::default()
        }
    }

    #[test]
    fn full_sky_by_day_is_close_to_white() {
        let c = light_table(&LightmapInputs::default())[15][0];
        assert!(c.iter().all(|&v| v >= 250), "{c:?}");
    }

    #[test]
    fn the_dark_corner_is_dark_but_not_black() {
        let c = light_table(&LightmapInputs::default())[0][0];
        assert!(c.iter().all(|&v| (1..40).contains(&v)), "{c:?}");
    }

    #[test]
    fn night_dims_the_sky_and_tints_it_blue() {
        let day = light_table(&LightmapInputs::default())[15][0];
        let dark = light_table(&night())[15][0];
        assert!(
            dark.iter().zip(day).all(|(d, y)| *d < y),
            "{dark:?} {day:?}"
        );
        assert!(dark[2] > dark[0], "{dark:?}");
    }

    #[test]
    fn a_torch_is_as_bright_at_night_as_by_day() {
        let day = light_table(&LightmapInputs::default())[0][15];
        let dark = light_table(&night())[0][15];
        assert_eq!(day, dark);
    }

    #[test]
    fn brighter_levels_are_never_darker() {
        let table = light_table(&night());
        for sky in 0..15 {
            for block in 0..15 {
                for channel in 0..3 {
                    assert!(table[sky + 1][block][channel] >= table[sky][block][channel]);
                    assert!(table[sky][block + 1][channel] >= table[sky][block][channel]);
                }
            }
        }
    }

    #[test]
    fn the_flicker_stays_small() {
        let mut f = Flicker::new(7);
        for _ in 0..10_000 {
            f.tick();
            assert!(
                (1.0..2.0).contains(&f.block_factor()),
                "{}",
                f.block_factor()
            );
        }
    }
}
