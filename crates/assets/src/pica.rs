//! The PICA200's texture formats and layout (DESIGN.md §3.6, §7.3): 16-bit RGB565, RGBA5551 and
//! RGBA4,
//! stored in 8×8 tiles, Morton order inside each, the top row first; mip levels one after
//! another. The top row is where v = 1 samples, so v runs up the image as in OpenGL (Azahar's
//! rasterizer reads row `height - 1 - v·height`; on hardware, a bottom-first page drew turned).

use crate::image::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// Opaque: 5 bits red, 6 green, 5 blue.
    Rgb565,
    /// Cutout: 5 bits each colour, 1 bit of alpha.
    Rgba5551,
    /// With partial transparency: 4 bits each.
    Rgba4,
}

impl Format {
    /// The narrowest format that keeps these RGBA texels' alpha: RGB565 when all are opaque,
    /// RGBA5551 when each is fully opaque or fully clear, RGBA4 otherwise.
    pub fn for_texels(rgba: &[u8]) -> Self {
        let alphas = || rgba.chunks(4).map(|p| p[3]);
        if alphas().all(|a| a == 255) {
            Self::Rgb565
        } else if alphas().all(|a| a == 0 || a == 255) {
            Self::Rgba5551
        } else {
            Self::Rgba4
        }
    }

    /// A pixel in this format, rounded to nearest.
    pub fn encode(self, [r, g, b, a]: [u8; 4]) -> u16 {
        let scale = |value: u8, max: u16| (u16::from(value) * max + 127) / 255;
        match self {
            Self::Rgb565 => scale(r, 31) << 11 | scale(g, 63) << 5 | scale(b, 31),
            // Alpha already 0 or 255 here: a mipmapped cutout is thresholded before (`stitch`).
            Self::Rgba5551 => {
                scale(r, 31) << 11 | scale(g, 31) << 6 | scale(b, 31) << 1 | u16::from(a >= 128)
            }
            Self::Rgba4 => {
                scale(r, 15) << 12 | scale(g, 15) << 8 | scale(b, 15) << 4 | scale(a, 15)
            }
        }
    }

    /// What the GPU will show for a pixel in this format (bits replicated up to 8).
    pub fn decode(self, pixel: u16) -> [u8; 4] {
        let expand = |value: u16, bits: u32| {
            let value = value as u32;
            ((value << (8 - bits)) | (value >> (2 * bits - 8))) as u8
        };
        match self {
            Self::Rgb565 => [
                expand(pixel >> 11, 5),
                expand(pixel >> 5 & 0x3F, 6),
                expand(pixel & 0x1F, 5),
                255,
            ],
            Self::Rgba5551 => [
                expand(pixel >> 11, 5),
                expand(pixel >> 6 & 0x1F, 5),
                expand(pixel >> 1 & 0x1F, 5),
                if pixel & 1 == 1 { 255 } else { 0 },
            ],
            Self::Rgba4 => [
                expand(pixel >> 12, 4),
                expand(pixel >> 8 & 0xF, 4),
                expand(pixel >> 4 & 0xF, 4),
                expand(pixel & 0xF, 4),
            ],
        }
    }
}

/// One level in the GPU's layout, little-endian 16-bit texels. Sides must be multiples of 8.
pub fn tile(image: &Image, format: Format) -> Vec<u8> {
    assert!(
        image.width.is_multiple_of(8) && image.height.is_multiple_of(8),
        "{}×{} isn't whole tiles",
        image.width,
        image.height
    );
    let mut out = vec![0; (image.width * image.height * 2) as usize];
    for y in 0..image.height {
        for x in 0..image.width {
            let at = texel_index(image.width, x, y) * 2;
            let texel = format.encode(image.texel(x, y));
            out[at..at + 2].copy_from_slice(&texel.to_le_bytes());
        }
    }
    out
}

/// The inverse of `tile`, for previews: what the GPU will show.
pub fn untile(data: &[u8], width: u32, height: u32, format: Format) -> Image {
    let mut image = Image::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let at = texel_index(width, x, y) * 2;
            image.set(
                x,
                y,
                format.decode(u16::from_le_bytes([data[at], data[at + 1]])),
            );
        }
    }
    image
}

