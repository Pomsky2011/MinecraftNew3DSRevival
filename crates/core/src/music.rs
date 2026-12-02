//! When music plays (DESIGN.md §13, 2026-12-02): the game's `MusicManager`. The place says what
//! music it has (`audio/background_music`, picked for creative and under water) and how loud
//! (`audio/music_volume`); a song starts after a random wait, one at a time, and when the place
//! asks for something else the volume fades. The caller plays what this asks for and says each
//! tick whether the last song is still playing.

use crate::random::JavaRandom;
use crate::sky::Music;

/// The Music Frequency option: the longest wait between songs, in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Default,
    Frequent,
    Constant,
}

impl Frequency {
    fn longest(self) -> i32 {
        match self {
            Frequency::Default => 20 * 1200,
            Frequency::Frequent => 10 * 1200,
            Frequency::Constant => 0,
        }
    }

    fn next_delay(self, music: Option<&Music>, random: &mut JavaRandom) -> i32 {
        let Some(music) = music else {
            return self.longest();
        };
        if self == Frequency::Constant {
            return 100;
        }
        let low = music.min_delay.min(self.longest());
        let high = music.max_delay.min(self.longest());
        next_int(random, low, high)
    }
}

/// `Mth.nextInt`: from `low` to `high`, both included.
fn next_int(random: &mut JavaRandom, low: i32, high: i32) -> i32 {
    if low >= high {
        low
    } else {
        random.next_int_bounded(high - low + 1) + low
    }
}

/// What to do with the music.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Start this sound event as music.
    Play(String),
    Stop,
    /// The music's volume, 0 to 1.
    Gain(f32),
}

pub struct MusicManager {
    /// The sound event of the song playing (or asked for), if any.
    current: Option<String>,
    gain: f32,
    next_delay: i32,
    pub frequency: Frequency,
    random: JavaRandom,
}

impl MusicManager {
    pub fn new(seed: i64) -> Self {
        Self {
            current: None,
            gain: 1.0,
            next_delay: 100,
            frequency: Frequency::Default,
            random: JavaRandom::new(seed),
        }
    }

    /// One tick. `music` is what the place plays, `volume` its music volume, and `playing` whether
    /// the song asked for last is still going.
    pub fn tick(&mut self, music: Option<&Music>, volume: f32, playing: bool) -> Vec<Action> {
        let mut out = Vec::new();
        let mut playing = playing;
        if self.current.is_some() && self.gain != volume && !self.fade(volume, &mut out) {
            return out;
        }
        let Some(music) = music else {
            self.next_delay = self.next_delay.max(100);
            return out;
        };
        if let Some(current) = &self.current {
            if music.replace_current_music && music.sound != *current {
                out.push(Action::Stop);
                playing = false;
                self.next_delay = next_int(&mut self.random, 0, music.min_delay / 2);
            }
            if !playing {
                self.current = None;
                let next = self.frequency.next_delay(Some(music), &mut self.random);
                self.next_delay = self.next_delay.min(next);
            }
        }
        let next = self.frequency.next_delay(Some(music), &mut self.random);
        self.next_delay = self.next_delay.min(next);
        if self.current.is_none() {
            let due = self.next_delay <= 0;
            self.next_delay -= 1;
            if due {
                self.current = Some(music.sound.clone());
                out.push(Action::Play(music.sound.clone()));
                self.next_delay = i32::MAX;
            }
        }
        out
    }

    /// `fadePlaying`: up slowly, down a little faster; at nothing, the song stops. False if it did.
    fn fade(&mut self, to: f32, out: &mut Vec<Action>) -> bool {
        if self.gain < to {
            self.gain += self.gain.clamp(5.0e-4, 0.005);
            if self.gain > to {
                self.gain = to;
            }
        } else {
            self.gain = 0.03 * to + 0.97 * self.gain;
            if (self.gain - to).abs() < 1.0e-4 || self.gain < to {
                self.gain = to;
            }
        }
        self.gain = self.gain.clamp(0.0, 1.0);
        if self.gain <= 1.0e-4 {
            out.push(Action::Stop);
            self.current = None;
            self.next_delay = self.next_delay.saturating_add(100);
            false
        } else {
            out.push(Action::Gain(self.gain));
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game_music() -> Music {
        Music {
            sound: "minecraft:music.game".into(),
            min_delay: 12000,
            max_delay: 24000,
            replace_current_music: false,
        }
    }

    #[test]
    fn the_first_song_comes_after_a_hundred_ticks() {
        let mut manager = MusicManager::new(1);
        let music = game_music();
        for tick in 0..100 {
            assert!(manager.tick(Some(&music), 1.0, false).is_empty(), "{tick}");
        }
        assert_eq!(
            manager.tick(Some(&music), 1.0, false),
            vec![Action::Play("minecraft:music.game".into())]
        );
        // While it plays nothing else starts; when it ends the next waits 12000 to 24000 ticks.
        assert!(manager.tick(Some(&music), 1.0, true).is_empty());
        let mut waited = 0;
        while manager.tick(Some(&music), 1.0, false).is_empty() {
            waited += 1;
        }
        assert!((12000..=24000).contains(&waited), "{waited}");
    }

    #[test]
    fn music_that_replaces_cuts_in_and_a_quiet_place_fades_out() {
        let mut manager = MusicManager::new(2);
        let music = game_music();
        for _ in 0..=100 {
            manager.tick(Some(&music), 1.0, false);
        }
        let end = Music {
            sound: "minecraft:music.end".into(),
            min_delay: 6000,
            max_delay: 24000,
            replace_current_music: true,
        };
        assert_eq!(manager.tick(Some(&end), 1.0, true)[0], Action::Stop);
        // Silent place: the gain falls until the song is stopped.
        let mut manager = MusicManager::new(3);
        for _ in 0..=100 {
            manager.tick(Some(&music), 1.0, false);
        }
        let mut stopped = false;
        for _ in 0..1000 {
            if manager
                .tick(Some(&music), 0.0, true)
                .contains(&Action::Stop)
            {
                stopped = true;
                break;
            }
        }
        assert!(stopped);
    }
}
