//! Reading a photo someone chose, away from the window: what it is, how big, upright as its camera says, and small enough
//! to be shown.
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage, codecs::jpeg::JpegEncoder,
    metadata::Orientation,
};
use slint::SharedPixelBuffer;
use std::{fs::File, io::Cursor, io::Read, path::Path};
use xove_core::{
    crop::{Crop, Photo},
    profile::{FileKind, LARGEST_FILE},
};
use xove_design::Picture;

pub const TOO_BIG: &str = "A picture can be up to 5 MB.";
pub const NOT_A_PICTURE: &str = "That isn't a PNG, JPEG or WebP picture.";
pub const TOO_LARGE: &str = "That picture is too large.";
pub const NOT_READ: &str = "That file can't be read.";
/// A photo's short side, as it's shown: enough for the largest circle at the most zoom.
const SHOWN: u32 = 1024;
/// The longest side a graphics card surely takes.
const LONGEST: u32 = 8192;
/// The most points one can have, and the most room they can take while it's opened: a small file can claim any size.
const MOST_POINTS: u64 = 120_000_000;
const MOST_BYTES: u64 = 512 * 1024 * 1024;
/// How wide the face is at its largest, on a display at 200%, and the banner.
pub const FACE: [u32; 2] = [256, 256];
pub const BANNER: [u32; 2] = [880, 264];

/// How good a photo is that's written again: the web app's.
const GOOD: u8 = 92;

pub struct Opened {
    /// What it's sent as.
    pub kind: FileKind,
    /// The whole photo written again, when the API doesn't take the file as it is.
    pub redrawn: Option<Vec<u8>>,
    /// The photo's own size. What's shown is smaller.
    pub size: Photo,
    pub shown: Picture,
}

/// What's in a file, if it isn't too big: that's asked before it's read.
pub fn file(path: &Path) -> Result<Vec<u8>, &'static str> {
    let mut file = File::open(path).map_err(|_| NOT_READ)?;
    if file.metadata().map_err(|_| NOT_READ)?.len() > LARGEST_FILE {
        return Err(TOO_BIG);
    }
    let mut bytes = Vec::new();
    // It could be growing.
    let read = file.by_ref().take(LARGEST_FILE + 1).read_to_end(&mut bytes);
    match read {
        Ok(size) if size as u64 <= LARGEST_FILE => Ok(bytes),
        Ok(_) => Err(TOO_BIG),
        Err(_) => Err(NOT_READ),
    }
}

/// Opens one by what's in it, whatever its name says.
pub fn open(bytes: &[u8]) -> Result<Opened, &'static str> {
    let format = match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)) => format,
        _ => return Err(NOT_A_PICTURE),
    };
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format();
    let mut decoder = reader
        .map_err(|_| NOT_READ)?
        .into_decoder()
        .map_err(|_| NOT_A_PICTURE)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MOST_POINTS || decoder.total_bytes() > MOST_BYTES {
        return Err(TOO_LARGE);
    }
    // The API turns only a JPEG, and the square is measured on the photo as it has it.
    // A WebP is written again as it's seen.
    let turned = match format {
        ImageFormat::Png => Orientation::NoTransforms,
        _ => decoder.orientation().unwrap_or(Orientation::NoTransforms),
    };
    let image = DynamicImage::from_decoder(decoder).map_err(|_| NOT_A_PICTURE)?;
    let (kind, redrawn) = match format {
        ImageFormat::Png => (FileKind::Png, None),
        ImageFormat::Jpeg => (FileKind::Jpeg, None),
        _ => {
            let mut upright = image.clone();
            upright.apply_orientation(turned);
            let (kind, bytes) = written_again(upright)?;
            (kind, Some(bytes))
        }
    };
    let (short, long) = (width.min(height), width.max(height));
    let part = (f64::from(SHOWN) / f64::from(short)).min(f64::from(LONGEST) / f64::from(long));
    // Smaller first: turning it is then quick.
    let mut shown = if part < 1.0 {
        let side = |side: u32| ((f64::from(side) * part) as u32).max(1);
        image.thumbnail_exact(side(width), side(height))
    } else {
        image
    };
    shown.apply_orientation(turned);
    let lying = matches!(
        turned,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let (width, height) = if lying { (height, width) } else { (width, height) };
    Ok(Opened {
        kind,
        redrawn,
        size: Photo { width, height },
        shown: points(shown),
    })
}

