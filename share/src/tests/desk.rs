//! What's recorded at once, with made-up programs and a clock of each test's own. Only the threads are real.
use crate::sound::{
    desk::{Desk, Ears},
    recorder::Ear,
};
use anyhow::{Result, bail};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};
use xove_core::{
    apps::{Apps, Key},
    recording::{Record, Word},
    sound::{PART, Process, Target},
};

const XOVE: u32 = 5;
const MUSIC: u32 = 11;
const CHAT: u32 = 21;
const STEAM: u32 = 31;
/// Steam opened it.
const GAME: u32 = 41;

/// How this PC is now. A test changes it while it's recorded.
#[derive(Default)]
struct Pc {
    programs: Vec<Process>,
    heard: Vec<u32>,
    /// What's wrong with some.
    ways: BTreeMap<Target, &'static str>,
    nobody_says: bool,
    opened: Vec<Target>,
    closed: Vec<Target>,
}

#[derive(Clone)]
struct MadeUp(Arc<Mutex<Pc>>);

/// The last one: whether it has more to give before it waits again.
struct Plays(MadeUp, Target, bool);

fn level(target: Target) -> f32 {
    match target {
        Target::Program(MUSIC) => 0.5,
        Target::Program(CHAT) => 0.25,
        // With the game's.
        Target::Program(STEAM) => 0.125,
        Target::Program(GAME) => 0.0625,
        _ => 0.03125,
    }
}

fn hang() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

impl Ears for MadeUp {
    type One = Plays;

    fn open(&self, target: Target, _: &AtomicBool) -> Result<Plays> {
        let way = {
            let mut pc = self.0.lock().unwrap();
            pc.opened.push(target);
            pc.ways.get(&target).copied()
        };
        match way {
            Some("hangs") => hang(),
            Some(why) => bail!(why),
            None => Ok(Plays(self.clone(), target, false)),
        }
    }

    fn heard(&self) -> Result<Vec<u32>> {
        let pc = self.0.lock().unwrap();
        if pc.nobody_says {
            bail!("nobody says");
        }
        Ok(pc.heard.clone())
    }

    fn programs(&self) -> Result<Vec<Process>> {
        Ok(self.0.lock().unwrap().programs.clone())
    }

    fn desktop(&self) -> Option<u32> {
        Some(1)
    }
}

impl Ear for Plays {
    fn wait(&mut self, _: Duration) {
        std::thread::sleep(Duration::from_millis(1));
    }

    fn read(&mut self) -> Result<Option<Vec<[f32; 2]>>> {
        if let Some(why) = self.0.0.lock().unwrap().ways.get(&self.1) {
            bail!(*why);
        }
        self.2 = !self.2;
        Ok(self.2.then(|| vec![[level(self.1); 2]; PART]))
    }
}

impl Drop for Plays {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().closed.push(self.1);
    }
}

/// What records, on this PC.
struct Records {
    pc: Arc<Mutex<Pc>>,
    desk: Desk<MadeUp>,
    began: Instant,
    /// The clock is this much ahead of a real one.
    ahead: Duration,
    said: Vec<Word>,
    /// How loud each part was.
    went: Vec<f32>,
}

impl Records {
    /// The desktop opened Xovê, music, a chat and Steam, and they all have a sound. The game isn't open.
    fn new() -> Self {
        let process = |id, parent, file: &str| Process {
            id,
            parent,
            file: file.into(),
        };
        let pc = Arc::new(Mutex::new(Pc {
            programs: vec![
                process(1, 0, "explorer.exe"),
                process(XOVE, 1, "xove.exe"),
                process(MUSIC, 1, "music.exe"),
                process(CHAT, 1, "chat.exe"),
                process(STEAM, 1, "steam.exe"),
            ],
            heard: vec![1, XOVE, MUSIC, CHAT, STEAM],
            ..Pc::default()
        }));
        Self {
            desk: Desk::new(MadeUp(pc.clone()), XOVE),
            pc,
            began: Instant::now(),
            ahead: Duration::ZERO,
            said: Vec::new(),
            went: Vec::new(),
        }
    }

