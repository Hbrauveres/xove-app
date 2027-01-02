//! What a crash was, and the small file that keeps it on this PC. It's never sent.
use crate::log;
use std::{fs, io, path::Path};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use xove_core::{
    log::{Entry, Place, Why},
    since,
};

/// How many crashes the file keeps.
const KEPT: usize = 20;
/// The crashes' own file, in Xovê's folder.
pub const FILE: &str = "crash.txt";
/// How the log says one, and how many of its lines go with it: some minutes of a share that doesn't go well.
const CRASHED: &str = " Xovê crashed: ";
const BEFORE: usize = 200;
const AFTER: usize = 50;
/// The error of a crash that said nothing.
const ENDED: &str = "Windows ended it";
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
        let error = self.error.as_deref().unwrap_or(ENDED);
        let place = self.place.as_deref().unwrap_or("not known");
        format!(
            "Xovê {}\r\nWhen: {when}\r\nError: {}\r\nWhere: {}\r\nCode: 0x{:08X}\r\n",
            env!("CARGO_PKG_VERSION"),
            cut(error),
            cut(place),
            self.code
        )
    }

    /// What the crash screen copies: the last one that's kept, or this one when none could be.
    pub fn copied(&self, folder: Option<&Path>) -> String {
        folder
            .and_then(copied)
            .unwrap_or_else(|| to_hand_over(&self.text(&now())))
    }

    /// For the log, which a person may hand over: only what's known of it.
    pub fn entry(&self) -> Entry {
        Entry::Crashed {
            code: self.code,
            place: Place::of(self.place.as_deref().unwrap_or_default()),
            why: self.error.as_deref().map_or(Why::ours(ENDED), Why::of),
        }
    }

    /// After the ones before it, leaving out the oldest.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let before = fs::read(file).unwrap_or_default();
        let before = String::from_utf8_lossy(&before);
        let before: Vec<&str> = before
            .split("\r\n\r\n")
            .filter(|one| !one.trim().is_empty())
            .collect();
        let mut all: String = before[before.len().saturating_sub(KEPT - 1)..]
            .iter()
            .map(|one| format!("{}\r\n\r\n", one.trim_end()))
            .collect();
        all.push_str(&self.text(&now()));
        fs::write(file, all)
    }
}

/// The last crash in this folder and what the log says around it, for whoever helps. Nothing when there was none. It reads
/// files: not for the window's thread.
pub fn copied(folder: &Path) -> Option<String> {
    let crash = to_hand_over(&last(folder)?);
    let around = around(&log::text(folder));
    Some(if around.is_empty() {
        crash
    } else {
        format!("{crash}\r\n{around}")
    })
}

/// When the last one was, in words: "1 January, 21:07".
pub fn last_was(folder: &Path) -> Option<String> {
    let last = last(folder)?;
    let when = last.lines().find_map(|line| line.strip_prefix("When: "))?;
    since::recorded(when, &now())
}

fn last(folder: &Path) -> Option<String> {
    let kept = fs::read(folder.join(FILE)).ok()?;
    let kept = String::from_utf8_lossy(&kept);
    let mut all = kept.rsplit("\r\n\r\n").map(str::trim_end);
    all.find(|one| !one.is_empty()).map(|one| format!("{one}\r\n"))
}

/// An error's text can have anything in it, such as a folder with its person's name. Only what's known of it is handed over.
fn to_hand_over(crash: &str) -> String {
    let (error, place) = ("\r\nError: ", "\r\nWhere: ");
    let parts = crash
        .split_once(error)
        .and_then(|(before, rest)| Some((before, rest.rsplit_once(place)?)));
    match parts {
        Some((_, (ENDED, _))) | None => crash.to_owned(),
        Some((before, (said, after))) => format!("{before}{error}{}{place}{after}", Why::of(said)),
    }
}

