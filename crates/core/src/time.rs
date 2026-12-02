//! The world's time (DESIGN.md §13, 2026-12-02): the game time counts every tick; the day time
//! drives the sky and wraps into days of 24000 ticks. They separate when the day time is set (the
//! `time` command, sleeping) or stops (the `advance_time` rule).

/// Ticks in a day.
pub const DAY_TICKS: i64 = 24000;

/// The day times of the `time set` words.
pub const DAY: i64 = 1000;
pub const NOON: i64 = 6000;
pub const NIGHT: i64 = 13000;
pub const MIDNIGHT: i64 = 18000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldTime {
    pub game_time: i64,
    pub day_time: i64,
}

impl WorldTime {
    /// A world starting at `day_time` (the game's new worlds start at 0, dawn).
    pub fn new(day_time: i64) -> WorldTime {
        WorldTime {
            game_time: 0,
            day_time,
        }
    }

    /// One tick; the day time only moves if `advance` (the game rule).
    pub fn tick(&mut self, advance: bool) {
        self.game_time += 1;
        if advance {
            self.day_time += 1;
        }
    }

    /// Where in the day it is, 0 to 23999 (a negative time counts back from the end of a day).
    pub fn time_of_day(&self) -> i64 {
        self.day_time.rem_euclid(DAY_TICKS)
    }

    /// Whole days passed.
    pub fn days(&self) -> i64 {
        self.day_time.div_euclid(DAY_TICKS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_24000_ticks_and_wraps() {
        let mut t = WorldTime::new(NIGHT);
        for _ in 0..DAY_TICKS {
            t.tick(true);
        }
        assert_eq!(
            (t.time_of_day(), t.days(), t.game_time),
            (NIGHT, 1, DAY_TICKS)
        );
    }

    #[test]
    fn a_stopped_clock_still_counts_game_time() {
        let mut t = WorldTime::new(NOON);
        t.tick(false);
        t.tick(false);
        assert_eq!((t.day_time, t.game_time), (NOON, 2));
    }

    #[test]
    fn negative_times_wrap_backwards() {
        let t = WorldTime::new(-1);
        assert_eq!((t.time_of_day(), t.days()), (DAY_TICKS - 1, -1));
    }
}
