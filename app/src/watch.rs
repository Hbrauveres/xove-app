//! A hidden copy of Xovê that waits for this one to end, and says if it was a crash. A crashed program can't be trusted
//! to do anything, and some crashes end it before any of its code can run.
use crate::crash::{Crash, short};
use std::{
    env,
    error::Error,
    io::{self, BufRead, Cursor, Write},
    os::windows::process::CommandExt,
    panic,
    path::PathBuf,
    process::{self, ChildStdin, Command, Stdio},
    ptr::null_mut,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, DuplicateHandle, HANDLE, MAX_PATH, WAIT_OBJECT_0},
    System::{
        Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter},
        LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleFileNameW, GetModuleHandleExW,
        },
        Threading::{
            CREATE_NO_WINDOW, GetCurrentProcess, GetExitCodeProcess, INFINITE,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, TerminateProcess, WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

const WATCH: &str = "--watch";
/// Said to the copy when the Xovê it watches opened by itself after a crash.
const RESTARTED: &str = "--restarted";
/// Said to a new Xovê that the crash screen opens: the room to go back to.
const BACK: &str = "--back";
/// A crash this soon after opening by itself says that opening again doesn't help.
const SOON: Duration = Duration::from_mins(1);
/// How this program ends after an error of ours. Any number that Windows doesn't use.
const OURS: u32 = 0xE058_4F56;
/// What only the running Xovê may have.
const NOT_FOR_THE_COPY: [&str; 2] = ["XOVE_SESSION", "XOVE_LIVEKIT_TOKEN"];
/// Crashes it on purpose, to try all of this. Not in the version people get.
const ON_PURPOSE: &str = "XOVE_CRASH";

/// The way to the copy, and its number. When this Xovê ends, however it does, Windows closes it.
static COPY: Mutex<Option<(ChildStdin, u32)>> = Mutex::new(None);

/// Windows says it, not whoever opened Xovê, and it decides nothing about what's allowed.
pub fn this_program() -> io::Result<PathBuf> {
    // nosemgrep: rust.lang.security.current-exe.current-exe
    env::current_exe()
}

/// Starts the copy, and has Windows' faults say what they were.
pub fn start(restarted: bool) -> io::Result<()> {
    let me = Handed::me()?;
    let mut copy = Command::new(this_program()?);
    copy.args([WATCH, &(me.0 as usize).to_string()])
        .args(restarted.then_some(RESTARTED))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    for name in NOT_FOR_THE_COPY {
        copy.env_remove(name);
    }
    let mut copy = copy.spawn()?;
    let number = copy.id();
    if let (Ok(mut there), Some(way)) = (COPY.lock(), copy.stdin.take()) {
        *there = Some((way, number));
    }

    // SAFETY: `fell` lives as long as the program.
    unsafe { SetUnhandledExceptionFilter(Some(fell)) };
    Ok(())
}

/// This program as another one can know it: Windows gives a copy of this to what's opened meanwhile. A number alone would
/// say nothing once this program has ended, and that can be before the copy has begun.
struct Handed(HANDLE);

impl Handed {
    fn me() -> io::Result<Self> {
        let mut handle = null_mut();
        // SAFETY: both are this program, and `handle` is there to be written.
        let done = unsafe {
            let (me, access) = (
                GetCurrentProcess(),
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            );
            DuplicateHandle(me, me, me, &mut handle, access, 1, 0)
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handed {
    fn drop(&mut self) {
        // SAFETY: it's this one's own, and nobody uses it later.
        unsafe { CloseHandle(self.0) };
    }
}

/// An error that leaves Xovê with nothing to go on with.
pub fn failed(error: &dyn Error) -> ! {
    eprintln!("Xovê can't go on: {error}");
    tell("crash", format_args!("\t{}", OneLine(&error.to_string())));
    end(OURS)
}

/// An error in any part of the program ends it, instead of leaving a window with nothing working behind it.
pub fn end_with_any_error() {
    let said = panic::take_hook();
    panic::set_hook(Box::new(move |what| {
        said(what);
        let error = what.payload_as_str().unwrap_or("no words");
        match what.location() {
            Some(at) => tell(
                "crash",
                format_args!("{}:{}\t{}", short(at.file()), at.line(), OneLine(error)),
            ),
            None => tell("crash", format_args!("\t{}", OneLine(error))),
        }
        end(OURS);
    }));
}

/// Tells the copy that the person closed this Xovê: whatever goes wrong from here on, it stays closed.
pub fn closed() {
    tell("closed", format_args!(""));
}

/// Tells the copy which room I'm in, or that I'm in none: after a crash Xovê goes back there.
pub fn in_room(room: Option<&str>) {
    tell("room", format_args!("{}", room.unwrap_or_default()));
}

/// Tells the copy where I was when the Xovê before this one crashed, until I'm there or don't want to be any more: this one
/// can crash on the way.
pub fn going_back(to: Option<&Back>) {
    match to {
        Some(Back { room, shared }) => tell("back", format_args!("{} {room}", yes_or_no(*shared))),
        None => tell("back", format_args!("")),
    }
}

/// Tells the copy that a graphics card draws this Xovê.
pub fn drawn_by_card() {
    tell("card", format_args!(""));
}

fn yes_or_no(yes: bool) -> &'static str {
    if yes { "yes" } else { "no" }
}

/// Tells the copy whether I'm sharing my screen: after a crash Xovê says that it ended. It's only ever in memory.
pub fn sharing(yes: bool) {
    tell("sharing", format_args!("{}", yes_or_no(yes)));
}

/// Tells the copy whether this Xovê is only in the taskbar.
pub fn minimized(yes: bool) {
    tell(if yes { "minimized" } else { "seen" }, format_args!(""));
}

/// Tells the copy whether this Xovê is only in the tray, with its window closed.
pub fn in_tray(yes: bool) {
    tell(if yes { "tray" } else { "window" }, format_args!(""));
}

/// Tells the copy whether this Xovê is the one in use.
pub fn in_front(yes: bool) {
    tell(if yes { "front" } else { "behind" }, format_args!(""));
    if yes
        && let Ok(copy) = COPY.try_lock()
        && let Some((_, number)) = &*copy
    {
        // SAFETY: a call with nothing to keep alive. Only the one in front can let another come to the front.
        unsafe { AllowSetForegroundWindow(*number) };
    }
}

/// One line for the copy. Without asking for memory, and hardly waiting: it also runs in the middle of a crash.
fn tell(what: &str, value: std::fmt::Arguments) {
    let mut line = [0; 1024];
    let mut room = Cursor::new(&mut line[..1023]);
    // What doesn't fit is left out.
    let _ = write!(room, "{what} {value}");
    let long = room.position() as usize;
    line[long] = b'\n';
    for _ in 0..20 {
        if let Ok(mut copy) = COPY.try_lock() {
            if let Some((way, _)) = &mut *copy {
                let _ = way.write_all(&line[..=long]);
            }
            return;
        }
        // Another part of the program is saying something. If it's what crashed, it never ends.
        thread::sleep(Duration::from_millis(5));
    }
}

struct OneLine<'a>(&'a str);

impl std::fmt::Display for OneLine<'_> {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0
            .split(['\r', '\n', '\t'])
            .try_for_each(|part| write!(to, "{part} "))
    }
}