/// As the API takes one: a JPEG, or a PNG when something can be seen through it.
fn written_again(image: DynamicImage) -> Result<(FileKind, Vec<u8>), &'static str> {
    let mut bytes = Cursor::new(Vec::new());
    let clear = image.color().has_alpha() && image.to_rgba8().pixels().any(|point| point.0[3] < u8::MAX);
    let (kind, written) = if clear {
        (FileKind::Png, image.write_to(&mut bytes, ImageFormat::Png))
    } else {
        let encoder = JpegEncoder::new_with_quality(&mut bytes, GOOD);
        (FileKind::Jpeg, image.into_rgb8().write_with_encoder(encoder))
    };
    written.map_err(|_| NOT_READ)?;
    let bytes = bytes.into_inner();
    // The API would refuse it.
    if bytes.len() as u64 > LARGEST_FILE {
        return Err(TOO_LARGE);
    }
    Ok((kind, bytes))
}

/// The part of a photo that a frame holds, as large as it's drawn at most. Of a banner, only what's in sight: the web's
/// is a little taller.
pub fn cut(shown: &Picture, size: Photo, crop: Crop, most: [u32; 2]) -> Option<Picture> {
    let part = f64::from(shown.width()) / f64::from(size.width);
    let on = |at: u32| f64::from(at) * part;
    let seen = on(crop.w) * f64::from(most[1]) / f64::from(most[0]);
    let above = (on(crop.h) - seen).max(0.0) / 2.0;
    let left = (on(crop.x).round() as u32).min(shown.width() - 1);
    let top = ((on(crop.y) + above).round() as u32).min(shown.height() - 1);
    let wide = (on(crop.w).round() as u32).clamp(1, shown.width() - left);
    let tall = (seen.round() as u32).clamp(1, shown.height() - top);
    // Only the part itself is copied, and a library that's always built to be fast makes it smaller: this runs at every
    // move of the mouse.
    let mut held = Vec::with_capacity((wide * tall * 4) as usize);
    for y in top..top + tall {
        let from = (y * shown.width() + left) as usize * 4;
        held.extend_from_slice(&shown.as_bytes()[from..from + wide as usize * 4]);
    }
    if wide <= most[0] {
        return Some(SharedPixelBuffer::clone_from_slice(&held, wide, tall));
    }
    // Its colours are already dimmed where it can be seen through.
    let held = DynamicImage::ImageRgba8(RgbaImage::from_raw(wide, tall, held)?);
    let made = held.thumbnail_exact(most[0], most[1]);
    Some(SharedPixelBuffer::clone_from_slice(
        made.as_bytes(),
        most[0],
        most[1],
    ))
}

