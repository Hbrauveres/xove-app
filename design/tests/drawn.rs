//! What only the real drawing engine can show, read from the pictures of `pieces --pictures`. It needs a graphics card
//! and a screen, so it's run by hand: `./run test -- --ignored`.
use std::{fs::File, io::BufReader, path::Path, process::Command};

struct Picture {
    wide: usize,
    colours: Vec<[u8; 3]>,
}

impl Picture {
    fn open(path: &Path) -> Self {
        let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
            .read_info()
            .unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        Self {
            wide: info.width as usize,
            colours: bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|[r, g, b, _]| [*r, *g, *b])
                .collect(),
        }
    }

    /// A strip of the picture, from parts of its width and height.
    fn strip(&self, across: [f32; 2], down: [f32; 2]) -> Vec<[u8; 3]> {
        let tall = self.colours.len() / self.wide;
        let columns = part(across, self.wide);
        part(down, tall)
            .flat_map(|row| self.colours[row * self.wide..][columns.clone()].iter().copied())
            .collect()
    }
}

fn part([from, to]: [f32; 2], of: usize) -> std::ops::Range<usize> {
    (from * of as f32) as usize..(to * of as f32) as usize
}

/// How much the brightest point stands out from the darkest.
fn stands_out(strip: &[[u8; 3]]) -> u8 {
    let green = strip.iter().map(|colour| colour[1]);
    green.clone().max().unwrap() - green.min().unwrap()
}

#[test]
#[ignore = "needs a graphics card and a screen"]
fn the_card_hides_the_dots_and_its_light_is_even() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let status = Command::new(env!("CARGO_BIN_EXE_pieces"))
        .arg("--pictures")
        .arg(folder)
        .arg("card")
        .status()
        .unwrap();
    assert!(status.success());

    // Beside the card's mark: with room for a whole square of the dots' grid, so one is always there to be seen.
    let beside_the_mark = ([0.435, 0.61], [0.275, 0.36]);
    let plain = Picture::open(&folder.join("card.png"));
    assert!(
        stands_out(&plain.strip([0.1, 0.3], [0.4, 0.6])) >= 8,
        "no dots beside the card"
    );
    assert!(
        stands_out(&plain.strip(beside_the_mark.0, beside_the_mark.1)) <= 1,
        "dots inside the card"
    );

    // Under the banner, the strip at the left of what the card holds, as wide as its padding.
    let inside = [0.381, 0.399];
    let lit = Picture::open(&folder.join("card-person.png"));
    let left = lit.strip(inside, [0.41, 0.43]);
    let right = lit.strip([0.601, 0.618], [0.41, 0.43]);
    let more = |strip: &[[u8; 3]], one: usize, other: usize| {
        strip.iter().all(|colour| colour[one] >= colour[other] + 5)
    };
    // The banner is purple at the left and coral at the right.
    assert!(more(&left, 2, 1), "no purple at the left: {:?}", left[0]);
    assert!(more(&right, 0, 1), "no coral at the right: {:?}", right[0]);
    let under = lit.strip(inside, [0.62, 0.66]);
    assert!(!more(&under, 2, 1), "the light goes too far down: {:?}", under[0]);

    // As far from the card's edge, its light is as bright beside the corner as along the side.
    let bright = |across: f32, down: f32| {
        let (across, down) = (across / 1920.0, down / 1080.0);
        let strip = lit.strip([across - 0.0016, across + 0.0016], [down - 0.0028, down + 0.0028]);
        strip.iter().map(|colour| u32::from(colour[0])).sum::<u32>() / strip.len() as u32
    };
    let (corner, side) = (bright(1192.7, 262.3), bright(1205.0, 344.0));
    assert!(
        corner.abs_diff(side) <= 6,
        "the corner is at {corner} and the side at {side}"
    );
}
