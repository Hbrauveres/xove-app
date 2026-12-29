//! What sharing did, in a small file on this PC. It's never sent, and has no names: not whose room, nor what's shared.
use crate::crash;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Past this, the older half goes: days of sharing, and still small enough to read.
const MOST: u64 = 256 * 1024;

pub struct Log(Option<PathBuf>);

impl Log {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self(file)
    }

    /// Also in the terminal that opened it.
    pub fn line(&mut self, what: &str) {
        println!("Sharing: {what}");
        // A full disk is no reason to stop sharing.
        if let Some(file) = &self.0 {
            let _ = add(file, &format!("{} {what}\r\n", crash::now()), MOST);
        }
    }
}

fn add(file: &Path, line: &str, most: u64) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(file).is_ok_and(|about| about.len() + line.len() as u64 > most) {
        let all = fs::read(file)?;
        let half = &all[all.len() / 2..];
        // From a whole line on.
        let start = half
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(half.len(), |at| at + 1);
        File::create(file)?.write_all(&half[start..])?;
    }
    let mut end = OpenOptions::new().create(true).append(true).open(file)?;
    end.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_grows_and_keeps_the_newest() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("made").join("sharing.txt");
        for number in 0..200 {
            add(&file, &format!("line {number}\r\n"), 500).unwrap();
            assert!(fs::metadata(&file).unwrap().len() <= 500);
        }
        let all = fs::read_to_string(&file).unwrap();
        assert!(all.ends_with("line 198\r\nline 199\r\n"));
        assert!(all.lines().all(|line| line.starts_with("line ")), "{all}");
    }
}
