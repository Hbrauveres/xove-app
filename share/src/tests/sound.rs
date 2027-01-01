//! Nothing is recorded here, nothing is played, and no way to a sound is opened. What records is this test program, opened
//! again with made-up ears, and all the rest of it is as it is in Xovê.
use super::wait;
use crate::{
    ScreenId, Source, WindowId,
    sound::{
        Hears, Recording, SOUND, changed,
        desk::Ears,
        opened::{Opened, Program},
        options, programs,
        recorder::{Ear, RECORD, end, record},
    },
    testing::friend::{Friend, join},
};
use anyhow::{Result, bail, ensure};
use futures_util::StreamExt;
use livekit::{
    track::{LocalAudioTrack, LocalTrack, TrackSource},
    webrtc::{
        audio_source::{AudioSourceOptions, RtcAudioSource, native::NativeAudioSource},
        audio_stream::native::NativeAudioStream,
    },
};
use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::AtomicBool,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0},
        Storage::FileSystem::{FILE_NAME_INFO, FileNameInfo, GetFileInformationByHandleEx},
        System::Threading::{CreateEventW, OpenProcess, PROCESS_SYNCHRONIZE, SetEvent, WaitForSingleObject},
    },
    core::Owned,
};
use xove_core::{
    apps::{Apps, Key},
    recording::{Heard, Limits, Order, Record, Word, Words},
    sound::{Beat, PART, Process, RATE, Target, Voice},
};

const FOR_EVER: Duration = Duration::from_secs(3600);
/// What the well-behaved one plays, at the left and at the right.
const LEVEL: [f32; 2] = [0.25, -0.5];

/// How a made-up one is, after it's opened.
struct MadeUp {
    how: String,
    level: [f32; 2],
    began: Instant,
    /// Moments given so far.
    gave: usize,
}

impl MadeUp {
    fn open(how: &str, level: [f32; 2]) -> Result<Self> {
        match how {
            "never starts" => std::thread::sleep(FOR_EVER),
            "starts late" => std::thread::sleep(Duration::from_millis(1500)),
            "dies at once" => end(7),
            "says no" => bail!("no such sound"),
            _ => {}
        }
        if let Some(number) = how.strip_prefix("sets ") {
            let event = HANDLE(number.parse::<usize>()? as *mut _);
            // SAFETY: only a try, with a number that shouldn't be a handle here.
            ensure!(unsafe { SetEvent(event) }.is_err(), "it could");
        }
        Ok(Self {
            how: how.to_owned(),
            level,
            began: Instant::now(),
            gave: 0,
        })
    }

    fn later(&self) -> bool {
        self.began.elapsed() > Duration::from_millis(300)
    }
}

impl Ear for MadeUp {
    fn wait(&mut self, at_most: Duration) {
        assert!(
            at_most <= Duration::from_millis(200),
            "Windows is waited for at most this long"
        );
        match &self.how[..] {
            "floods" => {}
            "is quiet" => std::thread::sleep(at_most),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }

    fn read(&mut self) -> Result<Option<Vec<[f32; 2]>>> {
        match &self.how[..] {
            "hangs" if self.later() => std::thread::sleep(FOR_EVER),
            "dies" if self.later() => end(7),
            "fails" if self.later() => bail!("the sound went away"),
            "is quiet" => return Ok(None),
            "floods" => {
                self.gave += 48_000;
                return Ok(Some(vec![self.level; 48_000]));
            }
            _ => {}
        }
        let due = (self.began.elapsed().as_secs_f64() * f64::from(RATE)) as usize - self.gave;
        self.gave += due;
        Ok((due > 0).then(|| vec![self.level; due]))
    }
}

impl Drop for MadeUp {
    fn drop(&mut self) {
        if self.how == "never lets go" {
            std::thread::sleep(FOR_EVER);
        }
    }
}

/// A PC with these sounds: one for everything, or programs that are each in their own way, as in `pc behaves,never-starts`.
/// The first one's file is `a.exe`, the next one's `b.exe`.
struct MadeUpPc {
    how: String,
}

/// Odd, which Windows' own never are.
const FIRST: u32 = 4_000_000_001;

/// Half as loud as the one before, so that it's known who is in a sum.
fn level_of(at: usize) -> [f32; 2] {
    LEVEL.map(|side| side / (1 << at) as f32)
}

impl MadeUpPc {
    fn programs_ways(&self) -> Vec<String> {
        let ways = self.how.strip_prefix("pc ").unwrap_or_default();
        let ways = ways.split(',').filter(|way| !way.is_empty());
        ways.map(|way| way.replace('-', " ")).collect()
    }
}

impl Ears for MadeUpPc {
    type One = MadeUp;

