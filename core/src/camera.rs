//! My camera: which of its pictures are taken, and why there may be none. Opening one is `share`'s.
use crate::sharing::{Choice, Limits, Mode, Quality};

/// The track it's sent as. There's one, whoever watches: it's small already.
pub const CAMERA: &str = "camera";

/// How it's sent: the best the API takes of a camera.
pub const SENT: Choice = Choice {
    quality: Quality::Half,
    sixty: false,
    mode: Mode::Smooth,
};

/// The usual limit, in bits a second, when the site says none.
const USUAL: u32 = 4_000_000;

/// From the site's words, such as `720p:4,480p:2`. A site that has only the small one gets the same picture within that
/// one's limit.
pub(crate) fn limits(words: &str) -> Limits {
    let named = |wanted: &str| {
        let mut parts = words.split(',').filter_map(|part| part.trim().split_once(':'));
        let (_, most) = parts.find(|(name, _)| name.trim() == wanted)?;
        let most = most.trim().parse::<f64>().ok();
        most.filter(|most| (0.1..=50.0).contains(most))
            .map(|most| (most * 1e6) as u32)
    };
    let most = named("720p").or_else(|| named("480p")).unwrap_or(USUAL);
    Limits {
        full: most,
        half: most,
    }
}

/// Why my camera isn't on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoCamera {
    /// This PC has none.
    None,
    /// Another program has it, and doesn't share it.
    Taken,
    /// Windows' privacy settings don't let programs have it.
    Blocked,
    /// It was unplugged.
    Gone,
    Failed(String),
}

/// For the log: what a person reads is the window's.
impl std::fmt::Display for NoCamera {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "there's no such camera",
            Self::Taken => "another program has the camera",
            Self::Blocked => "Windows' privacy settings block it",
            Self::Gone => "the camera was unplugged",
            Self::Failed(why) => why,
        })
    }
}

impl std::error::Error for NoCamera {}

impl NoCamera {
    /// From Windows' answer. `was_on`: it had given a picture already.
    pub fn from_code(code: i32, was_on: bool, why: String) -> Self {
        match code as u32 {
            // E_ACCESSDENIED
            0x8007_0005 => Self::Blocked,
            // A sharing violation, one that's busy, and Media Foundation's for a camera that can't start because someone
            // has it, or that was taken from us.
            0x8007_0020 | 0x8007_00AA | 0xC00D_3704 | 0xC00D_3EA3 => Self::Taken,
            // MF_E_NO_CAPTURE_DEVICES_AVAILABLE
            0xC00D_ABE0 => Self::None,
            // MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, ERROR_DEVICE_NOT_CONNECTED and ERROR_GEN_FAILURE, which some give
            // when they're pulled out. Before the first picture they say only that it didn't work.
            0xC00D_3EA2 | 0x8007_048F | 0x8007_001F if was_on => Self::Gone,
            _ => Self::Failed(why),
        }
    }
}

/// One of the shapes a camera can give its pictures in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Each picture is a JPEG, which the processor has to open.
    pub packed: bool,
}

/// The one to ask for: enough for what's sent, with as little as possible to do for each picture.
pub fn best(shapes: &[Shape]) -> Option<usize> {
    let cost = |shape: &Shape| {
        // Whole pictures a second: some say 29.97.
        let slow = (30.0 - shape.fps.round()).max(0.0) as u32;
        let small = 720u32.saturating_sub(shape.height) + 1280u32.saturating_sub(shape.width) / 2;
        let large = shape.height.saturating_sub(720) + shape.width.saturating_sub(1280) / 2;
        let fast = (shape.fps.round() - 30.0).max(0.0) as u32;
        // Fifteen pictures a second in 720p are worse than thirty in 480p.
        (slow * 40 + small, shape.packed, large, fast)
    };
    (0..shapes.len()).min_by_key(|at| cost(&shapes[*at]))
}

