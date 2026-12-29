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
fn the_cloth_leaves_the_middle_quiet_and_takes_the_banners_colours() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let status = Command::new(env!("CARGO_BIN_EXE_pieces"))
        .arg("--pictures")
        .arg(folder)
        .arg("first")
        .status()
        .unwrap();
    assert!(status.success());

    let calm = Picture::open(&folder.join("first.png"));
    assert!(
        stands_out(&calm.strip([0.02, 0.2], [0.2, 0.8])) >= 15,
        "no cloth at the left"
    );
    // Beside the logo, and under the last piece.
    for (across, down) in [([0.42, 0.47], [0.3, 0.37]), ([0.42, 0.58], [0.75, 0.76])] {
        assert!(stands_out(&calm.strip(across, down)) <= 8, "cloth near the words");
    }

    // The banner is purple at the left and coral at the right.
    let person = Picture::open(&folder.join("first-person.png"));
    let sum = |across: [f32; 2], one: usize| {
        let strip = person.strip(across, [0.2, 0.8]);
        strip.iter().map(|colour| u32::from(colour[one])).sum::<u32>()
    };
    let (left, right) = ([0.02, 0.25], [0.75, 0.98]);
    assert!(sum(left, 2) > sum(left, 0), "no purple at the left");
    assert!(sum(right, 0) > sum(right, 2), "no coral at the right");
}
