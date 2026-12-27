//! What a crash was, and the small file that keeps it on this PC. It's never sent.
use std::{fs, io, path::Path};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// Longer than any error needs, and short enough that nothing else fits.
const LONGEST: usize = 300;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Crash {
    /// In the error's own words. Our errors never have a name, a message or a session in them.
    pub error: Option<String>,
    /// The place in the code, when it could still be said.
    pub place: Option<String>,
    /// How Windows says the program ended.
    pub code: u32,
}

impl Crash {
    /// The file's text.
    fn text(&self, when: &str) -> String {
        let error = self.error.as_deref().unwrap_or("Windows ended it");
        let place = self.place.as_deref().unwrap_or("not known");
        format!(
            "Xovê {}\r\nWhen: {when}\r\nError: {}\r\nWhere: {}\r\nCode: 0x{:08X}\r\n",
            env!("CARGO_PKG_VERSION"),
            cut(error),
            cut(place),
            self.code
        )
    }

    /// In place of the last one.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, self.text(&now()))
    }
}

fn cut(text: &str) -> String {
    text.chars().take(LONGEST).collect()
}

/// A place in the code without the folders of the PC it was built on: `app/src/main.rs`.
pub fn short(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let source = parts
        .iter()
        .rposition(|part| *part == "src")
        .unwrap_or(parts.len() - 1);
    parts[source.saturating_sub(1)..].join("/")
}

/// By this PC's clock.
fn now() -> String {
    // SAFETY: plain numbers, all of which can be 0, that Windows fills in.
    let t = unsafe {
        let mut time = std::mem::zeroed();
        GetLocalTime(&mut time);
        time
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_has_what_happened_and_nothing_else() {
        let crash = Crash {
            error: Some("no more seats".into()),
            place: Some("app/src/main.rs:12".into()),
            code: 0xE058_4F56,
        };
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            crash.text("2026-12-27 14:03:22"),
            format!(
                "Xovê {version}\r\nWhen: 2026-12-27 14:03:22\r\nError: no more seats\r\n\
                 Where: app/src/main.rs:12\r\nCode: 0xE0584F56\r\n"
            )
        );
        let sudden = Crash {
            code: 0xC000_0409,
            ..Crash::default()
        };
        assert_eq!(
            sudden.text("now").lines().skip(2).collect::<Vec<_>>(),
            ["Error: Windows ended it", "Where: not known", "Code: 0xC0000409"]
        );
    }

    #[test]
    fn a_long_error_is_cut() {
        let crash = Crash {
            error: Some("é".repeat(5000)),
            ..Crash::default()
        };
        assert!(crash.text("now").chars().count() < LONGEST + 150);
    }

    #[test]
    fn a_place_says_nothing_of_the_pc_it_was_built_on() {
        for (path, is) in [
            ("app/src/main.rs", "app/src/main.rs"),
            (
                r"C:\Users\Ana\.cargo\registry\src\index-1\some-1.0\src\a\b.rs",
                "some-1.0/src/a/b.rs",
            ),
            ("/rustc/abc/library/core/src/option.rs", "core/src/option.rs"),
            (r"C:\Users\Ana\out\made.rs", "out/made.rs"),
            ("made.rs", "made.rs"),
        ] {
            assert_eq!(short(path), is);
        }
    }

    #[test]
    fn the_next_crash_takes_the_place_of_the_last() {
        let folder = Path::new(env!("OUT_DIR")).join("crash-test");
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("crash.txt");
        let crash = |error: &str| Crash {
            error: Some(error.into()),
            ..Crash::default()
        };
        crash("the first, and a long one").write(&file).unwrap();
        crash("second").write(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("Error: second") && !text.contains("first"));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }
}