/// At once: nothing else of this program runs, and Windows doesn't stop to write a report of its own.
fn end(code: u32) -> ! {
    // SAFETY: it ends only this program.
    unsafe { TerminateProcess(GetCurrentProcess(), code) };
    process::abort()
}

/// Windows calls it for a fault that nobody handles, such as reading memory that isn't there.
unsafe extern "system" fn fell(what: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows fills it in, and it's alive during this call.
    let (code, address) = unsafe {
        let record = &*(*what).ExceptionRecord;
        (record.ExceptionCode as u32, record.ExceptionAddress)
    };
    let mut module = null_mut();
    let mut name = [0; MAX_PATH as usize];
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: with these flags the address is only looked up, never read; and `name` has the room it says.
    let long = unsafe {
        if GetModuleHandleExW(flags, address.cast(), &mut module) == 0 {
            0
        } else {
            GetModuleFileNameW(module, name.as_mut_ptr(), MAX_PATH) as usize
        }
    };
    let file = name[..long]
        .rsplit(|c| *c == u16::from(b'\\'))
        .next()
        .unwrap_or(&[]);
    let mut letters = ['\0'; 64];
    let count = letters
        .iter_mut()
        .zip(char::decode_utf16(file.iter().copied()))
        .map(|(to, from)| *to = from.unwrap_or('?'))
        .count();
    let inside = address as usize - module as usize;
    tell(
        "crash",
        format_args!("{}+0x{inside:X}\tfault 0x{code:08X}", Letters(&letters[..count])),
    );
    end(code)
}