/// Which texel of a level `width` wide (a multiple of 8) is the one at (`x`, `y`), counting 16-bit
/// texels from the level's start: tiles of 8×8 in rows, each tile in Morton order.
pub fn texel_index(width: u32, x: u32, y: u32) -> usize {
    (((y / 8) * (width / 8) + x / 8) * 64 + morton(x % 8, y % 8)) as usize
}

/// Where the texel at `index` (in a tiled level `width` wide) is: the inverse of `texel_index`.
pub fn texel_position(width: u32, index: usize) -> (u32, u32) {
    let (tile, within) = ((index / 64) as u32, (index % 64) as u32);
    let bits = |shift: u32| (within >> shift) & 1;
    let x = bits(0) | bits(2) << 1 | bits(4) << 2;
    let y = bits(1) | bits(3) << 1 | bits(5) << 2;
    let tiles_across = width / 8;
    ((tile % tiles_across) * 8 + x, (tile / tiles_across) * 8 + y)
}

/// A texel's place within its 8×8 tile: the bits of x and y interleaved, x lowest.
fn morton(x: u32, y: u32) -> u32 {
    (x & 1) | (y & 1) << 1 | (x & 2) << 1 | (y & 2) << 2 | (x & 4) << 2 | (y & 4) << 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texel_positions_undo_texel_indices() {
        for (x, y) in [(0, 0), (7, 7), (8, 0), (13, 21), (1023, 511)] {
            assert_eq!(texel_position(1024, texel_index(1024, x, y)), (x, y));
        }
    }

    #[test]
    fn formats_round_trip_their_own_precision() {
        assert_eq!(
            Format::Rgb565.decode(Format::Rgb565.encode([255, 0, 255, 255])),
            [255, 0, 255, 255]
        );
        assert_eq!(
            Format::Rgba4.decode(Format::Rgba4.encode([255, 255, 255, 0])),
            [255, 255, 255, 0]
        );
        assert_eq!(
            Format::Rgba5551.decode(Format::Rgba5551.encode([255, 0, 255, 255])),
            [255, 0, 255, 255]
        );
        assert_eq!(Format::Rgba5551.encode([0, 0, 0, 0]), 0);
        // 5 bits: green 100 rounds to 12, shown as 0x63 = 99.
        assert_eq!(
            Format::Rgba5551.decode(Format::Rgba5551.encode([0, 100, 0, 255]))[1],
            99
        );
        // 4 bits: 100 rounds to 6, shown as 0x66 = 102.
        assert_eq!(
            Format::Rgba4.decode(Format::Rgba4.encode([100, 100, 100, 255]))[0],
            102
        );
    }

    #[test]
    fn the_narrowest_format_that_keeps_the_alpha() {
        assert_eq!(
            Format::for_texels(&[1, 2, 3, 255, 4, 5, 6, 255]),
            Format::Rgb565
        );
        assert_eq!(
            Format::for_texels(&[1, 2, 3, 255, 4, 5, 6, 0]),
            Format::Rgba5551
        );
        assert_eq!(
            Format::for_texels(&[1, 2, 3, 255, 4, 5, 6, 128]),
            Format::Rgba4
        );
    }

    #[test]
    fn tiling_round_trips() {
        let mut image = Image::new(16, 8);
        for y in 0..8 {
            for x in 0..16 {
                image.set(x, y, [x as u8 * 16, y as u8 * 32, 0, 255]);
            }
        }
        let back = untile(&tile(&image, Format::Rgb565), 16, 8, Format::Rgb565);
        for y in 0..8 {
            for x in 0..16 {
                let want = Format::Rgb565.decode(Format::Rgb565.encode(image.texel(x, y)));
                assert_eq!(back.texel(x, y), want);
            }
        }
        // The top row comes first: (0, 0) is texel 0, (1, 0) texel 1, (0, 1) texel 2.
        let tiled = tile(&image, Format::Rgb565);
        let texel = |i: usize| u16::from_le_bytes(tiled[i * 2..i * 2 + 2].try_into().unwrap());
        assert_eq!(texel(0), Format::Rgb565.encode(image.texel(0, 0)));
        assert_eq!(texel(1), Format::Rgb565.encode(image.texel(1, 0)));
        assert_eq!(texel(2), Format::Rgb565.encode(image.texel(0, 1)));
    }
}