    fn open(&self, target: Target, _: &AtomicBool) -> Result<MadeUp> {
        let ways = self.programs_ways();
        match target {
            Target::Program(id) if id >= FIRST => {
                let at = ((id - FIRST) / 2) as usize;
                MadeUp::open(&ways[at], level_of(at))
            }
            // With everything in it.
            _ if !ways.is_empty() => {
                let all = (0..ways.len()).map(level_of);
                let all = all.reduce(|sum, one| [sum[0] + one[0], sum[1] + one[1]]);
                MadeUp::open("behaves", all.unwrap())
            }
            _ => MadeUp::open(&self.how, LEVEL),
        }
    }

    fn heard(&self) -> Result<Vec<u32>> {
        let many = self.programs_ways().len() as u32;
        Ok((0..many).map(|at| FIRST + 2 * at).collect())
    }

    fn programs(&self) -> Result<Vec<Process>> {
        let its = (0_u32..).zip(('a'..='z').take(self.programs_ways().len()));
        let its = its.map(|(at, letter)| Process {
            id: FIRST + 2 * at,
            parent: 0,
            file: format!("{letter}.exe"),
        });
        Ok(programs::all()?.into_iter().chain(its).collect())
    }

    fn desktop(&self) -> Option<u32> {
        None
    }
}

/// What this test program was started with, from the word that begins like this on.
fn words_from(begins: &str) -> impl Iterator<Item = String> {
    // Only a test's own words, to the copy of itself that it opened.
    // nosemgrep: rust.lang.security.args.args
    std::env::args().skip_while(move |word| !word.starts_with(begins))
}

/// Not a test: it's what records, for all the ones below.
#[test]
#[ignore = "it's the other program of the next ones"]
fn made_up_recorder() {
    let mut given = words_from("made-up:");
    let Some(how) = given.next() else { return };
    let how = how["made-up:".len()..].replace('_', " ");
    if how == "talks nonsense" {
        // As one of another version would.
        let way = given.nth(1).unwrap().parse::<usize>().unwrap();
        // SAFETY: it was given to this program.
        unsafe {
            let _ = windows::Win32::Storage::FileSystem::WriteFile(
                HANDLE(way as *mut _),
                Some(b"hello, I'm ready"),
                None,
                None,
            );
        }
        std::thread::sleep(FOR_EVER);
    }
    assert_eq!(given.next().as_deref(), Some(RECORD));
    record(given, MadeUpPc { how });
}

fn again(test: &str) -> Vec<String> {
    let words = [test, "--exact", "--ignored", "--nocapture", "--"];
    words.map(str::to_owned).to_vec()
}

fn that(how: &str) -> Program {
    let mut words = again("tests::sound::made_up_recorder");
    words.push(format!("made-up:{}", how.replace(' ', "_")));
    Program {
        // This very test, started again by itself: nothing is trusted because of its path.
        // nosemgrep: rust.lang.security.current-exe.current-exe
        path: std::env::current_exe().unwrap(),
        words,
    }
}

/// It's told what to record, as Xovê would.
fn opened(how: &str) -> Opened {
    let mut opened = Opened::open(&that(how)).unwrap();
    let order = Order {
        number: 1,
        record: all(),
    };
    opened.tell(&order.bytes().unwrap());
    wait("it's told", || opened.is_told().unwrap());
    opened
}

/// A recording, and what came of it.
struct Tried {
    recording: Recording,
    heard: Arc<Mutex<Vec<i16>>>,
    left_out: Arc<Mutex<Vec<String>>>,
    failed: Receiver<String>,
}

fn try_with(how: &str, record: Record, limits: Limits) -> Tried {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let (into, how) = (heard.clone(), how.to_owned());
    let (tell, failed) = channel();
    let left_out = Arc::new(Mutex::new(Vec::new()));
    let says = left_out.clone();
    let recording = Recording::start(
        move || Ok((that(&how), record)),
        limits,
        Hears {
            out: move |part| into.lock().unwrap().extend(part),
            left_out: move |why| says.lock().unwrap().push(why),
            fails: move |why| tell.send(why).unwrap(),
        },
    );
    Tried {
        recording,
        heard,
        left_out,
        failed,
    }
}

/// A screen, with everyone's sound.
fn all() -> Record {
    Record::Screen(Apps::default())
}

fn try_one(how: &str) -> Tried {
    try_with(how, all(), Limits::default())
}

impl Tried {
    /// Why it failed, however slow this PC is.
    fn why(&self) -> String {
        let why = self
            .failed
            .recv_timeout(Duration::from_secs(30))
            .expect("it fails");
        assert_eq!(self.recording.state(), Heard::Failed);
        assert!(self.failed.recv().is_err(), "it's said once");
        why
    }