struct Letters<'a>(&'a [char]);

impl std::fmt::Display for Letters<'_> {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|letter| write!(to, "{letter}"))
    }
}

/// The Xovê this one was started to watch, if that's what it's for.
pub fn whose() -> Option<Watched> {
    // Whoever can choose these can already open any program as this person.
    // nosemgrep: rust.lang.security.args.args
    let mut given = env::args().skip(1);
    (given.next()? == WATCH)
        .then(|| given.next()?.parse().ok())
        .flatten()
        .map(|handle| Watched {
            handle,
            restarted: given.next().is_some_and(|word| word == RESTARTED),
        })
}

/// The Xovê to watch, as it handed itself over.
pub struct Watched {
    handle: usize,
    restarted: bool,
}

/// What a watched Xovê said while it ran.
#[derive(Debug, Default, PartialEq, Eq)]
struct Heard {
    room: Option<String>,
    sharing: bool,
    /// On the way back since the crash before.
    back: Option<Back>,
    card: bool,
    in_front: bool,
    minimized: bool,
    in_tray: bool,
    closed: bool,
    error: Option<String>,
    place: Option<String>,
}

/// Where someone was when it crashed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Back {
    pub room: String,
    /// They were sharing their screen there.
    pub shared: bool,
}

impl Back {
    /// What a new Xovê is started with, to go back there.
    pub fn handed(&self) -> [String; 3] {
        [BACK, yes_or_no(self.shared), &self.room].map(str::to_owned)
    }

    /// Where the crash screen sends this Xovê, if that's what opened it.
    pub fn given() -> Option<Self> {
        // Whoever can choose these can already open any program as this person, and only a room of theirs is opened.
        // nosemgrep: rust.lang.security.args.args
        Self::read(env::args().skip(1))
    }

    pub(crate) fn read(mut given: impl Iterator<Item = String>) -> Option<Self> {
        (given.next()? == BACK)
            .then(|| Self::said(&given.next()?, &given.next()?))
            .flatten()
    }

    fn said(shared: &str, room: &str) -> Option<Self> {
        let (shared, room) = (shared == "yes", room.trim().to_owned());
        (!room.is_empty()).then_some(Self { room, shared })
    }
}

/// How it ended, when that was a crash.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended {
    pub crash: Crash,
    pub was_in_front: bool,
    pub was_minimized: bool,
    pub was_in_tray: bool,
    /// The room they were in, if any.
    pub back_to: Option<Back>,
    /// A graphics card drew it.
    pub had_card: bool,
    /// The person had closed it already.
    pub was_closed: bool,
    /// It had just opened by itself after another crash.
    pub again: bool,
}