/// Copies a picture as Windows gives it, blue, green, red and a byte that says nothing, into one with its rows from the
/// top and nothing clear in it. With a `stride` below zero its rows come from the bottom. False when it isn't all there.
pub fn upright(from: &[u8], stride: i32, (width, height): (u32, u32), onto: &mut Vec<u8>) -> bool {
    let (row, rows, pitch) = (
        width as usize * 4,
        height as usize,
        stride.unsigned_abs() as usize,
    );
    if row == 0 || rows == 0 || pitch < row || from.len() < pitch * (rows - 1) + row {
        return false;
    }
    onto.clear();
    onto.reserve(row * rows);
    for at in 0..rows {
        let at = if stride < 0 { rows - 1 - at } else { at };
        onto.extend_from_slice(&from[at * pitch..][..row]);
    }
    onto.as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|point| point[3] = 255);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_at_720p_and_30_within_the_sites_limit() {
        let sent = |words| {
            let copy = SENT.main(limits(words));
            (copy.width, copy.height, copy.fps, copy.limit)
        };
        assert_eq!(sent("720p:2.5,480p:1"), (1280, 720, 30, 2_500_000));
        assert_eq!(sent("480p:1"), (1280, 720, 30, 1_000_000));
        for words in ["", "720p", "720p:lots", "1080p:9", "720p:9000"] {
            assert_eq!(sent(words), (1280, 720, 30, USUAL), "{words}");
        }
    }

    #[test]
    fn each_reason_is_told_apart() {
        let of = |code: u32, was_on| NoCamera::from_code(code as i32, was_on, "why".into());
        let failed = NoCamera::Failed("why".into());
        assert_eq!(of(0x8007_0005, false), NoCamera::Blocked);
        for code in [0x8007_0020, 0x8007_00AA, 0xC00D_3704, 0xC00D_3EA3] {
            assert_eq!(of(code, false), NoCamera::Taken);
            assert_eq!(of(code, true), NoCamera::Taken);
        }
        assert_eq!(of(0xC00D_3EA2, true), NoCamera::Gone);
        assert_eq!(of(0xC00D_3EA2, false), failed);
        assert_eq!(of(0x8000_4005, true), failed);
    }

    #[test]
    fn the_shape_that_asks_for_least_and_is_enough_is_taken() {
        let shape = |width, height, fps, packed| Shape {
            width,
            height,
            fps,
            packed,
        };
        let taken = |shapes: &[Shape]| best(shapes).map(|at| shapes[at]);
        let usual = [
            shape(640, 480, 30.0, false),
            shape(1280, 720, 10.0, false),
            shape(1920, 1080, 30.0, true),
            shape(1280, 720, 60.0, true),
            shape(1280, 720, 29.97, true),
        ];
        assert_eq!(taken(&usual), Some(usual[4]));
        let better = [usual[4], shape(1280, 720, 30.0, false)];
        assert_eq!(taken(&better), Some(better[1]));
        // An old one: more pictures rather than bigger ones.
        assert_eq!(taken(&usual[..2]), Some(usual[0]));
        assert_eq!(taken(&usual[..3]), Some(usual[2]));
        assert_eq!(taken(&[]), None);
    }

    #[test]
    fn a_picture_is_turned_the_right_way_up_and_isnt_clear() {
        // Two points wide, two rows, and four bytes of nothing after each.
        let from = [1, 1, 1, 0, 2, 2, 2, 0, 9, 9, 9, 9, 3, 3, 3, 0, 4, 4, 4, 0];
        let mut onto = vec![7; 3];
        assert!(upright(&from, 12, (2, 2), &mut onto));
        assert_eq!(onto, [1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255]);
        assert!(upright(&from, -12, (2, 2), &mut onto));
        assert_eq!(onto, [3, 3, 3, 255, 4, 4, 4, 255, 1, 1, 1, 255, 2, 2, 2, 255]);
        assert!(!upright(&from, 12, (2, 3), &mut onto), "it's cut");
        assert!(!upright(&from, 4, (2, 2), &mut onto));
        assert!(!upright(&[], 0, (0, 0), &mut onto));
    }
}
