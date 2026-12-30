//! The multi-view I chose in each room. It stays on this PC, in a small file beside the settings.
use super::{id, which};
use crate::place;
use std::{collections::BTreeMap, fs, path::PathBuf};
use xove_core::view::Which;

/// Whose, in which room, and the streams in their order: "BIA screen".
type All = BTreeMap<String, BTreeMap<String, Vec<String>>>;

#[derive(Default)]
pub struct Chosen {
    /// None: nothing is kept.
    file: Option<PathBuf>,
    all: All,
}

impl Chosen {
    /// One that can't be read is as if nobody ever chose.
    pub fn read(file: PathBuf) -> Self {
        let written = fs::read(&file).ok();
        let all = written.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            all: all.unwrap_or_default(),
            file: Some(file),
        }
    }

    pub fn of(&self, whose: Option<&str>, room: &str) -> Vec<Which> {
        let mine = whose.and_then(|whose| self.all.get(whose)?.get(room));
        mine.into_iter().flatten().filter_map(|one| which(one)).collect()
    }

    /// Written only when it's another one.
    pub fn keep(&mut self, whose: Option<&str>, room: &str, mine: &[Which]) {
        let Some(whose) = whose else { return };
        if self.of(Some(whose), room) == mine {
            return;
        }
        let rooms = self.all.entry(whose.to_owned()).or_default();
        if mine.is_empty() {
            rooms.remove(room);
        } else {
            rooms.insert(room.to_owned(), mine.iter().map(|one| id(one).into()).collect());
        }
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &self.all)
        {
            eprintln!("The multi-view wasn't saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_room_of_each_account_has_its_own_and_its_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("multi-view.json");
        let two = ["LEO camera", "BIA screen"].map(|one| which(one).unwrap());
        let mut chosen = Chosen::read(file.clone());
        chosen.keep(Some("HUGO"), "SOFA", &two);
        chosen.keep(None, "FRI", &two);
        let mut chosen = Chosen::read(file.clone());
        assert_eq!(chosen.of(Some("HUGO"), "SOFA"), two);
        for (whose, room) in [(Some("ANA"), "SOFA"), (Some("HUGO"), "FRI"), (None, "SOFA")] {
            assert_eq!(chosen.of(whose, room), []);
        }
        chosen.keep(Some("HUGO"), "SOFA", &[]);
        assert_eq!(Chosen::read(file.clone()).of(Some("HUGO"), "SOFA"), []);
        fs::write(&file, r#"{"HUGO":{"SOFA":["BIA screen","what?","LEO camera"]}}"#).unwrap();
        assert_eq!(Chosen::read(file.clone()).of(Some("HUGO"), "SOFA").len(), 2);
        fs::write(&file, "broken").unwrap();
        assert_eq!(Chosen::read(file).of(Some("HUGO"), "SOFA"), []);
    }
}
