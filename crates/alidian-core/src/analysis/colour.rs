//! Colour from an orthophoto: an image placed in plan by its world file (six
//! numbers: a pixel's size and turn, then the middle of the upper-left
//! pixel) colours each point by the pixel under it. The page decodes the
//! image; Rust reads its size from its first bytes, reads the world file,
//! pairs the files and colours the points. Points outside the image, or under
//! a clear pixel, keep their colour.

use crate::cloud::Points;

/// Images above this many pixels are refused: 64 megapixels.
pub const MOST_PIXELS: u64 = 64_000_000;

/// The six numbers of a world file: x size, y turn, x turn, y size (below
/// zero for north-up), and the x and y of the upper-left pixel's middle.
pub fn world_file(text: &str) -> Result<[f64; 6], String> {
    let numbers: Vec<f64> = text.split_whitespace().map(str::parse::<f64>).collect::<Result<_, _>>().map_err(|_| "The world file holds something that is not a number.".to_string())?;
    let [a, d, b, e, c, f] = numbers[..] else {
        return Err(format!("A world file holds six numbers; this one holds {}.", numbers.len()));
    };
    if !numbers.iter().all(|v| v.is_finite()) {
        return Err("The world file holds something that is not a number.".into());
    }
    if !((a * e - b * d).abs() > 1e-18) {
        return Err("The world file gives the pixels no size.".into());
    }
    Ok([a, d, b, e, c, f])
}

fn too_big(width: u32, height: u32) -> Result<(u32, u32), String> {
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 {
        return Err("The image has no pixels.".into());
    }
    if pixels > MOST_PIXELS {
        return Err(format!(
            "The orthophoto has {:.0} megapixels; at most {} can be read here. Make a smaller copy (a coarser pixel) with its world file.",
            pixels as f64 / 1e6,
            MOST_PIXELS / 1_000_000
        ));
    }
    Ok((width, height))
}

/// An image's width and height from its first bytes (PNG or JPEG), refused
/// above 64 megapixels before it is decoded.
pub fn image_size(head: &[u8]) -> Result<(u32, u32), String> {
    let be16 = |at: usize| head.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let be32 = |at: usize| head.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        if head.get(12..16) != Some(b"IHDR".as_slice()) {
            return Err("The PNG image is damaged: its size could not be read.".into());
        }
        let (Some(w), Some(h)) = (be32(16), be32(20)) else {
            return Err("The PNG image is damaged: its size could not be read.".into());
        };
        return too_big(w, h);
    }
    if head.starts_with(&[0xff, 0xd8]) {
        let mut at = 2;
        while let (Some(&0xff), Some(&marker)) = (head.get(at), head.get(at + 1)) {
            if marker == 0xff {
                at += 1;
                continue;
            }
            // A frame header: precision, then height and width.
            if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                let (Some(h), Some(w)) = (be16(at + 5), be16(at + 7)) else {
                    break;
                };
                return too_big(u32::from(w), u32::from(h));
            }
            let Some(len) = be16(at + 2) else {
                break;
            };
            at += 2 + usize::from(len);
        }
        return Err("The JPEG image's size could not be read from its start.".into());
    }
    if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        return Err("TIFF images cannot be read in the browser: save the orthophoto as PNG or JPEG with its world file.".into());
    }
    Err("Only PNG or JPEG orthophotos can be read.".into())
}

const IMAGES: [&str; 3] = ["png", "jpg", "jpeg"];
const WORLDS: [&str; 7] = ["jgw", "jpgw", "jpegw", "pgw", "pngw", "wld", "tfw"];

fn split(name: &str) -> (String, String) {
    let lower = name.to_lowercase();
    match lower.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_string(), ext.to_string()),
        None => (lower, String::new()),
    }
}

/// From files picked together (each name, and the text of the small ones),
/// the image to colour from and its world file's numbers.
pub fn orthophoto(files: &[(String, Option<String>)]) -> Result<([f64; 6], String), String> {
    let image = files.iter().find(|(name, _)| IMAGES.contains(&split(name).1.as_str()));
    let Some((image, _)) = image else {
        if files.iter().any(|(name, _)| matches!(split(name).1.as_str(), "tif" | "tiff")) {
            return Err("TIFF images cannot be read in the browser: save the orthophoto as PNG or JPEG with its world file.".into());
        }
        return Err("Pick the orthophoto (a PNG or JPEG image) with its world file.".into());
    };
    let stem = split(image).0;
    let world = files.iter().find(|(name, _)| {
        let (s, e) = split(name);
        s == stem && WORLDS.contains(&e.as_str())
    });
    let Some((_, Some(text))) = world else {
        return Err("An orthophoto needs its world file (.jgw for JPEG, .pgw for PNG) picked with it.".into());
    };
    Ok((world_file(text)?, image.clone()))
}

/// A decoded image, placed by its world file.
pub struct Ortho<'a> {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel, row by row from the top.
    pub rgba: &'a [u8],
    pub world: [f64; 6],
}

/// What colouring a part did: points coloured, points outside, and each
/// changed point's place in the part with its colour before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coloured {
    pub coloured: usize,
    pub outside: usize,
    pub before: Vec<(u32, [u8; 3])>,
}

/// Colour a part's points (placed at `origin` plus their position) by the
/// pixel under each. A part without colours is given them, black where the
/// image does not reach.
pub fn colour_points(points: &mut Points, origin: [f64; 3], ortho: &Ortho) -> Coloured {
    let [a, d, b, e, c, f] = ortho.world;
    let det = a * e - b * d;
    let mut done = Coloured::default();
    // A part without colours is given them only when the image reaches it.
    let n = points.pos.len();
    let bare = points.rgb.len() != n;
    let (w, h) = (f64::from(ortho.width), f64::from(ortho.height));
    for (i, p) in points.pos.iter().enumerate() {
        let x = origin[0] + f64::from(p[0]) - c;
        let y = origin[1] + f64::from(p[1]) - f;
        let col = ((e * x - b * y) / det).round();
        let row = ((a * y - d * x) / det).round();
        if !(col >= 0.0 && row >= 0.0 && col < w && row < h) {
            done.outside += 1;
            continue;
        }
        let k = (row as usize * ortho.width as usize + col as usize) * 4;
        let Some(px) = ortho.rgba.get(k..k + 4) else {
            done.outside += 1;
            continue;
        };
        if px[3] == 0 {
            done.outside += 1;
            continue;
        }
        let new = [px[0], px[1], px[2]];
        if bare && points.rgb.len() != n {
            points.rgb = vec![[0; 3]; n];
        }
        if let Some(slot) = points.rgb.get_mut(i) {
            if *slot != new {
                done.before.push((i as u32, *slot));
                *slot = new;
            }
            done.coloured += 1;
        }
    }
    done
}