    fn goes(&self) {
        wait("it goes", || self.recording.state() == Heard::Goes);
    }

    /// How many moments had the well-behaved one's sound, each side on its side.
    fn sounded(&self) -> usize {
        let heard = self.heard.lock().unwrap();
        let level = LEVEL.map(|side| (side * f32::from(i16::MAX)) as i16);
        heard
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|one| **one == level)
            .count()
    }
}

#[test]
fn what_is_recorded_comes_in_stereo_and_at_its_pace() {
    let tried = try_one("behaves");
    tried.goes();
    wait("a second of it", || tried.sounded() >= RATE as usize);
    // Whatever isn't that sound is silence: no side is ever on the other.
    let heard = tried.heard.lock().unwrap().clone();
    let level = LEVEL.map(|side| (side * f32::from(i16::MAX)) as i16);
    assert!(
        heard
            .as_chunks::<2>()
            .0
            .iter()
            .all(|one| *one == level || *one == [0, 0])
    );
    assert!(tried.failed.try_recv().is_err());
}

#[test]
fn one_that_starts_late_is_silent_until_then() {
    let tried = try_one("starts late");
    wait("silence goes meanwhile", || {
        tried.heard.lock().unwrap().len() > 2 * PART
    });
    assert_eq!((tried.recording.state(), tried.sounded()), (Heard::Starts, 0));
    tried.goes();
    wait("then its sound", || tried.sounded() > 0);
}

#[test]
fn one_that_hears_nothing_isnt_one_that_hangs() {
    let limits = Limits {
        silence: Duration::from_secs(1),
        ..Limits::default()
    };
    let tried = try_with("is quiet", all(), limits);
    tried.goes();
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(tried.recording.state(), Heard::Goes);
}

#[test]
fn one_that_never_starts_is_given_up_on() {
    let limits = Limits {
        start: Duration::from_millis(400),
        ..Limits::default()
    };
    let tried = try_with("never starts", all(), limits);
    assert_eq!(tried.why(), "it didn't start in time");
}

#[test]
fn one_that_hangs_is_given_up_on_and_silence_goes_until_then() {
    let limits = Limits {
        silence: Duration::from_millis(700),
        ..Limits::default()
    };
    let tried = try_with("hangs", all(), limits);
    assert_eq!(tried.why(), "it stopped answering");
    let heard = tried.heard.lock().unwrap();
    assert!(heard[heard.len() - 2 * PART..].iter().all(|one| *one == 0));
}

#[test]
fn one_that_dies_or_cant_says_so() {
    for (how, why) in [
        ("dies at once", "it ended"),
        ("dies", "it ended"),
        ("says no", "no such sound"),
        ("fails", "the sound went away"),
        ("talks nonsense", "what records says something else"),
    ] {
        let said = try_one(how).why();
        assert!(said.starts_with(why), "{how}: {said}");
    }
    // Not even opened.
    let (tell, failed) = channel();
    let recording = Recording::start(
        || {
            let path = r"C:\there is no such program.exe".into();
            Ok((Program { path, words: vec![] }, all()))
        },
        Limits::default(),
        Hears {
            out: |_| {},
            left_out: |_| {},
            fails: move |why| tell.send(why).unwrap(),
        },
    );
    let why = failed.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(why.starts_with("what records can't be opened"), "{why}");
    assert_eq!(recording.state(), Heard::Failed);
}