    fn pc(&self) -> std::sync::MutexGuard<'_, Pc> {
        self.pc.lock().unwrap()
    }

    fn open_the_game(&self) {
        let (id, parent, file) = (GAME, STEAM, "game.exe".into());
        self.pc().programs.push(Process { id, parent, file });
    }

    fn now(&self) -> Duration {
        self.began.elapsed() + self.ahead
    }

    fn follow(&mut self, record: Record) {
        self.desk.follow(record, self.now());
    }

    fn step(&mut self) {
        self.said.extend(self.desk.step(self.now()));
        let part = self.desk.part();
        self.went.push(part.map_or(0.0, |part| part[0][0]));
    }

    fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        let from = Instant::now();
        while !is(self) {
            assert!(from.elapsed() < Duration::from_secs(10), "never: {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.step();
        }
    }

    fn plays(&mut self, who: &[u32]) {
        let loud = who.iter().map(|id| level(Target::Program(*id))).sum::<f32>();
        self.until("they play", |it| it.went.last() == Some(&loud));
    }

    /// Lets the clock run ahead.
    fn later(&mut self, time: Duration) {
        let step = Duration::from_millis(100);
        for _ in 0..time.as_millis() / step.as_millis() {
            self.ahead += step;
            std::thread::sleep(Duration::from_millis(5));
            self.step();
        }
    }

    fn opened(&self, id: u32) -> usize {
        let pc = self.pc();
        pc.opened
            .iter()
            .filter(|one| **one == Target::Program(id))
            .count()
    }

    fn failed(&self) -> Option<&Word> {
        self.said.iter().find(|word| matches!(word, Word::Failed(_)))
    }
}

fn but(files: &[&str]) -> Record {
    turned(Apps::all(true), files)
}

fn only(files: &[&str]) -> Record {
    turned(Apps::all(false), files)
}

fn turned(mut apps: Apps, files: &[&str]) -> Record {
    let on = !apps.others_go();
    files.iter().for_each(|file| apps.turn(&Key::of(file), file, on));
    Record::Screen(apps)
}

#[test]
fn a_blocked_app_is_never_even_opened_nor_are_xove_and_the_desktop() {
    let mut it = Records::new();
    it.follow(but(&["chat.exe"]));
    it.plays(&[MUSIC, STEAM]);
    assert_eq!(it.said[0], Word::Ready);
    for id in [1, XOVE, CHAT] {
        assert_eq!(it.opened(id), 0, "{id}");
    }
    assert!(!it.pc().opened.contains(&Target::AllButXove));
}

#[test]
fn everything_is_one_recording_and_ends_before_the_first_part_without_one() {
    let mut it = Records::new();
    it.follow(but(&[]));
    it.until("it plays", |it| {
        it.went.last() == Some(&level(Target::AllButXove))
    });
    assert_eq!(it.pc().opened, [Target::AllButXove]);
    it.follow(but(&["chat.exe"]));
    it.went.clear();
    it.plays(&[MUSIC, STEAM]);
    assert!(!it.went.contains(&level(Target::AllButXove)));
    it.until("it's let go of", |it| it.pc().closed == [Target::AllButXove]);
}

#[test]
fn turning_one_off_or_on_leaves_the_others_as_they_are() {
    let mut it = Records::new();
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC, CHAT, STEAM]);
    it.follow(but(&["chat.exe"]));
    it.went.clear();
    it.step();
    it.plays(&[MUSIC, STEAM]);
    let without = it
        .went
        .iter()
        .all(|one| *one < level(Target::Program(MUSIC)) + 0.2);
    assert!(without, "{:?}", it.went);
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC, CHAT, STEAM]);
    assert_eq!([MUSIC, CHAT, STEAM].map(|id| it.opened(id)), [1, 2, 1]);
}

