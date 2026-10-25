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

/// `Mth.lerp`: `from + t * (to - from)`.
pub fn lerp(t: f32, from: f32, to: f32) -> f32 {
    from + t * (to - from)
}

/// `Mth.triangleWave`: -1 to 1 and back, once every `period`.
pub fn triangle_wave(f: f32, period: f32) -> f32 {
    ((f % period - period * 0.5).abs() - period * 0.25) / (period * 0.25)
}

/// `Mth.clampedLerp`: `from` below 0, `to` above 1, the lerp between.
pub fn clamped_lerp(t: f32, from: f32, to: f32) -> f32 {
    if t < 0.0 {
        from
    } else if t > 1.0 {
        to
    } else {
        lerp(t, from, to)
    }
}

/// `Mth.inverseLerp`: how far `value` is from `from` to `to`.
pub fn inverse_lerp(value: f32, from: f32, to: f32) -> f32 {
    (value - from) / (to - from)
}

/// `Mth.clamp`: `min` below it, else `Math.min(value, max)`.
pub fn clamp(value: f32, min: f32, max: f32) -> f32 {
    if value < min {
        min
    } else {
        java_min(value, max)
    }
}

/// `Math.clamp(float, float, float)`: `Math.min(max, Math.max(value, min))`.
pub fn java_clamp(value: f32, min: f32, max: f32) -> f32 {
    java_min(max, java_max(value, min))
}

/// `Math.min(float, float)`: NaN if either is, and -0 below +0, unlike Rust's `f32::min`.
pub fn java_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { a } else { b }
    } else if a <= b {
        a
    } else {
        b
    }
}

/// `Math.max(float, float)`, likewise.
pub fn java_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { b } else { a }
    } else if a >= b {
        a
    } else {
        b
    }
}

/// `Mth.sqrt`: `(float) Math.sqrt(f)`.
pub fn sqrt(f: f32) -> f32 {
    (f as f64).sqrt() as f32
}

/// `Mth.wrapDegrees(float)`: into -180 to 180.
pub fn wrap_degrees(degrees: f32) -> f32 {
    let mut wrapped = degrees % 360.0;
    if wrapped >= 180.0 {
        wrapped -= 360.0;
    }
    if wrapped < -180.0 {
        wrapped += 360.0;
    }
    wrapped
}

/// Java's `Math.pow`, the same on every platform.
pub fn pow(base: f64, exponent: f64) -> f64 {
    libm::pow(base, exponent)
}

/// Java's `Math.sin` (the real one, not `Mth`'s table), the same on every platform.
pub fn real_sin(x: f64) -> f64 {
    libm::sin(x)
}

/// Java's `Math.cos` (the real one, not `Mth`'s table), the same on every platform.
pub fn real_cos(x: f64) -> f64 {
    libm::cos(x)
}

/// Java's `Math.atan2`, the same on every platform.
pub fn real_atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// `Mth.rotLerp`: from `from` towards `to` by `t`, the short way round in degrees (some models
/// use it on radians all the same).
pub fn rot_lerp(t: f32, from: f32, to: f32) -> f32 {
    from + t * wrap_degrees(to - from)
}

/// `Mth.rotLerpRad`: from `from` towards `to` (radians) by `t`, the short way round.
pub fn rot_lerp_rad(t: f32, from: f32, to: f32) -> f32 {
    let (half, whole) = (std::f64::consts::PI as f32, std::f64::consts::TAU as f32);
    let mut by = to - from;
    while by < -half {
        by += whole;
    }
    while by >= half {
        by -= whole;
    }
    from + t * by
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

    #[test]
    fn turns_the_short_way() {
        // From 3 to -3 is 0.28 rad on through π, not 6 back.
        let half_way = rot_lerp_rad(0.5, 3.0, -3.0);
        assert!(half_way > 3.0, "{half_way}");
        assert_eq!(rot_lerp_rad(0.0, 1.0, 2.0), 1.0);
        assert_eq!(rot_lerp_rad(1.0, 1.0, 2.0), 2.0);
    }
}
