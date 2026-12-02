//! The sounds of a place (DESIGN.md §13, 2026-12-02): the game's ambient sound handlers. A biome's
//! loop fades in and out as the player crosses into it, its additions play at a chance each tick,
//! the cave "mood" builds up in the dark and plays somewhere near, and under water there is a loop
//! of its own with bubbles and the odd whale call. The caller plays what this asks for; held sounds
//! (the loops and the underwater extras) have slots so it can change their volume and stop them.

use crate::random::JavaRandom;
use crate::sky::AmbientSounds;

/// Slots of held sounds: two for biome loops crossing over, the underwater loop, and its extras.
pub const LOOP_SLOTS: [u8; 2] = [0, 1];
pub const UNDERWATER_LOOP: u8 = 2;
pub const UNDERWATER_EXTRAS: [u8; 2] = [3, 4];

/// What to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A sound played once: where (none: at the listener, as the game's relative sounds).
    Play {
        sound: String,
        at: Option<[f64; 3]>,
    },
    /// Start a held sound in a slot (looping or not) at a volume.
    Hold {
        slot: u8,
        sound: String,
        looping: bool,
        volume: f32,
    },
    Volume {
        slot: u8,
        volume: f32,
    },
    Stop {
        slot: u8,
    },
}

/// What the place round the player is like this tick.
pub struct Here<'a> {
    pub sounds: &'a AmbientSounds,
    /// The player's feet and eyes.
    pub position: [f64; 3],
    pub eye_y: f64,
    /// The eyes are under water.
    pub underwater: bool,
    /// Sky and block light at a block (none outside the loaded world).
    pub sky_light: &'a dyn Fn(i32, i32, i32) -> Option<u8>,
    pub block_light: &'a dyn Fn(i32, i32, i32) -> Option<u8>,
}

/// A biome loop fading in or out (`BiomeAmbientSoundsHandler.LoopSoundInstance`).
#[derive(Clone, Debug)]
struct Loop {
    slot: u8,
    sound: String,
    fade: i32,
    direction: i32,
}

pub struct Ambience {
    random: JavaRandom,
    moodiness: f32,
    previous_loop: Option<String>,
    loops: Vec<Loop>,
    was_underwater: bool,
    /// The underwater loop's fade, if it is playing.
    underwater_fade: Option<i32>,
    extras_delay: i32,
    next_extra: usize,
}

impl Ambience {
    pub fn new(seed: i64) -> Self {
        Self {
            random: JavaRandom::new(seed),
            moodiness: 0.0,
            previous_loop: None,
            loops: Vec::new(),
            was_underwater: false,
            underwater_fade: None,
            extras_delay: 0,
            next_extra: 0,
        }
    }

    /// How close the cave sound is (`getMoodiness`), 0 to 1.
    pub fn moodiness(&self) -> f32 {
        self.moodiness
    }

    pub fn tick(&mut self, here: &Here) -> Vec<Action> {
        let mut out = Vec::new();
        self.underwater(here, &mut out);
        self.biome(here, &mut out);
        out
    }

