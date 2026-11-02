//! The game's tick clock (DESIGN.md §5.1): 20 ticks a second whatever the framerate. Real time is
//! banked and spent in whole ticks; what's left over is how far between ticks to draw. A frame that
//! took very long pays for a few ticks only, so the game runs slow rather than the loop spiralling.

/// One tick in seconds: Java's 20 a second.
pub const TICK_SECONDS: f64 = 0.05;
/// The most ticks a frame may run.
pub const MAX_TICKS_PER_FRAME: u32 = 5;

#[derive(Clone, Copy, Debug, Default)]
pub struct TickClock {
    bank: f64,
}

impl TickClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Banks `seconds` of real time (a frame's), up to what `MAX_TICKS_PER_FRAME` can spend.
    pub fn add(&mut self, seconds: f64) {
        self.bank =
            (self.bank + seconds.max(0.0)).min(TICK_SECONDS * f64::from(MAX_TICKS_PER_FRAME));
    }

    /// Spends the bank in whole ticks, and returns how many are due.
    pub fn take_ticks(&mut self) -> u32 {
        // A hair under a tick counts as one: the bank is floating point.
        let n = ((self.bank + 1e-9) / TICK_SECONDS) as u32;
        self.bank = (self.bank - f64::from(n) * TICK_SECONDS).max(0.0);
        n
    }

    /// How far between the last tick and the next to draw, 0 up to (not including) 1.
    pub fn partial(&self) -> f32 {
        (self.bank / TICK_SECONDS) as f32
    }
}
