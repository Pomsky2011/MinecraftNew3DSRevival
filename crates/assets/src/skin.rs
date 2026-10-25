//! A player's skin and cape as the game wants them, from the files Mojang's (or OptiFine's)
//! servers hand out. Runs on the 3DS, on textures fetched at run time (DESIGN.md §13, 2026-10-25).

use crate::image::Image;
use crate::pica::Format;
use crate::stitch::Page;

/// A skin as the game's skin downloader leaves it: 64×64 (a 64×32 one is the old layout, whose
/// left limbs are made from the right), the body's alpha settled as the game settles it.
pub fn process_skin(mut skin: Image) -> Result<Image, String> {
    let (width, height) = (skin.width, skin.height);
    if width != 64 || (height != 32 && height != 64) {
        return Err(format!(
            "a {width}×{height} skin: only 64×32 and 64×64 are skins"
        ));
    }
    let old = height == 32;
    if old {
        let mut taller = Image::new(64, 64);
        taller.paste(&skin, 0, 0);
        skin = taller;
        // Each left limb face is the right limb's, mirrored: (source x, y, offset x, offset y,
        // width, height), in the order the game copies them.
        for (x, y, dx, dy, w, h) in [
            (4, 16, 16, 32, 4, 4),
            (8, 16, 16, 32, 4, 4),
            (0, 20, 24, 32, 4, 12),
            (4, 20, 16, 32, 4, 12),
            (8, 20, 8, 32, 4, 12),
            (12, 20, 16, 32, 4, 12),
            (44, 16, -8, 32, 4, 4),
            (48, 16, -8, 32, 4, 4),
            (40, 20, 0, 32, 4, 12),
            (44, 20, -8, 32, 4, 12),
            (48, 20, -16, 32, 4, 12),
            (52, 20, -8, 32, 4, 12),
        ] {
            copy_mirrored(&mut skin, x, y, dx, dy, w, h);
        }
    }
    set_opaque(&mut skin, 0, 0, 32, 16);
    if old {
        notch_transparency(&mut skin, 32, 0, 64, 32);
    }
    set_opaque(&mut skin, 0, 16, 64, 32);
    set_opaque(&mut skin, 16, 48, 48, 64);
    Ok(skin)
}

/// The `w`×`h` rectangle at (`x`, `y`), to the place `dx`, `dy` further, flipped left to right.
fn copy_mirrored(image: &mut Image, x: u32, y: u32, dx: i32, dy: i32, w: u32, h: u32) {
    for row in 0..h {
        for column in 0..w {
            let texel = image.texel(x + column, y + row);
            let to_x = (x + (w - 1 - column)).wrapping_add_signed(dx);
            image.set(to_x, (y + row).wrapping_add_signed(dy), texel);
        }
    }
}

/// Alpha 255 over `x0..x1`, `y0..y1`.
fn set_opaque(image: &mut Image, x0: u32, y0: u32, x1: u32, y1: u32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let [r, g, b, _] = image.texel(x, y);
            image.set(x, y, [r, g, b, 255]);
        }
    }
}

/// The old skins' hat area, if it has no transparent texel at all, becomes fully transparent.
fn notch_transparency(image: &mut Image, x0: u32, y0: u32, x1: u32, y1: u32) {
    let solid = (y0..y1).all(|y| (x0..x1).all(|x| image.texel(x, y)[3] >= 128));
    if solid {
        for y in y0..y1 {
            for x in x0..x1 {
                let [r, g, b, _] = image.texel(x, y);
                image.set(x, y, [r, g, b, 0]);
            }
        }
    }
}

/// An OptiFine cape on the canvas OptiFine draws it from: 64×32, doubled until the file fits,
/// the file at the top left. The cape model reads it as it reads a 64×32 cape, scaled.
pub fn optifine_cape(cape: &Image) -> Image {
    let (mut width, mut height) = (64, 32);
    while width < cape.width || height < cape.height {
        width *= 2;
        height *= 2;
    }
    let mut canvas = Image::new(width, height);
    canvas.paste(cape, 0, 0);
    canvas
}

/// An image as one GPU texture: its pixels top left of a page whose sides are the next powers of
/// two (at least 8), in the narrowest format that keeps its alpha.
pub fn page(image: &Image) -> Page {
    let side = |n: u32| n.max(8).next_power_of_two();
    let mut padded = Image::new(side(image.width), side(image.height));
    padded.paste(image, 0, 0);
    Page {
        format: Format::for_texels(&padded.rgba),
        levels: vec![padded],
    }
}

/// Where a session-server profile says an account's textures are.
#[derive(Debug, PartialEq, Eq)]
pub struct Textures {
    pub skin: Option<String>,
    /// The skin is for the slim (Alex) arms.
    pub slim: bool,
    pub cape: Option<String>,
}