    /// `LocalPlayer.updateIsUnderwater`, the underwater loop and `UnderwaterAmbientSoundHandler`.
    fn underwater(&mut self, here: &Here, out: &mut Vec<Action>) {
        let play = |sound: &str| Action::Play {
            sound: sound.to_string(),
            at: Some(here.position),
        };
        if here.underwater && !self.was_underwater {
            out.push(play("minecraft:ambient.underwater.enter"));
            if self.underwater_fade.is_none() {
                self.underwater_fade = Some(0);
                out.push(Action::Hold {
                    slot: UNDERWATER_LOOP,
                    sound: "minecraft:ambient.underwater.loop".into(),
                    looping: true,
                    volume: 0.0,
                });
            }
        }
        if !here.underwater && self.was_underwater {
            out.push(play("minecraft:ambient.underwater.exit"));
            // The extras stop as soon as the eyes are out.
            for slot in UNDERWATER_EXTRAS {
                out.push(Action::Stop { slot });
            }
        }
        self.was_underwater = here.underwater;
        if let Some(fade) = &mut self.underwater_fade {
            if *fade < 0 {
                self.underwater_fade = None;
                out.push(Action::Stop {
                    slot: UNDERWATER_LOOP,
                });
            } else {
                *fade = if here.underwater {
                    *fade + 1
                } else {
                    *fade - 2
                }
                .min(40);
                out.push(Action::Volume {
                    slot: UNDERWATER_LOOP,
                    volume: (*fade as f32 / 40.0).clamp(0.0, 1.0),
                });
            }
        }
        self.extras_delay -= 1;
        if self.extras_delay <= 0 && here.underwater {
            let f = self.random.next_float();
            let sound = if f < 1.0e-4 {
                Some("minecraft:ambient.underwater.loop.additions.ultra_rare")
            } else if f < 0.001 {
                Some("minecraft:ambient.underwater.loop.additions.rare")
            } else if f < 0.01 {
                Some("minecraft:ambient.underwater.loop.additions")
            } else {
                None
            };
            if let Some(sound) = sound {
                self.extras_delay = 0;
                let slot = UNDERWATER_EXTRAS[self.next_extra % UNDERWATER_EXTRAS.len()];
                self.next_extra += 1;
                out.push(Action::Hold {
                    slot,
                    sound: sound.into(),
                    looping: false,
                    volume: 1.0,
                });
            }
        }
    }

