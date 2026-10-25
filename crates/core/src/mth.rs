//! The game's own trigonometry (`net.minecraft.util.Mth`): `sin` and `cos` aren't the real
//! functions but a lookup in a 65,536-entry table, and everything that moves (walking, models'
//! animation, physics) reads it, so ours must be the same table read the same way.

/// `sin(2π · i / 65536)` in `f32`, as `Mth` fills it from `Math.sin` (built by `build.rs`).
pub static SIN: [f32; 65536] = include!(concat!(env!("OUT_DIR"), "/sin_table.rs"));

/// The table's steps per radian, `65536 / 2π` as `Mth` writes it.
const SCALE: f64 = 10430.378350470453;

/// `Mth.sin`. Takes a double as the game's does: a `float` argument widens first.
pub fn sin(x: f64) -> f32 {
    // Java's `(long)` saturates and takes NaN to 0, as Rust's `as` does.
    SIN[((x * SCALE) as i64 & 65535) as usize]
}

/// `Mth.cos`: the same table a quarter-turn on.
pub fn cos(x: f64) -> f32 {
    SIN[((x * SCALE + 16384.0) as i64 & 65535) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_table_as_the_game_does() {
        assert_eq!(sin(0.0), 0.0);
        assert_eq!(cos(0.0), 1.0);
        assert_eq!(cos(std::f64::consts::PI), -1.0);
        // Negatives wrap from the top (two's complement, & 65535).
        assert_eq!(sin(-1.0 / SCALE), SIN[65535]);
        assert_eq!(sin(f64::NAN), 0.0);
    }
}