#[test]
fn an_app_that_opens_later_goes_too_and_one_that_closes_ends() {
    let mut it = Records::new();
    it.pc().heard = vec![];
    it.follow(but(&["chat.exe"]));
    it.until("it's ready with nobody", |it| it.said.contains(&Word::Ready));
    it.pc().heard = vec![MUSIC, CHAT];
    it.plays(&[MUSIC]);
    // It closes its sound, and may open it again: it stays.
    it.pc().heard = vec![];
    std::thread::sleep(Duration::from_millis(300));
    it.plays(&[MUSIC]);
    assert!(it.pc().closed.is_empty());
    it.pc().programs.retain(|one| one.id != MUSIC);
    it.until("it ends", |it| it.pc().closed == [Target::Program(MUSIC)]);
}

#[test]
fn another_program_with_the_same_number_is_another() {
    let mut it = Records::new();
    it.follow(only(&["music.exe", "other.exe"]));
    it.plays(&[MUSIC]);
    let file_is = |it: &Records, file: &str| {
        let mut pc = it.pc();
        pc.programs.iter_mut().find(|one| one.id == MUSIC).unwrap().file = file.into();
    };
    file_is(&it, "other.exe");
    it.until("it's opened again", |it| it.opened(MUSIC) == 2);
    file_is(&it, "blocked.exe");
    it.until("nobody plays", |it| it.pc().closed.len() == 2);
    assert_eq!(it.opened(MUSIC), 2);
}

#[test]
fn what_opens_a_blocked_one_stops_before_that_ones_first_sound() {
    let mut it = Records::new();
    it.follow(but(&["game.exe"]));
    it.plays(&[MUSIC, CHAT, STEAM]);
    it.open_the_game();
    it.until("Steam is let go of", |it| {
        it.pc().closed == [Target::Program(STEAM)]
    });
    it.plays(&[MUSIC, CHAT]);
    assert_eq!(it.opened(GAME), 0);
}

#[test]
fn one_thats_in_anothers_later_has_no_hole_and_is_never_heard_twice() {
    let mut it = Records::new();
    it.open_the_game();
    it.pc().heard = vec![GAME];
    it.follow(but(&["x.exe"]));
    it.plays(&[GAME]);
    it.went.clear();
    it.pc().heard = vec![GAME, STEAM];
    let (game, both) = (level(Target::Program(GAME)), level(Target::Program(STEAM)));
    // How long the made-up ones take is this PC's business. The first never ends before the other is heard.
    it.until("it's in the other's", |it| {
        let ended = !it.pc().closed.is_empty();
        assert!(!ended || it.went.contains(&both), "a hole");
        it.went.last() == Some(&both)
    });
    assert!(
        it.went.iter().all(|one| [0.0, game, both].contains(one)),
        "{:?}",
        it.went
    );
    it.until("once is enough", |it| it.pc().closed == [Target::Program(GAME)]);
}

#[test]
fn what_it_opened_goes_by_itself_when_one_cant_be_recorded() {
    let mut it = Records::new();
    it.open_the_game();
    it.pc().heard = vec![GAME, STEAM];
    it.pc().ways.insert(Target::Program(STEAM), "no");
    it.follow(but(&["x.exe"]));
    it.plays(&[GAME]);
    it.later(Duration::from_secs(5));
    it.plays(&[GAME]);
    assert_eq!((it.opened(GAME), it.failed()), (1, None));
}

