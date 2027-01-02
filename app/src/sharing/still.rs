//! A small picture of what I share, for Home: made of the one that's being sent, and never of a look of its own.
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use xove_core::stills::LARGEST;
use xove_share::Small;

/// The best one that's small enough. Nearly always the first is.
const QUALITIES: [u8; 3] = [80, 60, 35];

pub fn jpeg(small: &Small) -> Option<Vec<u8>> {
    let colours: Vec<u8> = small
        .points
        .iter()
        .flat_map(|[red, green, blue, _]| [*red, *green, *blue])
        .collect();
    QUALITIES.into_iter().find_map(|quality| {
        let mut file = Vec::new();
        JpegEncoder::new_with_quality(&mut file, quality)
            .encode(&colours, small.width, small.height, ExtendedColorType::Rgb8)
            .ok()?;
        (file.len() <= LARGEST).then_some(file)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_a_jpeg_of_its_own_shape_that_the_api_takes() {
        // Nothing is harder to make small than a picture with no order in it.
        let mut seed = 7_u32;
        let mut any = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for (width, height) in [(640, 360), (360, 640), (640, 640)] {
            let points = (0..width * height).map(|_| [any(), any(), any(), 255]);
            let small = Small {
                width,
                height,
                points: points.collect(),
            };
            let file = jpeg(&small).unwrap();
            assert!(file.len() <= LARGEST, "{width} × {height}: {}", file.len());
            let read = image::load_from_memory_with_format(&file, image::ImageFormat::Jpeg).unwrap();
            assert_eq!((read.width(), read.height()), (width, height));
        }
    }
}
