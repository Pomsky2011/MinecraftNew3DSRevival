//! Resource packs and the conversion of what they hold, as Java takes them (DESIGN.md §3.5, §3.6).
//! Both `lcer-build` (on the PC) and the 3DS app (for packs added on the SD card) run this, so
//! it's pure Rust and knows neither.

pub mod adpcm;
pub mod animate;
pub mod atlas;
pub mod bake;
pub mod blockentity;
pub mod creative;
pub mod entitymodel;
pub mod font;
pub mod icon;
pub mod image;
pub mod joml;
pub mod mipmap;
pub mod mixer;
pub mod model;
pub mod modeldata;
pub mod options;
pub mod pack;
pub mod pica;
pub mod resample;
pub mod skin;
pub mod sound;
pub mod source;
pub mod sprite;
mod srgb_tables;
pub mod stack;
pub mod standalone;
pub mod statemodels;
pub mod stitch;