#[test]
fn one_that_fails_is_tried_three_times_and_the_others_go_on() {
    let mut it = Records::new();
    it.pc().ways.insert(Target::Program(CHAT), "no");
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC, STEAM]);
    it.until("it's asked too", |it| it.opened(CHAT) > 0);
    it.later(Duration::from_secs(10));
    it.until("three times", |it| it.opened(CHAT) == 3);
    it.later(Duration::from_secs(10));
    it.plays(&[MUSIC, STEAM]);
    assert_eq!([MUSIC, CHAT, STEAM].map(|id| it.opened(id)), [1, 3, 1]);
    let left_out = Word::LeftOut("chat.exe: no".into());
    assert_eq!(it.said.iter().filter(|word| **word == left_out).count(), 3);
    // It works again, and the person chooses again.
    it.pc().ways.clear();
    it.follow(but(&["y.exe"]));
    it.plays(&[MUSIC, CHAT, STEAM]);
}

#[test]
fn one_that_windows_never_answers_isnt_asked_again_while_it_waits() {
    let mut it = Records::new();
    it.pc().ways.insert(Target::Program(CHAT), "hangs");
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC, STEAM]);
    it.later(Duration::from_secs(20));
    it.follow(but(&["y.exe"]));
    it.plays(&[MUSIC, STEAM]);
    assert_eq!((it.opened(CHAT), it.failed()), (1, None));
    assert!(
        it.said
            .contains(&Word::LeftOut("chat.exe: it didn't start in time".into()))
    );
    // And the end doesn't wait for it either.
    it.desk.let_go();
    let from = Instant::now();
    while !it.desk.is_gone() {
        assert!(from.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn its_over_only_when_nothing_can_be_recorded() {
    for why in ["no", "hangs"] {
        let mut it = Records::new();
        it.pc().heard = vec![MUSIC, CHAT];
        for id in [MUSIC, CHAT] {
            it.pc().ways.insert(Target::Program(id), why);
        }
        it.follow(but(&["x.exe"]));
        it.until("both are asked", |it| it.pc().opened.len() == 2);
        assert_eq!(it.failed(), None);
        it.later(Duration::from_secs(10));
        assert!(it.failed().is_some(), "{why}");
        assert!(!it.said.contains(&Word::Ready));
    }
}

#[test]
fn one_that_never_could_be_doesnt_end_it_once_the_others_closed() {
    let mut it = Records::new();
    it.pc().heard = vec![MUSIC, CHAT];
    it.pc().ways.insert(Target::Program(CHAT), "no");
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC]);
    it.pc().programs.retain(|one| one.id != MUSIC);
    it.later(Duration::from_secs(10));
    it.pc().heard = vec![CHAT, STEAM];
    it.plays(&[STEAM]);
    assert_eq!(it.failed(), None);
}

#[test]
fn its_over_when_all_that_went_stop() {
    let mut it = Records::new();
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC, CHAT, STEAM]);
    for id in [MUSIC, CHAT, STEAM] {
        it.pc().ways.insert(Target::Program(id), "no more");
    }
    it.later(Duration::from_secs(10));
    assert_eq!(it.failed(), Some(&Word::Failed("no more".into())));
}

#[test]
fn a_window_or_everything_fails_at_once() {
    for (record, target) in [
        (Record::Window(MUSIC), Target::Program(MUSIC)),
        (but(&[]), Target::AllButXove),
    ] {
        let mut it = Records::new();
        it.pc().ways.insert(target, "no");
        it.follow(record);
        it.until("it's said", |it| it.failed().is_some());
        assert_eq!(
            (it.pc().opened.len(), &it.said[..]),
            (1, &[Word::Failed("no".into())][..])
        );
    }
}

#[test]
fn when_nobody_says_who_has_a_sound_its_over_but_not_because_the_pc_slept() {
    let mut it = Records::new();
    it.follow(but(&["x.exe"]));
    it.plays(&[MUSIC, CHAT, STEAM]);
    it.pc().nobody_says = true;
    it.ahead += Duration::from_secs(3600);
    it.step();
    it.plays(&[MUSIC, CHAT, STEAM]);
    assert_eq!(it.failed(), None);
    it.later(Duration::from_secs(11));
    let why = "Windows doesn't say who has a sound";
    assert_eq!(it.failed(), Some(&Word::Failed(why.into())));
}