/// As the window draws them: where it can be seen through, the colours are dimmed.
pub fn points(image: DynamicImage) -> Picture {
    let mut image = image.into_rgba8();
    for point in image.pixels_mut() {
        let [r, g, b, a] = point.0;
        let part = |part: u8| (u16::from(part) * u16::from(a) / 255) as u8;
        point.0 = [part(r), part(g), part(b), a];
    }
    SharedPixelBuffer::clone_from_slice(image.as_raw(), image.width(), image.height())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// Red at the left and blue at the right.
    fn halves(width: u32, height: u32) -> DynamicImage {
        RgbImage::from_fn(width, height, |x, _| {
            Rgb(if x * 2 < width { [255, 0, 0] } else { [0, 0, 255] })
        })
        .into()
    }

    fn encoded(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    /// The same JPEG, as from a camera that was held on its side.
    fn on_its_side(jpeg: &[u8]) -> Vec<u8> {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
        let mut whole = jpeg[..2].to_vec();
        whole.extend([0xff, 0xe1]);
        whole.extend((exif.len() as u16 + 2).to_be_bytes());
        whole.append(&mut exif);
        whole.extend(&jpeg[2..]);
        whole
    }

    #[test]
    fn a_big_photo_is_shown_smaller_and_keeps_its_own_size() {
        let opened = open(&encoded(&halves(3000, 1500), ImageFormat::Jpeg)).unwrap();
        assert_eq!(
            (opened.kind, opened.size),
            (
                FileKind::Jpeg,
                Photo {
                    width: 3000,
                    height: 1500
                }
            )
        );
        assert_eq!((opened.shown.width(), opened.shown.height()), (2048, 1024));
        // A square of its right half is all blue.
        let crop = Crop {
            x: 1500,
            y: 0,
            w: 1500,
            h: 1500,
        };
        let face = cut(&opened.shown, opened.size, crop, FACE).unwrap();
        assert_eq!([face.width(), face.height()], FACE);
        assert!(face.as_slice().iter().all(|point| point.b > 200 && point.r < 60));
        let banner = Crop {
            x: 0,
            y: 0,
            w: 3000,
            h: 1000,
        };
        let banner = cut(&opened.shown, opened.size, banner, BANNER).unwrap();
        assert_eq!((banner.width(), banner.height()), (880, 264));
    }

    #[test]
    fn a_long_one_fits_the_graphics_card_and_a_claimed_size_isnt_believed() {
        let opened = open(&encoded(&halves(20_000, 10), ImageFormat::Png)).unwrap();
        assert_eq!((opened.shown.width(), opened.shown.height()), (LONGEST, 4));
        assert_eq!(opened.size.width, 20_000);
        // The same file, saying it's 60 000 by 60 000.
        let mut png = encoded(&halves(20, 20), ImageFormat::Png);
        png[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
        let sum = !png[12..29].iter().fold(!0u32, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
                (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
            })
        });
        png[29..33].copy_from_slice(&sum.to_be_bytes());
        assert_eq!(open(&png).err(), Some(TOO_LARGE));
    }

    #[test]
    fn a_photo_taken_on_its_side_stands_upright() {
        let opened = open(&on_its_side(&encoded(&halves(200, 100), ImageFormat::Jpeg))).unwrap();
        assert_eq!(
            opened.size,
            Photo {
                width: 100,
                height: 200
            }
        );
        let first = opened.shown.as_slice()[0];
        let last = *opened.shown.as_slice().last().unwrap();
        assert!(first.r > 200 && last.b > 200, "its left is at the top");
    }

    /// The same WebP, as from a camera that was held on its side. This app writes only the simple kind.
    fn webp_on_its_side(image: &DynamicImage) -> Vec<u8> {
        let simple = encoded(image, ImageFormat::WebP);
        let exif = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let part = |name: &[u8], data: &[u8]| {
            let mut part = name.to_vec();
            part.extend((data.len() as u32).to_le_bytes());
            part.extend(data);
            part
        };
        let mut sides = vec![0x08, 0, 0, 0];
        for side in [image.width(), image.height()] {
            sides.extend(&(side - 1).to_le_bytes()[..3]);
        }
        let mut inside = b"WEBP".to_vec();
        inside.extend(part(b"VP8X", &sides));
        inside.extend(&simple[12..]);
        inside.extend(part(b"EXIF", exif));
        part(b"RIFF", &inside)
    }

    #[test]
    fn a_webp_is_written_again_as_what_the_api_takes() {
        let whole = open(&encoded(&halves(300, 150), ImageFormat::WebP)).unwrap();
        assert_eq!(whole.kind, FileKind::Jpeg);
        let sent = image::load_from_memory_with_format(&whole.redrawn.unwrap(), ImageFormat::Jpeg).unwrap();
        assert_eq!((sent.width(), sent.height()), (300, 150));
        assert_eq!((whole.size.width, whole.shown.width()), (300, 300));
        assert!(sent.to_rgb8()[(10, 10)].0[0] > 200 && sent.to_rgb8()[(290, 10)].0[2] > 200);

        // One that can be seen through stays so.
        let mut clear = halves(20, 10).into_rgba8();
        clear[(3, 3)].0[3] = 0;
        let opened = open(&encoded(&clear.into(), ImageFormat::WebP)).unwrap();
        assert_eq!(opened.kind, FileKind::Png);
        let sent = image::load_from_memory_with_format(&opened.redrawn.unwrap(), ImageFormat::Png).unwrap();
        assert_eq!(
            (sent.to_rgba8()[(3, 3)].0[3], sent.to_rgba8()[(4, 3)].0[3]),
            (0, 255)
        );

        // What the API takes is sent as it is.
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            assert_eq!(open(&encoded(&halves(20, 10), format)).unwrap().redrawn, None);
        }
    }

    #[test]
    fn a_webp_taken_on_its_side_is_sent_upright() {
        let opened = open(&webp_on_its_side(&halves(200, 100))).unwrap();
        assert_eq!((opened.size.width, opened.size.height), (100, 200));
        let sent = image::load_from_memory(&opened.redrawn.unwrap()).unwrap();
        assert_eq!((sent.width(), sent.height()), (100, 200));
        assert!(sent.to_rgb8()[(50, 5)].0[0] > 200, "its left is at the top");
        assert!(opened.shown.as_slice()[0].r > 200);
    }

    /// A panic in any thread would end the program.
    #[test]
    fn a_broken_webp_is_only_refused() {
        let whole = webp_on_its_side(&DynamicImage::from(RgbImage::from_fn(24, 16, |x, y| {
            Rgb([(x * 37 % 256) as u8, (y * 91 % 256) as u8, (x * y % 256) as u8])
        })));
        assert!(open(&whole).is_ok());
        for end in 0..whole.len() {
            let _ = open(&whole[..end]);
        }
        for at in 0..whole.len() {
            for other in [0x00, 0x7f, 0xff, whole[at] ^ 0x01, whole[at] ^ 0x80] {
                let mut broken = whole.clone();
                broken[at] = other;
                let _ = open(&broken);
            }
        }
        assert_eq!(open(&whole[..60]).err(), Some(NOT_A_PICTURE));
        assert_eq!(open(b"RIFF\x04\0\0\0WEBP").err(), Some(NOT_A_PICTURE));
        // It says it's 16 384 by 16 384, more than any photo may have.
        let mut huge = whole;
        huge[24..30].fill(0xff);
        huge[26] = 0x00;
        huge[29] = 0x00;
        huge[25] = 0x3f;
        huge[28] = 0x3f;
        assert_eq!(open(&huge).err(), Some(TOO_LARGE));
    }

    #[test]
    fn whats_no_picture_is_told_by_whats_in_it() {
        let png = encoded(&halves(20, 20), ImageFormat::Png);
        assert_eq!(open(&png).unwrap().kind, FileKind::Png);
        for wrong in [&b""[..], b"GIF89a", b"<svg/>", &png[..40]] {
            assert_eq!(open(wrong).err(), Some(NOT_A_PICTURE));
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("photo.png");
        assert_eq!(file(&path), Err(NOT_READ));
        std::fs::write(&path, vec![0; LARGEST_FILE as usize]).unwrap();
        assert_eq!(file(&path).unwrap().len() as u64, LARGEST_FILE);
        std::fs::write(&path, vec![0; LARGEST_FILE as usize + 1]).unwrap();
        assert_eq!(file(&path), Err(TOO_BIG));
    }
}