    /// `BiomeAmbientSoundsHandler.tick`.
    fn biome(&mut self, here: &Here, out: &mut Vec<Action>) {
        // The loops: a new one fades in and the old ones out, over two seconds.
        let wanted = here.sounds.looped.clone();
        if wanted != self.previous_loop {
            self.previous_loop = wanted.clone();
            for l in &mut self.loops {
                l.fade = l.fade.min(40);
                l.direction = -1;
            }
            if let Some(sound) = wanted {
                match self.loops.iter_mut().find(|l| l.sound == sound) {
                    Some(l) => {
                        l.fade = l.fade.max(0);
                        l.direction = 1;
                    }
                    None => {
                        let used: Vec<u8> = self.loops.iter().map(|l| l.slot).collect();
                        if let Some(&slot) = LOOP_SLOTS.iter().find(|s| !used.contains(s)) {
                            out.push(Action::Hold {
                                slot,
                                sound: sound.clone(),
                                looping: true,
                                volume: 0.0,
                            });
                            self.loops.push(Loop {
                                slot,
                                sound,
                                fade: 0,
                                direction: 1,
                            });
                        }
                    }
                }
            }
        }
        self.loops.retain_mut(|l| {
            if l.fade < 0 {
                out.push(Action::Stop { slot: l.slot });
                return false;
            }
            l.fade += l.direction;
            out.push(Action::Volume {
                slot: l.slot,
                volume: (l.fade as f32 / 40.0).clamp(0.0, 1.0),
            });
            true
        });

        for addition in &here.sounds.additions {
            if self.random.next_double() < addition.tick_chance {
                out.push(Action::Play {
                    sound: addition.sound.clone(),
                    at: None,
                });
            }
        }

        let Some(mood) = &here.sounds.mood else {
            return;
        };
        let span = mood.block_search_extent * 2 + 1;
        let mut offset =
            || f64::from(self.random.next_int_bounded(span) - mood.block_search_extent);
        let [x, _, z] = here.position;
        let p = [
            (x + offset()).floor(),
            (here.eye_y + offset()).floor(),
            (z + offset()).floor(),
        ];
        let at = (p[0] as i32, p[1] as i32, p[2] as i32);
        let sky = (here.sky_light)(at.0, at.1, at.2).unwrap_or(0);
        if sky > 0 {
            self.moodiness -= f32::from(sky) / 15.0 * 0.001;
        } else {
            let block = (here.block_light)(at.0, at.1, at.2).unwrap_or(0);
            self.moodiness -= (i32::from(block) - 1) as f32 / mood.tick_delay as f32;
        }
        if self.moodiness >= 1.0 {
            // From the player through the dark block and on a little: the sound comes from there.
            let d = [p[0] + 0.5 - x, p[1] + 0.5 - here.eye_y, p[2] + 0.5 - z];
            let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let reach = length + mood.offset;
            out.push(Action::Play {
                sound: mood.sound.clone(),
                at: Some([
                    x + d[0] / length * reach,
                    here.eye_y + d[1] / length * reach,
                    z + d[2] / length * reach,
                ]),
            });
            self.moodiness = 0.0;
        } else {
            self.moodiness = self.moodiness.max(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::Mood;

    fn cave() -> AmbientSounds {
        AmbientSounds {
            looped: None,
            mood: Some(Mood {
                sound: "minecraft:ambient.cave".into(),
                tick_delay: 6000,
                block_search_extent: 8,
                offset: 2.0,
            }),
            additions: Vec::new(),
        }
    }

    #[test]
    fn the_dark_builds_up_to_a_cave_sound_and_daylight_never_does() {
        let sounds = cave();
        fn dark(_: i32, _: i32, _: i32) -> Option<u8> {
            Some(0)
        }
        fn lit(_: i32, _: i32, _: i32) -> Option<u8> {
            Some(15)
        }
        let here = |sky: &'static dyn Fn(i32, i32, i32) -> Option<u8>| Here {
            sounds: &sounds,
            position: [0.5, 10.0, 0.5],
            eye_y: 11.62,
            underwater: false,
            sky_light: sky,
            block_light: &dark,
        };
        let mut ambience = Ambience::new(5);
        let mut ticks = 0;
        loop {
            ticks += 1;
            let out = ambience.tick(&here(&dark));
            if let Some(Action::Play { sound, at }) = out.first() {
                assert_eq!(sound, "minecraft:ambient.cave");
                assert!(at.is_some());
                break;
            }
        }
        // Light 0 adds 1/6000 a tick; in floats 6000 of them fall just short of 1, so the sound comes
        // the tick after.
        assert_eq!(ticks, 6001);
        let mut ambience = Ambience::new(5);
        for _ in 0..20000 {
            assert!(ambience.tick(&here(&lit)).is_empty());
        }
    }

    #[test]
    fn going_under_water_starts_the_loop_and_coming_out_fades_it() {
        let sounds = AmbientSounds::default();
        let none = |_: i32, _: i32, _: i32| None;
        let here = |underwater| Here {
            sounds: &sounds,
            position: [0.0; 3],
            eye_y: 1.62,
            underwater,
            sky_light: &none,
            block_light: &none,
        };
        let mut ambience = Ambience::new(1);
        let out = ambience.tick(&here(true));
        assert!(
            matches!(&out[0], Action::Play { sound, .. } if sound == "minecraft:ambient.underwater.enter")
        );
        assert!(out.iter().any(|a| matches!(
            a,
            Action::Hold {
                slot: UNDERWATER_LOOP,
                ..
            }
        )));
        for _ in 0..60 {
            ambience.tick(&here(true));
        }
        let out = ambience.tick(&here(false));
        assert!(
            matches!(&out[0], Action::Play { sound, .. } if sound == "minecraft:ambient.underwater.exit")
        );
        let mut stopped = 0;
        for tick in 1..40 {
            if ambience.tick(&here(false)).contains(&Action::Stop {
                slot: UNDERWATER_LOOP,
            }) {
                stopped = tick;
                break;
            }
        }
        // From 40 down by 2 a tick, stopped the tick after it goes below 0.
        assert_eq!(stopped, 21);
    }
}