/// The log's last crash, with what came before and after it. The crash before that is usually among them.
fn around(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let Some(crash) = lines.iter().rposition(|line| line.contains(CRASHED)) else {
        return String::new();
    };
    let to = lines.len().min(crash + AFTER + 1);
    lines[crash.saturating_sub(BEFORE)..to]
        .iter()
        .map(|line| format!("{line}\r\n"))
        .collect()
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
pub fn now() -> String {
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
    fn the_log_says_where_and_not_what_was_in_the_error() {
        let crash = Crash {
            error: Some(r#"called `Result::unwrap()` on an `Err` value: "C:\Users\Ana\notes.txt""#.into()),
            place: Some("app/src/main.rs:12".into()),
            code: 0xE058_4F56,
        };
        assert_eq!(
            crash.entry().to_string(),
            "Xovê crashed: 0xE0584F56 at app/src/main.rs:12: called `Result::unwrap()` on an `Err` value"
        );
        let sudden = Crash::default().entry().to_string();
        assert!(
            sudden.ends_with("at a place with no known name: Windows ended it"),
            "{sudden}"
        );
    }

    #[test]
    fn what_is_copied_is_the_crash_and_the_log_around_it() {
        let folder = Path::new(env!("OUT_DIR")).join("crash-copied");
        let _ = fs::remove_dir_all(&folder);
        let crash = |error: &str| Crash {
            error: Some(error.into()),
            place: Some("app/src/main.rs:12".into()),
            code: 1,
        };
        // With no folder, or nothing in it, it's the crash alone.
        for folder in [None, Some(folder.as_path())] {
            let alone = crash("no device").copied(folder);
            assert!(alone.contains("Error: no device\r\n") && alone.ends_with("Code: 0x00000001\r\n"));
        }
        assert_eq!((copied(&folder), last_was(&folder)), (None, None));
        crash("no texture").write(&folder.join(FILE)).unwrap();
        crash("half a picture").write(&folder.join(FILE)).unwrap();
        let line = |second: usize, says: &str| {
            format!("2026-12-27 14:{:02}:{:02} {says}\r\n", second / 60, second % 60)
        };
        let mut log = String::from("Xovê's log, 1\r\n");
        (0..300).for_each(|second| log += &line(second, &format!("before {second}")));
        log += &line(
            300,
            "Xovê crashed: 0x00000001 at app/src/main.rs:12: half a picture",
        );
        (301..400).for_each(|second| log += &line(second, &format!("after {second}")));
        fs::write(folder.join(log::XOVE), log).unwrap();
        fs::write(folder.join("window.json"), "where it was").unwrap();
        let copied = crash("no device").copied(Some(&folder));
        assert_eq!(super::copied(&folder).as_ref(), Some(&copied));
        let [crash, around] = copied.split("\r\n\r\n").collect::<Vec<_>>()[..] else {
            panic!("{copied}");
        };
        assert!(crash.contains("Error: half a picture\r\n") && !crash.contains("no texture"));
        let around: Vec<_> = around.lines().map(|line| &line[TIME..]).collect();
        assert_eq!(around.len(), BEFORE + 1 + AFTER);
        assert_eq!((around[0], around[BEFORE + AFTER]), ("before 100", "after 350"));
        assert!(around[BEFORE].starts_with("Xovê crashed"));
    }

    #[test]
    fn whats_handed_over_has_only_the_known_words_of_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let said = "called `Result::unwrap()` on an `Err` value: \"C:\\Users\\Ana\\notes.txt\"\r\nWhere: Movie night";
        let crash = Crash {
            error: Some(said.into()),
            place: Some("app/src/main.rs:12".into()),
            code: 1,
        };
        crash.write(&folder.path().join(FILE)).unwrap();
        for copied in [crash.copied(None), copied(folder.path()).unwrap()] {
            let lines: Vec<_> = copied.lines().skip(2).collect();
            assert_eq!(
                lines,
                [
                    "Error: called `Result::unwrap()` on an `Err` value",
                    "Where: app/src/main.rs:12",
                    "Code: 0x00000001"
                ]
            );
        }
        assert!(
            Crash::default()
                .copied(None)
                .contains("Error: Windows ended it\r\n")
        );
    }

    #[test]
    fn the_last_ones_time_is_read_from_the_file_whatever_is_after_it() {
        let folder = tempfile::tempdir().unwrap();
        let one = |when: &str| format!("Xovê 0.3.0\r\nWhen: {when}\r\nError: no device\r\n\r\n");
        let year = &now()[..4];
        let all = [one("2026-12-27 14:03:22"), one(&format!("{year}-01-01 21:07:09"))].concat();
        fs::write(folder.path().join(FILE), all).unwrap();
        assert_eq!(last_was(folder.path()).unwrap(), "1 January, 21:07");
        // The everyday log alone is no crash.
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join(log::XOVE), "Xovê's log, 1\r\n").unwrap();
        assert_eq!(last_was(other.path()), None);
    }

    const TIME: usize = "2026-12-27 14:00:00 ".len();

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
    fn the_last_twenty_are_kept_in_order() {
        let folder = Path::new(env!("OUT_DIR")).join("crash-test");
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("crash.txt");
        for number in 1..=22 {
            let error = Some(format!("number {number}"));
            Crash {
                error,
                ..Crash::default()
            }
            .write(&file)
            .unwrap();
        }
        let text = fs::read_to_string(&file).unwrap();
        let errors: Vec<_> = text
            .lines()
            .filter_map(|line| line.strip_prefix("Error: number "))
            .collect();
        let last: Vec<_> = (3..=22).map(|number| number.to_string()).collect();
        assert_eq!(errors, last);
        // One empty line between two.
        assert_eq!(text.split("\r\n\r\n").count(), 20);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }
}