#[test]
fn a_flood_is_never_kept_and_its_heard_at_the_same_pace() {
    let tried = try_one("floods");
    tried.goes();
    let (from, before) = (Instant::now(), tried.heard.lock().unwrap().len());
    std::thread::sleep(Duration::from_secs(1));
    let came = (tried.heard.lock().unwrap().len() - before) / 2;
    // By the clock, and not by how much there is: it gives many times this.
    let most = (from.elapsed().as_secs_f64() * f64::from(RATE)) as usize + 50 * PART;
    assert!(came > 0 && came < most, "{came} of {most}");
    assert!(tried.failed.try_recv().is_err());
}

#[test]
fn nobody_hears_it_and_it_waits_without_keeping_more() {
    // Xovê is there, and doesn't listen: as when all of it stands still.
    let opened = opened("behaves");
    std::thread::sleep(Duration::from_secs(3));
    let (mut came, mut words, mut moments) = (Vec::new(), Words::default(), 0);
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(300) {
        opened.hear(&mut came).unwrap();
        for word in words.came(&came).unwrap() {
            if let Word::Samples(samples) = word {
                moments += samples.len();
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(moments > 0 && moments < RATE as usize * 3 / 2, "{moments}");
    assert!(opened.end(Duration::from_secs(10)));
}

/// Everyone goes but these.
fn but(files: &[&str]) -> Record {
    let mut apps = Apps::default();
    files
        .iter()
        .for_each(|file| apps.turn(&Key::of(file), file, false));
    Record::Screen(apps)
}

impl Tried {
    /// At the left, as it is from this moment on.
    fn left_from(&self, from: usize) -> Vec<i16> {
        let heard = self.heard.lock().unwrap();
        heard[from..].iter().step_by(2).copied().collect()
    }

    fn so_far(&self) -> usize {
        self.heard.lock().unwrap().len()
    }

    /// From this moment on nothing is heard but these, and none of them twice. A PC with much to do can be late with any of
    /// them. For how many moments not all of them were.
    fn heard_only(&self, from: usize, who: &[usize]) -> usize {
        let some = (0..1 << who.len()).map(|some: usize| {
            let its = who.iter().enumerate().filter(|(at, _)| some & (1 << at) != 0);
            level_with(&its.map(|(_, who)| *who).collect::<Vec<_>>())
        });
        let may: Vec<_> = some.collect();
        let left = self.left_from(from);
        let other = left.iter().find(|one| !may.contains(one));
        assert!(other.is_none(), "{other:?} isn't one of {may:?}");
        left.iter().filter(|one| **one != level_with(who)).count()
    }

    /// Waits until exactly these are heard together.
    fn hears(&self, who: &[usize]) {
        let level = level_with(who);
        let from = self.so_far();
        wait("these are heard", || self.left_from(from).contains(&level));
    }
}

fn level_with(who: &[usize]) -> i16 {
    let sum: f32 = who.iter().map(|at| level_of(*at)[0]).sum();
    (sum * f32::from(i16::MAX)) as i16
}

#[test]
fn apps_are_added_up_and_one_thats_off_is_never_in_it() {
    let tried = try_with(
        "pc behaves,behaves,behaves",
        but(&["b.exe", "x.exe"]),
        Limits::default(),
    );
    tried.goes();
    tried.hears(&[0, 2]);
    std::thread::sleep(Duration::from_millis(500));
    tried.heard_only(0, &[0, 2]);
    assert!(tried.left_out.lock().unwrap().is_empty());
}

#[test]
fn one_app_that_hangs_dies_or_cant_leaves_the_others_as_they_are() {
    let how = "pc behaves,never-starts,says-no,hangs,never-lets-go,behaves";
    let tried = try_with(how, but(&["x.exe"]), Limits::default());
    tried.goes();
    tried.hears(&[0, 3, 4, 5]);
    wait("the one that can't is noted", || {
        let left_out = tried.left_out.lock().unwrap();
        left_out.iter().any(|why| why == "c.exe: no such sound")
    });
    // The one that stopped answering is left out, and the others don't stop for it.
    wait("without it", || {
        let from = tried.so_far();
        std::thread::sleep(Duration::from_millis(50));
        let left = tried.left_from(from);
        !left.is_empty() && left.iter().all(|one| *one == level_with(&[0, 4, 5]))
    });
    assert_eq!(tried.recording.state(), Heard::Goes);
    assert!(tried.failed.try_recv().is_err());
}

#[test]
fn when_every_app_fails_its_said() {
    let tried = try_with("pc says-no,says-no", but(&["x.exe"]), Limits::default());
    assert_eq!(tried.why(), "no such sound");
}

/// Much longer than it takes, for a PC with much to do.
const HARDLY: usize = RATE as usize / 4;

#[test]
fn one_turned_off_is_gone_at_once_and_the_others_hardly_stop() {
    let tried = try_with("pc behaves,behaves,behaves", but(&["x.exe"]), Limits::default());
    tried.goes();
    tried.hears(&[0, 1, 2]);
    tried.recording.change(but(&["b.exe", "x.exe"]));
    let from = tried.so_far();
    tried.hears(&[0, 2]);
    std::thread::sleep(Duration::from_millis(300));
    let without = tried.heard_only(from, &[0, 2]);
    assert!(without < HARDLY, "{without}");
    let from = tried.so_far();
    tried.recording.change(but(&["x.exe"]));
    tried.hears(&[0, 1, 2]);
    tried.heard_only(from, &[0, 1, 2]);
}

#[test]
fn from_everything_to_all_but_one_and_back() {
    let tried = try_with("pc behaves,behaves", all(), Limits::default());
    tried.goes();
    tried.hears(&[0, 1]);
    tried.recording.change(but(&["b.exe"]));
    let from = tried.so_far();
    tried.hears(&[0]);
    let without = tried.heard_only(from, &[0]);
    assert!(without < 2 * HARDLY, "{without}");
    let from = tried.so_far();
    tried.recording.change(all());
    tried.hears(&[0, 1]);
    tried.heard_only(from, &[0, 1]);
}

#[test]
fn quick_changes_dont_pile_up_and_the_last_one_counts() {
    let tried = try_with("pc behaves,behaves", all(), Limits::default());
    for _ in 0..500 {
        tried.recording.change(but(&["a.exe"]));
        tried.recording.change(but(&["b.exe"]));
    }
    let from = tried.so_far();
    tried.goes();
    tried.hears(&[0]);
    tried.heard_only(from, &[0]);
}

#[test]
fn a_very_long_choice_gets_there_and_one_thats_too_long_is_said() {
    let long = |many: usize| {
        let files: Vec<_> = (0..many)
            .map(|at| format!("{at} {}.exe", "é".repeat(100)))
            .collect();
        let files = files.iter().map(String::as_str).chain(["b.exe"]);
        but(&files.collect::<Vec<_>>())
    };
    // Many times what has room between the two at once.
    let tried = try_with("pc behaves,behaves", long(3000), Limits::default());
    tried.goes();
    tried.hears(&[0]);
    tried.recording.change(long(3001));
    tried.hears(&[0]);
    tried.recording.change(long(10_000));
    assert_eq!(tried.why(), "too many apps were chosen");
}

#[test]
fn telling_one_that_doesnt_listen_never_waits() {
    let mut opened = Opened::open(&that("talks nonsense")).unwrap();
    let from = Instant::now();
    opened.tell(&vec![7; 1 << 20]);
    assert!(!opened.is_told().unwrap());
    assert!(from.elapsed() < Duration::from_millis(500));
    opened.end(Duration::ZERO);
}

#[test]
fn what_isnt_an_order_ends_it() {
    let mut opened = Opened::open(&that("behaves")).unwrap();
    opened.tell(&[0xFF; 4]);
    wait("it's told", || opened.is_told().unwrap());
    let (mut came, mut words, mut said) = (Vec::new(), Words::default(), Vec::new());
    wait("it says so", || {
        // It ends right after.
        let _ = opened.hear(&mut came);
        said.extend(words.came(&came).unwrap());
        said.contains(&Word::Failed("Xovê says something else".into()))
    });
    assert!(
        said.iter()
            .all(|word| !matches!(word, Word::Samples(_) | Word::Ready))
    );
    opened.end(Duration::from_secs(10));
}

#[test]
fn only_a_screen_has_apps_to_choose() {
    let apps = Apps::all(false);
    assert_eq!(changed(Source::Window(WindowId(1)), &apps), None);
    let screen = Source::Screen(ScreenId(1));
    assert_eq!(changed(screen, &apps), Some(Record::Screen(apps)));
}

#[test]
fn it_never_records_xove_itself() {
    // To what records, this test is Xovê.
    let tried = try_with("behaves", Record::Window(std::process::id()), Limits::default());
    assert_eq!(tried.why(), "that would record Xovê itself");
}

/// Knows a program even when it's gone.
struct Known(Owned<HANDLE>);

impl Known {
    fn new(id: u32) -> Self {
        // SAFETY: the answer is checked, and has one owner.
        unsafe { Self(Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, id).unwrap())) }
    }

    fn is_gone(&self) -> bool {
        // SAFETY: the handle is there.
        unsafe { WaitForSingleObject(*self.0, 0) == WAIT_OBJECT_0 }
    }
}

/// The programs that `id` opened, of this test's own file.
fn opened_by(id: u32) -> Vec<u32> {
    let all = programs::all().unwrap();
    let its = all.iter().filter(|one| one.parent == id);
    its.filter(|one| one.file.starts_with("xove_share"))
        .map(|one| one.id)
        .collect()
}

/// Not a test: it's a Xovê that shares, until something ends it.
#[test]
#[ignore = "it's the other program of the next ones"]
fn made_up_xove() {
    let mut given = words_from("sharing:");
    let Some(how) = given.next() else { return };
    let tried = try_one(&how["sharing:".len()..].replace('_', " "));
    tried.goes();
    std::thread::sleep(Duration::from_millis(500));
    println!("\nit goes");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    // As at Xovê's end: the share goes, and the program right after it.
    let from = Instant::now();
    drop(tried);
    println!("\nit took {}", from.elapsed().as_millis());
    end(0);
}

struct Xove(Child, Known);

impl Xove {
    fn shares(how: &str) -> Self {
        let mut words = again("tests::sound::made_up_xove");
        words.push(format!("sharing:{}", how.replace(' ', "_")));
        let mut xove = Command::new(that("").path)
            .args(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = BufReader::new(xove.stdout.take().unwrap());
        says(&mut said, "it goes");
        xove.stdout = Some(said.into_inner());
        let its = opened_by(xove.id());
        assert_eq!(its.len(), 1, "one records");
        let recorder = Known::new(its[0]);
        assert!(!recorder.is_gone());
        Self(xove, recorder)
    }
}

impl Drop for Xove {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn says(from: &mut impl BufRead, what: &str) -> String {
    let mut lines = from.lines().map(Result::unwrap);
    lines.find(|line| line.contains(what)).expect(what)
}

#[test]
fn what_records_ends_with_xove_however_that_ends() {
    // Also when Windows doesn't answer it, or doesn't take the sound back.
    for how in ["behaves", "hangs", "never lets go"] {
        let mut xove = Xove::shares(how);
        // At once, without a word: as in a crash, or from the Task Manager.
        xove.0.kill().unwrap();
        wait("it ends too", || xove.1.is_gone());
    }
}

#[test]
fn xoves_own_end_never_waits_for_what_records() {
    for how in ["behaves", "never lets go"] {
        let mut xove = Xove::shares(how);
        drop(xove.0.stdin.take());
        let took = says(&mut BufReader::new(xove.0.stdout.take().unwrap()), "it took");
        let took: u64 = took.rsplit(' ').next().unwrap().parse().unwrap();
        assert!(took < 300, "{how}: {took} ms");
        assert!(xove.0.wait().unwrap().success());
        wait("it ends too", || xove.1.is_gone());
    }
}

#[test]
fn it_ends_when_its_told_to_whatever_it_does() {
    for how in [
        "behaves",
        "is quiet",
        "floods",
        "hangs",
        "never starts",
        "never lets go",
    ] {
        let opened = opened(how);
        std::thread::sleep(Duration::from_millis(500));
        // By itself, and not because it was ended.
        assert!(opened.end_by_itself(Duration::from_secs(10)), "{how}");
    }
}

#[test]
fn nobody_else_can_come_in() {
    let opened = opened("behaves");
    // Its name, if Windows gave it one: how long, and then its letters.
    let mut about = [0_u32; 256];
    // SAFETY: `about` has the room it says, and is as this needs it.
    let named = unsafe {
        GetFileInformationByHandleEx(
            opened.way(),
            FileNameInfo,
            about.as_mut_ptr().cast(),
            size_of_val(&about) as u32,
        )
        .map(|()| {
            let about = &*about.as_ptr().cast::<FILE_NAME_INFO>();
            let long = about.FileNameLength as usize / 2;
            String::from_utf16_lossy(std::slice::from_raw_parts(about.FileName.as_ptr(), long))
        })
    };
    let name = named.unwrap_or_default();
    let name = name.trim_start_matches('\\');
    println!("its name is {name:?}");
    if !name.is_empty() {
        let way = OpenOptions::new().read(true).open(format!(r"\\.\pipe\{name}"));
        assert!(way.is_err(), "{name} can be opened");
    }
    opened.end(Duration::from_secs(10));
}

#[test]
fn it_gets_nothing_else_that_xove_has_open() {
    // SAFETY: an event of this test's own, that any program opened the usual way would get.
    let event = unsafe {
        let event = Owned::new(CreateEventW(None, true, false, None).unwrap());
        SetHandleInformation(*event, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
        event
    };
    let tried = try_one(&format!("sets {}", event.0 as usize));
    wait("an answer", || tried.recording.state() != Heard::Starts);
    // The number may be another thing there. This one, it can't reach.
    // SAFETY: the handle is there.
    let set = unsafe { WaitForSingleObject(*event, 0) == WAIT_OBJECT_0 };
    assert!(!set);
}

/// How loud each side is, from the next second and a half on.
async fn loud(stream: &mut NativeAudioStream) -> [f64; 2] {
    let (from, mut sums, mut all) = (Instant::now(), [0.0; 2], 0.0);
    while from.elapsed() < Duration::from_millis(1500) {
        let frame = tokio::time::timeout(Duration::from_secs(10), stream.next());
        let frame = frame.await.expect("sound in ten seconds").expect("it ended");
        assert_eq!((frame.num_channels, frame.sample_rate), (2, RATE));
        for pair in frame.data.as_chunks::<2>().0 {
            (0..2).for_each(|side| sums[side] += f64::from(pair[side]).powi(2));
            all += 1.0;
        }
    }
    sums.map(|sum| (sum / all).sqrt())
}

/// Made up, sent from one end of a video server on this PC to the other, and never played.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a video server"]
async fn each_side_stays_on_its_side_all_the_way() {
    let (me, mut friend): (_, Friend) = (join("ME", "I").await, join("FRIEND", "I").await);
    let out = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 2, 0);
    let track = LocalAudioTrack::create_audio_track(SOUND, RtcAudioSource::Native(out.clone()));
    let local = me.room.local_participant();
    let sent = local
        .publish_track(LocalTrack::Audio(track), options())
        .await
        .unwrap();
    assert_eq!(sent.source(), TrackSource::ScreenshareAudio);
    // A note at the left, and nothing at the right.
    std::thread::spawn(move || {
        let (from, mut beat, mut voice, mut at) = (Instant::now(), Beat::default(), Voice::default(), 0);
        while from.elapsed() < Duration::from_secs(20) {
            for _ in 0..beat.due(from.elapsed()) {
                voice.came((at..at + PART).map(|at| {
                    let turn = at as f32 * 440.0 / RATE as f32;
                    [(turn.fract() * std::f32::consts::TAU).sin() / 4.0, 0.0]
                }));
                at += PART;
                crate::sound::send(&out, voice.part());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let mut stream = friend.listen(SOUND).await;
    loud(&mut stream).await;
    let [left, right] = loud(&mut stream).await;
    println!("left {left:.0}, right {right:.0}");
    // A quarter of the most, as the mean of a wave.
    assert!((left - 5792.0).abs() < 600.0, "{left}");
    assert!(right < left / 20.0, "{right}: both sides are the same");
}
