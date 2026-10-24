//! Java's random number generators, reimplemented bit for bit (DESIGN.md §5.2): world generation
//! and many behaviours depend on their exact sequences.

mod java;

pub use java::JavaRandom;

/// A block position's seed (`Mth.getSeed`): what picks a block's model among weighted choices,
/// and other per-position variety. `x` is multiplied in 32 bits, overflowing as Java's `int` does,
/// before it widens; `z` in 64.
pub fn position_seed(x: i32, y: i32, z: i32) -> i64 {
    let mixed = i64::from(x.wrapping_mul(3_129_871))
        ^ i64::from(z).wrapping_mul(116_129_781)
        ^ i64::from(y);
    let spread = mixed
        .wrapping_mul(mixed)
        .wrapping_mul(42_317_861)
        .wrapping_add(mixed.wrapping_mul(11));
    spread >> 16
}