/// Waits for that Xovê to end. Nothing when it ended well.
pub fn wait(watched: Watched) -> Option<Ended> {
    let (restarted, since) = (watched.restarted, Instant::now());
    let watched = watched.handle as HANDLE;
    // Until it ends: then there's nobody to say more.
    let heard = hear(io::stdin().lock());
    // SAFETY: Windows gave this program the handle when it was opened. One that isn't right only makes these fail.
    unsafe {
        let mut code = 0;
        let ended = WaitForSingleObject(watched, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(watched, &mut code) != 0;
        CloseHandle(watched);
        let again = restarted && since.elapsed() < SOON;
        ended.then(|| heard.ended(code, again)).flatten()
    }
}

fn hear(mut from: impl BufRead) -> Heard {
    let mut heard = Heard::default();
    let mut line = Vec::new();
    while matches!(from.read_until(b'\n', &mut line), Ok(1..)) {
        let said = String::from_utf8_lossy(&line);
        let (what, value) = said.split_once(' ').unwrap_or((&said, ""));
        match what {
            "front" => heard.in_front = true,
            "behind" => heard.in_front = false,
            "closed" => heard.closed = true,
            "minimized" => heard.minimized = true,
            "seen" => heard.minimized = false,
            "tray" => heard.in_tray = true,
            "window" => heard.in_tray = false,
            // I'm there, or somewhere else: nothing is on its way any more.
            "room" => {
                heard.room = Some(value.trim().to_owned()).filter(|room| !room.is_empty());
                heard.back = None;
            }
            "back" => {
                heard.back = value
                    .split_once(' ')
                    .and_then(|(shared, room)| Back::said(shared, room))
            }
            "card" => heard.card = true,
            "sharing" => heard.sharing = value.trim() == "yes",
            // The first one: what comes after it is only its consequence.
            "crash" if heard.error.is_none() => {
                let (place, error) = value.split_once('\t').unwrap_or(("", value));
                heard.error = Some(error.trim().to_owned());
                heard.place = Some(place.trim().to_owned()).filter(|place| !place.is_empty());
            }
            _ => {}
        }
        line.clear();
    }
    heard
}

impl Heard {
    fn ended(self, code: u32, again: bool) -> Option<Ended> {
        let shared = self.sharing;
        is_crash(code).then_some(Ended {
            crash: Crash {
                error: self.error,
                place: self.place,
                code,
            },
            was_in_front: self.in_front,
            was_minimized: self.minimized,
            was_in_tray: self.in_tray,
            back_to: self.room.map(|room| Back { room, shared }).or(self.back),
            had_card: self.card,
            was_closed: self.closed,
            again,
        })
    }
}

/// Windows' own faults start with C, and those of programs and libraries with E.
fn is_crash(code: u32) -> bool {
    /// How C libraries end a program that gives up.
    const GAVE_UP: u32 = 3;
    /// Ctrl+C in the terminal.
    const STOPPED: u32 = 0xC000_013A;
    /// Windows was closing it: the person is signing out.
    const LEAVING_WINDOWS: u32 = 0xC000_026B;
    /// It wasn't answering, and the person had Windows close it.
    const NOT_ANSWERING: u32 = 0xCFFF_FFFF;
    code == GAVE_UP
        || matches!(code >> 28, 0xC | 0xE) && ![STOPPED, LEAVING_WINDOWS, NOT_ANSWERING].contains(&code)
}

/// Another Xovê, from the start, with what it's to begin with. It isn't watched by this one.
pub fn reopen(given: &[String]) -> io::Result<()> {
    Command::new(this_program()?)
        .args(given)
        .env_remove(ON_PURPOSE)
        .spawn()
        .map(drop)
}

/// How far a crash on purpose has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
pub enum Stage {
    First,
    Restarted,
    CrashScreen,
}

/// `code`, `memory` and `sudden` are the three kinds of crash, once. With `twice`, the Xovê that opens by itself crashes
/// too, and with `screen` also the crash screen.
#[cfg(debug_assertions)]
pub fn crash_on_purpose(stage: Stage) {
    use std::hint::black_box;
    let Ok(kind) = env::var(ON_PURPOSE) else { return };
    let until = match kind.as_str() {
        "screen" => Stage::CrashScreen,
        "twice" => Stage::Restarted,
        _ => Stage::First,
    };
    if stage > until {
        return;
    }
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(5));
        match kind.as_str() {
            // SAFETY: none. It's meant to crash.
            "memory" => unsafe { black_box(8 as *mut u32).write_volatile(1) },
            "sudden" => process::abort(),
            _ => panic!("on purpose"),
        }
    });
}

