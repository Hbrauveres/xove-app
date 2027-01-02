//! A small picture of what I share, for Home: made of the one that's being sent, and never of a look of its own.
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use xove_core::stills::LARGEST;
use xove_share::Small;

/// The best one that's small enough. Nearly always the first is.
const QUALITIES: [u8; 4] = [80, 60, 35, 15];

pub fn jpeg(small: &Small) -> Option<Vec<u8>> {
    let points = small.points.as_chunks::<4>().0;
    let colours: Vec<u8> = points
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
            let points = (0..width * height).flat_map(|_| [any(), any(), any(), 255]);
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

    /// How many pictures of a window of its own come in a second, with none of these made and with far more than ever
    /// are. By hand: it prints both, and how long one takes.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a graphics card and a desk"]
    async fn making_one_doesnt_slow_what_is_captured() {
        use std::time::{Duration, Instant};
        use xove_core::{
            sharing::{Choice, Limits},
            stills::LONGEST,
        };
        use xove_share::{
            Share,
            testing::{pressed, window::TestWindow},
        };
        let window = TestWindow::open(1280, 720);
        let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut came = Vec::new();
        for made in [0, 2, 0, 2, 0, 2] {
            share.report();
            let (from, mut took) = (Instant::now(), Vec::new());
            while from.elapsed() < Duration::from_secs(5) {
                if made > 0 {
                    let one = Instant::now();
                    let small = share.small((LONGEST, LONGEST)).await.unwrap();
                    let read = one.elapsed();
                    let size = jpeg(&small).unwrap().len();
                    took.push((read, one.elapsed(), size));
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            let each = f64::from(share.report().captured) / from.elapsed().as_secs_f64();
            println!(
                "{made} a second: {each:.1} pictures a second came; to read one, in all, bytes: {took:.1?}"
            );
            came.push(each);
        }
        let of = |first: usize| came.iter().skip(first).step_by(2).sum::<f64>() / 3.0;
        assert!(of(1) > 0.95 * of(0), "{came:?}");
    }
}