/// The textures in a session server's profile (`/session/minecraft/profile/<uuid>`): its
/// `textures` property is base64 of more JSON, holding each texture's URL, and the skin's model.
pub fn parse_profile(profile: &str) -> Result<Textures, String> {
    let profile: serde_json::Value =
        serde_json::from_str(profile).map_err(|e| format!("the profile isn't JSON: {e}"))?;
    let value = profile["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["name"] == "textures")
        .and_then(|p| p["value"].as_str())
        .ok_or("the profile has no textures property")?;
    let decoded = base64_decode(value).ok_or("the textures property isn't base64")?;
    let textures: serde_json::Value = serde_json::from_slice(&decoded)
        .map_err(|e| format!("the textures property isn't JSON: {e}"))?;
    let url = |kind: &str| {
        textures["textures"][kind]["url"]
            .as_str()
            .map(str::to_owned)
    };
    Ok(Textures {
        skin: url("SKIN"),
        slim: textures["textures"]["SKIN"]["metadata"]["model"] == "slim",
        cape: url("CAPE"),
    })
}

/// Standard base64, padded or not; `None` for anything else.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0);
    for byte in text.trim_end_matches('=').bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(digit);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A skin whose texel at (x, y) says where it is.
    fn marked(width: u32, height: u32) -> Image {
        let mut image = Image::new(width, height);
        for y in 0..height {
            for x in 0..width {
                image.set(x, y, [x as u8, y as u8, 7, 200]);
            }
        }
        image
    }

    #[test]
    fn a_new_skin_only_has_its_alpha_settled() {
        let skin = process_skin(marked(64, 64)).unwrap();
        assert_eq!(skin.texel(5, 5), [5, 5, 7, 255]); // head
        assert_eq!(skin.texel(40, 10), [40, 10, 7, 200]); // hat: kept
        assert_eq!(skin.texel(10, 20), [10, 20, 7, 255]); // body, legs, arms
        assert_eq!(skin.texel(20, 40), [20, 40, 7, 200]); // the second layer: kept
        assert_eq!(skin.texel(20, 50), [20, 50, 7, 255]); // the left limbs' own
    }

    #[test]
    fn an_old_skin_gets_mirrored_left_limbs() {
        let skin = process_skin(marked(64, 32)).unwrap();
        assert_eq!((skin.width, skin.height), (64, 64));
        // The right leg's front (4..8, 20..32) mirrors to the left leg's (20..24, 52..64)…
        assert_eq!(skin.texel(20, 52), [7, 20, 7, 255]);
        assert_eq!(skin.texel(23, 52), [4, 20, 7, 255]);
        // …and the right arm's front (44..48, 20..32) to the left arm's (36..40, 52..64).
        assert_eq!(skin.texel(36, 52), [47, 20, 7, 255]);
        // Below the copies, nothing; the hat area, as a whole opaque (alpha 200 ≥ 128), clears.
        assert_eq!(skin.texel(0, 33), [0, 0, 0, 0]);
        assert_eq!(skin.texel(40, 10)[3], 0);
    }

    #[test]
    fn other_sizes_are_refused() {
        assert!(process_skin(marked(128, 128)).is_err());
        assert!(process_skin(marked(64, 48)).is_err());
    }

    #[test]
    fn an_optifine_cape_sits_on_a_doubled_canvas() {
        assert_eq!(optifine_cape(&marked(64, 32)).width, 64);
        let canvas = optifine_cape(&marked(92, 44));
        assert_eq!((canvas.width, canvas.height), (128, 64));
        assert_eq!(canvas.texel(91, 43), [91, 43, 7, 200]);
        assert_eq!(canvas.texel(92, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn a_page_is_padded_and_cut_for_its_alpha() {
        let page = page(&marked(92, 44));
        assert_eq!((page.width(), page.height()), (128, 64));
        assert_eq!(page.format, Format::Rgba4);
    }

    #[test]
    fn a_profile_names_the_textures() {
        let profile = |value: &str| {
            format!(
                r#"{{"id":"x","name":"n","properties":[{{"name":"textures","value":"{value}"}}]}}"#
            )
        };
        assert_eq!(
            parse_profile(&profile(
                "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly94L3MiLCJtZXRhZGF0YSI6eyJtb2RlbCI6InNsaW0ifX0sIkNBUEUiOnsidXJsIjoiaHR0cDovL3gvYyJ9fX0="
            )),
            Ok(Textures {
                skin: Some("http://x/s".into()),
                slim: true,
                cape: Some("http://x/c".into())
            })
        );
        assert_eq!(
            parse_profile(&profile(
                "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly94L3MifX19"
            )),
            Ok(Textures {
                skin: Some("http://x/s".into()),
                slim: false,
                cape: None
            })
        );
        assert_eq!(
            parse_profile(&profile("eyJ0ZXh0dXJlcyI6e319")),
            Ok(Textures {
                skin: None,
                slim: false,
                cape: None
            })
        );
        assert!(parse_profile(r#"{"properties":[]}"#).is_err());
        assert!(parse_profile(&profile("not base64!")).is_err());
    }

    #[test]
    fn base64_decodes_with_and_without_padding() {
        assert_eq!(base64_decode("Zm9vYg==").unwrap(), b"foob");
        assert_eq!(base64_decode("Zm9vYg").unwrap(), b"foob");
        assert_eq!(base64_decode("Zm9v").unwrap(), b"foo");
        assert_eq!(base64_decode("").unwrap(), b"");
        assert!(base64_decode("Zm9v*").is_none());
    }
}
