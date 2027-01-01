//! Whose sound goes with a screen: every app's, but for those I turned off. Windows is asked for each app by itself, and
//! what doesn't go is never recorded.
use crate::sound::{Process, brings, opened_by};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An app, by its program's file, in small letters. Where the file is says too much: a new version can be in another place.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Key(String);

impl Key {
    pub fn of(file: &str) -> Self {
        Self(file.to_lowercase())
    }
}

/// One that can be heard now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub key: Key,
    /// As people know it.
    pub name: String,
    /// It makes a sound now.
    pub plays: bool,
}

/// What I chose, kept for the next time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apps {
    /// Whether the ones that I said nothing about go, and those that open later.
    others: bool,
    /// The ones that do as the others don't, with their names: they're shown while they aren't open too.
    but: BTreeMap<Key, String>,
}

impl Default for Apps {
    fn default() -> Self {
        Self::all(true)
    }
}

impl Apps {
    /// Every one, or none, and from then on too.
    pub fn all(go: bool) -> Self {
        Self {
            others: go,
            but: BTreeMap::new(),
        }
    }

    pub fn goes(&self, key: &Key) -> bool {
        self.others != self.but.contains_key(key)
    }

    pub fn turn(&mut self, key: &Key, name: &str, on: bool) {
        if on == self.others {
            self.but.remove(key);
        } else {
            self.but.insert(key.clone(), name.into());
        }
    }

    /// Whether all go but for `named`. Otherwise none do, but for those.
    pub fn others_go(&self) -> bool {
        self.others
    }

    /// The ones that do as the others don't, and their names.
    pub fn named(&self) -> impl ExactSizeIterator<Item = (&Key, &str)> {
        self.but.iter().map(|(key, name)| (key, name.as_str()))
    }

    /// Nothing is left out but Xovê.
    pub fn is_all(&self) -> bool {
        self.others && self.but.is_empty()
    }

    /// Which programs to record, of `heard`, the ones that have a sound open. Windows records a program with everything it
    /// opened: one whose app goes stays out when that would bring Xovê or an app that doesn't go, and when it's in
    /// another's already, so that nothing is heard twice.
    pub fn to_record(&self, heard: &[u32], xove: u32, all: &[Process]) -> Vec<u32> {
        let key = |id: u32| {
            let found = all.iter().find(|one| one.id == id);
            found.map(|one| Key::of(&one.file))
        };
        // One that I turned off by its name counts before it makes its first sound.
        let is_off = |one: &Process| {
            let key = Key::of(&one.file);
            !self.goes(&key) && (heard.contains(&one.id) || self.others)
        };
        let off: Vec<u32> = all.iter().filter(|one| is_off(one)).map(|one| one.id).collect();
        let mut goes: Vec<u32> = heard.to_vec();
        goes.sort_unstable();
        goes.dedup();
        goes.retain(|id| {
            key(*id).is_some_and(|key| self.goes(&key))
                && !brings(*id, xove, all)
                && !off.iter().any(|off| opened_by(*off, *id, all))
        });
        let inside = |id: &u32| goes.iter().any(|other| opened_by(*id, *other, all));
        goes.iter().filter(|id| !inside(id)).copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XOVE: u32 = 30;

    fn process(id: u32, parent: u32, file: &str) -> Process {
        let file = file.into();
        Process { id, parent, file }
    }

    /// The desktop (1) opened a browser (10, 11), Xovê (30), Discord (20), and Steam (40), and that one a game (41).
    fn desk() -> Vec<Process> {
        vec![
            process(1, 0, "explorer.exe"),
            process(10, 1, "chrome.exe"),
            process(11, 10, "chrome.exe"),
            process(20, 1, "Discord.exe"),
            process(XOVE, 1, "xove.exe"),
            process(40, 1, "steam.exe"),
            process(41, 40, "game.exe"),
        ]
    }

    fn but(files: &[&str], others: bool) -> Apps {
        let mut apps = Apps::all(others);
        for file in files {
            apps.turn(&Key::of(file), file, !others);
        }
        apps
    }

    #[test]
    fn all_go_at_first_and_one_turned_off_stays_off() {
        let mut apps = Apps::default();
        assert!(apps.is_all());
        let discord = Key::of("Discord.exe");
        apps.turn(&discord, "Discord", false);
        assert!(!apps.goes(&discord) && apps.goes(&Key::of("new.exe")) && !apps.is_all());
        assert!(
            !apps.goes(&Key::of("DISCORD.EXE")),
            "its letters' size says nothing"
        );
        let kept: Apps = serde_json::from_str(&serde_json::to_string(&apps).unwrap()).unwrap();
        assert_eq!(kept, apps);
        assert_eq!(kept.named().collect::<Vec<_>>(), [(&discord, "Discord")]);
        apps.turn(&discord, "Discord", true);
        assert!(apps.is_all());
    }

    #[test]
    fn after_all_were_turned_off_only_what_i_turn_on_goes() {
        let apps = but(&["game.exe"], false);
        assert!(apps.goes(&Key::of("game.exe")) && !apps.goes(&Key::of("new.exe")));
        assert_eq!(apps.to_record(&[11, 20, 41], XOVE, &desk()), [41]);
        assert!(
            Apps::all(false)
                .to_record(&[11, 20, 41], XOVE, &desk())
                .is_empty()
        );
    }

    #[test]
    fn what_was_kept_before_there_was_a_choice_is_all_of_them() {
        assert!(serde_json::from_str::<Apps>("{}").unwrap().is_all());
    }

    #[test]
    fn an_app_that_is_off_is_never_recorded_nor_is_what_opened_it() {
        let heard = [11, 20, 40, 41];
        let record = |apps: Apps| apps.to_record(&heard, XOVE, &desk());
        assert_eq!(record(but(&["discord.exe"], true)), [11, 40]);
        assert_eq!(record(but(&["game.exe"], true)), [11, 20], "Steam would bring it");
        assert_eq!(record(but(&["steam.exe"], true)), [11, 20, 41]);
        let quiet = but(&["game.exe"], true).to_record(&[40], XOVE, &desk());
        assert!(quiet.is_empty(), "before its first sound too");
    }

    #[test]
    fn nothing_is_recorded_twice_and_xove_never_is() {
        let all = desk();
        let apps = Apps::default();
        assert_eq!(apps.to_record(&[40, 41, 41], XOVE, &all), [40]);
        assert_eq!(
            apps.to_record(&[1, XOVE, 11], XOVE, &all),
            [11],
            "the desktop opened it"
        );
        assert!(apps.to_record(&[99], XOVE, &all).is_empty(), "it's gone");
    }
}
