//! The game's easing curves (`net.minecraft.util.Ease`), from 0 to 1, in its arithmetic: `float`
//! where it stays in float, `double` where it calls `Math.pow`/`Math.sqrt`/`Math.sin` (through
//! `core`'s `libm`, so the 3DS gets the PC's answer), and `Mth.cos` where it uses the table.

use n3dsr_core::mth::{self, pow, real_sin};

const PI: f32 = std::f64::consts::PI as f32;

fn square(f: f32) -> f32 {
    f * f
}

fn cube(f: f32) -> f32 {
    f * f * f
}

pub fn in_back(f: f32) -> f32 {
    square(f) * (2.70158 * f - 1.70158)
}

pub fn in_bounce(f: f32) -> f32 {
    1.0 - out_bounce(1.0 - f)
}

pub fn in_cubic(f: f32) -> f32 {
    cube(f)
}

pub fn in_elastic(f: f32) -> f32 {
    if f == 0.0 {
        return 0.0;
    }
    if f == 1.0 {
        return 1.0;
    }
    let third_turns = (std::f64::consts::PI * 2.0 / 3.0) as f32 as f64;
    let f = f as f64;
    (-pow(2.0, 10.0 * f - 10.0) * real_sin((f * 10.0 - 10.75) * third_turns)) as f32
}

pub fn in_expo(f: f32) -> f32 {
    if f == 0.0 {
        0.0
    } else {
        pow(2.0, 10.0 * f as f64 - 10.0) as f32
    }
}

pub fn in_quart(f: f32) -> f32 {
    square(square(f))
}

pub fn in_quint(f: f32) -> f32 {
    square(square(f)) * f
}

pub fn in_sine(f: f32) -> f32 {
    1.0 - mth::cos((f * (std::f64::consts::FRAC_PI_2 as f32)) as f64)
}

pub fn in_out_bounce(f: f32) -> f32 {
    if f < 0.5 {
        (1.0 - out_bounce(1.0 - 2.0 * f)) / 2.0
    } else {
        (1.0 + out_bounce(2.0 * f - 1.0)) / 2.0
    }
}

pub fn in_out_circ(f: f32) -> f32 {
    let d = f as f64;
    if f < 0.5 {
        ((1.0 - (1.0 - pow(2.0 * d, 2.0)).sqrt()) / 2.0) as f32
    } else {
        (((1.0 - pow(-2.0 * d + 2.0, 2.0)).sqrt() + 1.0) / 2.0) as f32
    }
}

pub fn in_out_cubic(f: f32) -> f32 {
    if f < 0.5 {
        4.0 * cube(f)
    } else {
        (1.0 - pow(-2.0 * f as f64 + 2.0, 3.0) / 2.0) as f32
    }
}

pub fn in_out_quad(f: f32) -> f32 {
    if f < 0.5 {
        2.0 * square(f)
    } else {
        (1.0 - pow(-2.0 * f as f64 + 2.0, 2.0) / 2.0) as f32
    }
}

pub fn in_out_quart(f: f32) -> f32 {
    if f < 0.5 {
        8.0 * square(square(f))
    } else {
        (1.0 - pow(-2.0 * f as f64 + 2.0, 4.0) / 2.0) as f32
    }
}

pub fn in_out_quint(f: f32) -> f32 {
    // The game compares with the double 0.5 here, which for a float is the same.
    if f < 0.5 {
        16.0 * f * f * f * f * f
    } else {
        (1.0 - pow(-2.0 * f as f64 + 2.0, 5.0) / 2.0) as f32
    }
}

pub fn out_bounce(f: f32) -> f32 {
    if f < 0.36363637 {
        7.5625 * square(f)
    } else if f < 0.72727275 {
        7.5625 * square(f - 0.54545456) + 0.75
    } else if (f as f64) < 0.9090909090909091 {
        7.5625 * square(f - 0.8181818) + 0.9375
    } else {
        7.5625 * square(f - 0.95454544) + 0.984375
    }
}

pub fn out_elastic(f: f32) -> f32 {
    if f == 0.0 {
        return 0.0;
    }
    if f == 1.0 {
        return 1.0;
    }
    let third_turns = (std::f64::consts::PI * 2.0 / 3.0) as f32 as f64;
    let f = f as f64;
    (pow(2.0, -10.0 * f) * real_sin((f * 10.0 - 0.75) * third_turns) + 1.0) as f32
}

pub fn out_expo(f: f32) -> f32 {
    if f == 1.0 {
        1.0
    } else {
        1.0 - pow(2.0, -10.0 * f as f64) as f32
    }
}

pub fn out_quad(f: f32) -> f32 {
    1.0 - square(1.0 - f)
}

pub fn out_quint(f: f32) -> f32 {
    1.0 - pow(1.0 - f as f64, 5.0) as f32
}

pub fn out_sine(f: f32) -> f32 {
    mth::sin((f * (std::f64::consts::FRAC_PI_2 as f32)) as f64)
}

pub fn in_out_sine(f: f32) -> f32 {
    -(mth::cos((PI * f) as f64) - 1.0) / 2.0
}

pub fn out_back(f: f32) -> f32 {
    1.0 + 2.70158 * cube(f - 1.0) + 1.70158 * square(f - 1.0)
}

pub fn out_quart(f: f32) -> f32 {
    1.0 - square(square(1.0 - f))
}

pub fn out_cubic(f: f32) -> f32 {
    1.0 - cube(1.0 - f)
}

pub fn in_out_expo(f: f32) -> f32 {
    let d = f as f64;
    if f < 0.5 {
        if f == 0.0 {
            0.0
        } else {
            (pow(2.0, 20.0 * d - 10.0) / 2.0) as f32
        }
    } else if f == 1.0 {
        1.0
    } else {
        ((2.0 - pow(2.0, -20.0 * d + 10.0)) / 2.0) as f32
    }
}

pub fn in_quad(f: f32) -> f32 {
    f * f
}

pub fn out_circ(f: f32) -> f32 {
    ((1.0 - square(f - 1.0)) as f64).sqrt() as f32
}

pub fn in_out_elastic(f: f32) -> f32 {
    if f == 0.0 {
        return 0.0;
    }
    if f == 1.0 {
        return 1.0;
    }
    // (20f − 11.125) · (float) π · 4 / 9, all in double once the first term is.
    let d = real_sin((20.0 * f as f64 - 11.125) * PI as f64 * 4.0 / 9.0);
    let f64_ = f as f64;
    if f < 0.5 {
        (-(pow(2.0, 20.0 * f64_ - 10.0) * d) / 2.0) as f32
    } else {
        (pow(2.0, -20.0 * f64_ + 10.0) * d / 2.0 + 1.0) as f32
    }
}

pub fn in_circ(f: f32) -> f32 {
    (-((1.0 - f * f) as f64).sqrt()) as f32 + 1.0
}

pub fn in_out_back(f: f32) -> f32 {
    if f < 0.5 {
        return 4.0 * f * f * (7.189819 * f - 2.5949094) / 2.0;
    }
    let i = 2.0 * f - 2.0;
    (i * i * (3.5949094 * i + 2.5949094) + 2.0) / 2.0
}
