//! A hidden copy of Xovê that waits for this one to end, and says if it was a crash. A crashed program can't be trusted
//! to do anything, and some crashes end it before any of its code can run.
use crate::crash::{Crash, short};
use std::{
    env,
    io::{self, BufRead, Cursor, Write},
    os::windows::process::CommandExt,
    panic,
    process::{self, ChildStdin, Command, Stdio},
    ptr::null_mut,
    sync::Mutex,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, MAX_PATH},
    System::{
        Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter},
        LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleFileNameW, GetModuleHandleExW,
        },
        Threading::{
            CREATE_NO_WINDOW, GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, TerminateProcess, WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

const WATCH: &str = "--watch";
/// How this program ends after an error of ours. Any number that Windows doesn't use.
const OURS: u32 = 0xE058_4F56;
/// What only the running Xovê may have.
const NOT_FOR_THE_COPY: [&str; 2] = ["XOVE_SESSION", "XOVE_LIVEKIT_TOKEN"];
/// Crashes it on purpose, to try all of this. Not in the version people get.
const ON_PURPOSE: &str = "XOVE_CRASH";

/// The way to the copy, and its number. When this Xovê ends, however it does, Windows closes it.
static COPY: Mutex<Option<(ChildStdin, u32)>> = Mutex::new(None);

/// Starts the copy, and has Windows' faults say what they were.
pub fn start() -> io::Result<()> {
    let mut copy = Command::new(env::current_exe()?);
    copy.args([WATCH, &process::id().to_string()])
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

/// An error in any part of the program ends it, instead of leaving a window with nothing working behind it.
pub fn end_with_any_error() {
    let said = panic::take_hook();
    panic::set_hook(Box::new(move |what| {
        said(what);
        let error = what.payload_as_str().unwrap_or("no words");
        tell("error", format_args!("{}", OneLine(error)));
        if let Some(at) = what.location() {
            tell("place", format_args!("{}:{}", short(at.file()), at.line()));
        }
        end(OURS);
    }));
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

/// One line for the copy. Without asking for memory or waiting: it also runs in the middle of a crash.
fn tell(what: &str, value: std::fmt::Arguments) {
    let mut line = [0; 1024];
    let mut room = Cursor::new(&mut line[..1023]);
    // What doesn't fit is left out.
    let _ = write!(room, "{what} {value}");
    let long = room.position() as usize;
    line[long] = b'\n';
    if let Ok(mut copy) = COPY.try_lock()
        && let Some((way, _)) = &mut *copy
    {
        let _ = way.write_all(&line[..=long]);
    }
}

struct OneLine<'a>(&'a str);

impl std::fmt::Display for OneLine<'_> {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0
            .split(['\r', '\n'])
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
    tell("error", format_args!("fault 0x{code:08X}"));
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
        "place",
        format_args!("{}+0x{inside:X}", Letters(&letters[..count])),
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
pub fn whose() -> Option<u32> {
    let mut given = env::args().skip(1);
    (given.next()? == WATCH)
        .then(|| given.next()?.parse().ok())
        .flatten()
}

/// What a watched Xovê said while it ran.
#[derive(Debug, Default, PartialEq, Eq)]
struct Heard {
    in_front: bool,
    error: Option<String>,
    place: Option<String>,
}

/// How it ended, when that was a crash.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended {
    pub crash: Crash,
    pub was_in_front: bool,
}

/// Waits for the Xovê with this number to end. Nothing when it ended well.
pub fn wait(number: u32) -> Option<Ended> {
    // SAFETY: calls with nothing to keep alive but the handle, which is closed at the end and only there.
    unsafe {
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let watched = OpenProcess(access, 0, number);
        if watched.is_null() {
            return None;
        }
        // Until it ends: then there's nobody to say more.
        let heard = hear(io::stdin().lock());
        WaitForSingleObject(watched, INFINITE);
        let mut code = 0;
        let known = GetExitCodeProcess(watched, &mut code) != 0;
        CloseHandle(watched);
        known.then(|| heard.ended(code)).flatten()
    }
}

fn hear(mut from: impl BufRead) -> Heard {
    let mut heard = Heard::default();
    let mut line = Vec::new();
    while matches!(from.read_until(b'\n', &mut line), Ok(1..)) {
        let said = String::from_utf8_lossy(&line);
        let (what, value) = said.split_once(' ').unwrap_or((&said, ""));
        let value = Some(value.trim().to_owned());
        match what {
            "front" => heard.in_front = true,
            "behind" => heard.in_front = false,
            // The first one: what comes after it is only its consequence.
            "error" if heard.error.is_none() => heard.error = value,
            "place" if heard.place.is_none() => heard.place = value,
            _ => {}
        }
        line.clear();
    }
    heard
}

impl Heard {
    fn ended(self, code: u32) -> Option<Ended> {
        is_crash(code).then_some(Ended {
            crash: Crash {
                error: self.error,
                place: self.place,
                code,
            },
            was_in_front: self.in_front,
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

/// Another Xovê, from the start. It isn't watched by this one.
pub fn open_again() -> io::Result<()> {
    Command::new(env::current_exe()?)
        .env_remove(ON_PURPOSE)
        .spawn()
        .map(drop)
}

/// `code`, `memory` and `sudden` are the three kinds of crash. With `screen`, the crash screen crashes too.
#[cfg(debug_assertions)]
pub fn crash_on_purpose(on_the_screen: bool) {
    use std::{hint::black_box, thread, time::Duration};
    let Ok(kind) = env::var(ON_PURPOSE) else { return };
    if on_the_screen && kind != "screen" {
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
pub fn crash_on_purpose(_: bool) {}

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
        let said =
            "front \nbehind \nfront \nerror it broke: badly \nplace app/src/a.rs:3\nerror another\nplace b\n";
        let ended = hear(said.as_bytes()).ended(OURS).unwrap();
        assert!(ended.was_in_front);
        assert_eq!(ended.crash.error.as_deref(), Some("it broke: badly"));
        assert_eq!(ended.crash.place.as_deref(), Some("app/src/a.rs:3"));
        // Cut in the middle, or something it doesn't know: what it heard still counts.
        let heard = hear(&b"front \nbehind \nnew thing\n\nerr\xff"[..]);
        assert_eq!(heard, Heard::default());
        assert_eq!(heard.ended(0), None);
    }

    #[test]
    fn an_error_of_many_lines_is_one() {
        assert_eq!(
            OneLine("a\r\nb\nc")
                .to_string()
                .split_whitespace()
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert!(!OneLine("a\r\nb").to_string().contains(['\r', '\n']));
    }
}