#[cfg(not(debug_assertions))]
pub fn crash_on_purpose(_: Stage) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_crash_is_a_crash() {
        for code in [OURS, 0xC000_0005, 0xC000_0409, 0xC000_00FD, 0xE06D_7363, 3] {
            assert!(is_crash(code), "{code:X}");
        }
        // Closed; the Task Manager; other programs that end one; the terminal; Windows shutting down; not answering.
        for code in [0, 1, u32::MAX, 0xC000_013A, 0x4001_0004, 0xC000_026B, 0xCFFF_FFFF] {
            assert!(!is_crash(code), "{code:X}");
        }
    }

    #[test]
    fn it_hears_who_was_in_front_and_the_first_error() {
        let said = "front \nminimized \nseen \nbehind \nminimized \nfront \ncrash app/src/a.rs:3\tit broke: badly \ncrash b\tanother\n";
        let ended = hear(said.as_bytes()).ended(OURS, false).unwrap();
        assert!(ended.was_in_front && ended.was_minimized && !ended.again);
        assert_eq!(ended.crash.error.as_deref(), Some("it broke: badly"));
        assert_eq!(ended.crash.place.as_deref(), Some("app/src/a.rs:3"));
        let in_tray = |said: &[u8]| hear(said).ended(OURS, false).unwrap().was_in_tray;
        assert!(!ended.was_in_tray && in_tray(b"tray \n") && !in_tray(b"tray \nwindow \n"));
        assert!(!ended.was_closed && hear(&b"closed \n"[..]).ended(OURS, false).unwrap().was_closed);
        assert_eq!(ended.back_to, None);
        let heard = |said: &[u8]| hear(said).ended(OURS, false).unwrap().back_to;
        let sofa = |shared| {
            let room = "SOFA0000".to_owned();
            Some(Back { room, shared })
        };
        assert_eq!(heard(b"room SOFA0000\n"), sofa(false));
        assert_eq!(heard(b"room SOFA0000\nroom \n"), None);
        // Only a share that was still going is one that the crash ended.
        assert_eq!(heard(b"room SOFA0000\nsharing yes\n"), sofa(true));
        assert_eq!(heard(b"sharing yes\nroom SOFA0000\nsharing no\n"), sofa(false));
        // It crashed again on the way back, and what the first one was doing is still true.
        assert_eq!(heard(b"back yes SOFA0000\nsharing no\n"), sofa(true));
        assert_eq!(heard(b"back no SOFA0000\n"), sofa(false));
        assert_eq!(heard(b"back yes SOFA0000\nback \n"), None);
        assert_eq!(heard(b"back yes SOFA0000\nroom SOFA0000\n"), sofa(false));
        assert_eq!(heard(b"back yes SOFA0000\nroom SOFA0000\nroom \n"), None);
        assert!(hear(&b"card \n"[..]).ended(OURS, false).unwrap().had_card && !ended.had_card);
        // An error with no place in the code.
        let ended = hear(&b"crash \tno screen\n"[..]).ended(OURS, false).unwrap();
        assert_eq!(ended.crash.error.as_deref(), Some("no screen"));
        assert_eq!(ended.crash.place, None);
        // Cut in the middle, or something it doesn't know: what it heard still counts.
        let heard = hear(&b"front \nbehind \nnew thing\n\nerr\xff"[..]);
        assert_eq!(heard, Heard::default());
        assert_eq!(heard.ended(0, true), None);
    }

    #[test]
    fn the_crash_screen_sends_the_next_one_back_to_the_room() {
        for shared in [true, false] {
            let room = "SOFA0000".to_owned();
            let back = Back { room, shared };
            assert_eq!(Back::read(back.handed().into_iter()), Some(back));
        }
        for given in [
            &[][..],
            &["--link", "http://a", "xove://b"],
            &["--back", "yes"],
            &["--back", "yes", ""],
        ] {
            assert_eq!(Back::read(given.iter().map(|word| (*word).to_owned())), None);
        }
    }

    #[test]
    fn an_error_of_many_lines_is_one() {
        assert_eq!(
            OneLine("a\r\nb\tc")
                .to_string()
                .split_whitespace()
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert!(!OneLine("a\r\n\tb").to_string().contains(['\r', '\n', '\t']));
    }
}
