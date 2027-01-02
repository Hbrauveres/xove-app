//! What's kept about the tray, on this PC, in a small file beside the one with the window's place.
use crate::place;
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use xove_core::tray::{Said, asks_in};

/// As it is for someone who never chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Written {
    close_to_tray: bool,
    /// Windows said it already.
    said_running: bool,
    said_still_in: bool,
    /// When the window was last open, in seconds since 1970. 0: it isn't known.
    seen: u64,
}

impl Default for Written {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            said_running: false,
            said_still_in: false,
            seen: 0,
        }
    }
}

pub struct Kept {
    file: Option<PathBuf>,
    now: Cell<Written>,
}

impl Kept {
    /// In this folder. Without one, or with a file that can't be read, it's as if nothing was ever kept.
    pub fn of(folder: Option<&Path>) -> Self {
        let file = folder.map(|folder| folder.join("tray.json"));
        let written = file.as_ref().and_then(|file| fs::read(file).ok());
        let now = written.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            file,
            now: Cell::new(now.unwrap_or_default()),
        }
    }

    fn change(&self, to: impl Fn(&mut Written)) {
        let mut now = self.now.get();
        to(&mut now);
        if now == self.now.replace(now) {
            return;
        }
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &now)
        {
            eprintln!("What's kept about the tray wasn't saved: {error}");
        }
    }

    pub fn closes_to_tray(&self) -> bool {
        self.now.get().close_to_tray
    }

    pub fn close_to_tray(&self, yes: bool) {
        self.change(|now| now.close_to_tray = yes);
    }

    pub fn said(&self) -> Said {
        let Written {
            said_running: running,
            said_still_in: still_in,
            ..
        } = self.now.get();
        Said { running, still_in }
    }

    pub fn say(&self, Said { running, still_in }: Said) {
        self.change(|now| {
            now.said_running |= running;
            now.said_still_in |= still_in;
        });
    }

    /// The window is open now.
    pub fn seen(&self, at: SystemTime) {
        let at = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        self.change(|now| now.seen = at);
    }

    /// It hasn't been for so long that whoever is there says who they are first.
    pub fn is_long_ago(&self, at: SystemTime) -> bool {
        let seen = Some(self.now.get().seen).filter(|seen| *seen > 0);
        let seen = seen.and_then(|seen| UNIX_EPOCH.checked_add(Duration::from_secs(seen)));
        asks_in(seen, at) == Some(Duration::ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_chosen_and_said_is_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let kept = || Kept::of(Some(folder.path()));
        assert!(kept().closes_to_tray(), "on at first");
        assert_eq!(kept().said(), Said::default());
        kept().close_to_tray(false);
        kept().say(Said {
            running: true,
            still_in: false,
        });
        kept().say(Said::default());
        assert!(!kept().closes_to_tray());
        let said = Said {
            running: true,
            still_in: false,
        };
        assert_eq!(kept().said(), said);
        fs::write(folder.path().join("tray.json"), "broken").unwrap();
        assert!(kept().closes_to_tray());
    }

    #[test]
    fn three_days_without_the_window_is_long_ago() {
        let folder = tempfile::tempdir().unwrap();
        let day = |day: u64| UNIX_EPOCH + Duration::from_hours(24 * (20_000 + day));
        let kept = || Kept::of(Some(folder.path()));
        assert!(!kept().is_long_ago(day(0)), "it was never open");
        kept().seen(day(0));
        assert!(!kept().is_long_ago(day(2)));
        assert!(kept().is_long_ago(day(3)));
        kept().seen(day(3));
        assert!(!kept().is_long_ago(day(4)));
    }
}
