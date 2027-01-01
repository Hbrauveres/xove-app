//! The program that records: Xovê, opened by Xovê to do only this. Its first thread never asks Windows for a sound, which may
//! keep whoever does waiting for ever: it does what Xovê says, adds up what the others hear (`desk.rs`), always sees when
//! it's time to end, and ends them all.
use super::{
    desk::{Desk, Ears},
    listen::ThisPc,
    opened::read_what_is_there,
    programs,
};
use anyhow::Result;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType, WriteFile},
        System::Threading::*,
    },
    core::{Owned, PWSTR},
};
use xove_core::{
    recording::{Orders, Word},
    sound::{Beat, OFFERED},
};

/// The word that says it. Four more follow: its way to Xovê, Xovê, the way to be told to stop, and the one on which Xovê says
/// what to record.
pub const RECORD: &str = "--record";
/// The longest that Windows is waited for at once, and that Xovê hears nothing.
pub const ROUND: Duration = Duration::from_millis(200);
/// How often it looks for what came, and whether it's time to end.
const LOOK: Duration = Duration::from_millis(5);
/// How long the sound has to be let go of.
pub const LEAVES: Duration = Duration::from_secs(1);
/// How it ends when it wasn't Xovê that opened it.
const REFUSED: u32 = 2;

/// One sound that Windows records, or a made-up one.
pub trait Ear {
    /// Until there may be something, and never longer than that.
    fn wait(&mut self, at_most: Duration);
    /// The next of what came, if there's more.
    fn read(&mut self) -> Result<Option<Vec<[f32; 2]>>>;
}

/// Does nothing, unless this program was opened to record: then it never comes back. To be asked before anything else.
pub fn record_if_asked() {
    // Whoever can choose these can already open any program as this person, and `Job::taken` checks who it is.
    // nosemgrep: rust.lang.security.args.args
    let mut given = std::env::args().skip(1);
    if given.next().as_deref() == Some(RECORD) {
        if !OFFERED {
            end(REFUSED);
        }
        record(given, ThisPc);
    }
}

/// Records what Xovê says until it's told to stop, or Xovê ends.
pub fn record(given: impl Iterator<Item = String>, ears: impl Ears) -> ! {
    end(Job::taken(given).map_or(REFUSED, |job| job.work(ears)))
}

/// At once: a thread that Windows keeps waiting isn't asked.
pub fn end(code: u32) -> ! {
    // SAFETY: it ends only this program.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), code) };
    std::process::abort()
}

struct Job {
    way: Owned<HANDLE>,
    xove: Owned<HANDLE>,
    stop: Owned<HANDLE>,
    orders: Owned<HANDLE>,
}

impl Job {
    /// None unless it's Xovê that opened this program, and gave it all of that.
    fn taken(given: impl Iterator<Item = String>) -> Option<Self> {
        let given: Vec<_> = given.take(5).collect();
        let [way, xove, stop, orders] = &given[..] else {
            return None;
        };
        let handle = |number: &String| number.parse::<usize>().ok().map(|it| HANDLE(it as *mut _));
        let (way, xove, stop, orders) = (handle(way)?, handle(xove)?, handle(stop)?, handle(orders)?);
        // SAFETY: only questions, and a number that isn't a handle of this program is no answer. After them they're ours: Xovê
        // gave this program its own.
        unsafe {
            let right = GetFileType(way) == FILE_TYPE_PIPE
                && GetFileType(orders) == FILE_TYPE_PIPE
                && way != orders
                && WaitForSingleObject(stop, 0) == WAIT_TIMEOUT
                && opened_this(xove);
            right.then(|| Self {
                way: Owned::new(way),
                xove: Owned::new(xove),
                stop: Owned::new(stop),
                orders: Owned::new(orders),
            })
        }
    }

    fn work(self, ears: impl Ears) -> u32 {
        // SAFETY: this thread, which is ours.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
        // What `taken` checked is that Xovê opened this program.
        let Ok(xove) = programs::opener() else { return 1 };
        let mut desk = Desk::new(ears, xove);
        self.follow(&mut desk);
        desk.let_go();
        let leaves = Instant::now();
        while !desk.is_gone() {
            if leaves.elapsed() > LEAVES {
                return 1;
            }
            std::thread::sleep(LOOK);
        }
        0
    }

    /// Until it's told to stop, Xovê is gone, or nothing can be recorded.
    fn follow(&self, desk: &mut Desk<impl Ears>) {
        let (began, mut beat) = (Instant::now(), Beat::default());
        let (mut orders, mut came, mut spoke) = (Orders::default(), Vec::new(), Duration::ZERO);
        while !is_over(&self.stop) && !is_over(&self.xove) {
            std::thread::sleep(LOOK);
            let now = began.elapsed();
            let mut says = Vec::new();
            if read_what_is_there(&self.orders, &mut came).is_err() {
                return;
            }
            match orders.came(&came) {
                Ok(all) => {
                    for order in all {
                        desk.follow(order.record, now);
                        says.push(Word::Took(order.number));
                    }
                }
                Err(_) => says.push(Word::Failed("Xovê says something else".into())),
            }
            says.extend(desk.step(now));
            for _ in 0..beat.due(now) {
                says.extend(desk.part().map(Word::Samples));
            }
            if says.is_empty() && now.saturating_sub(spoke) >= ROUND {
                says.push(Word::Quiet);
            }
            for word in says {
                spoke = now;
                if !self.say(&word) || matches!(word, Word::Failed(_)) {
                    return;
                }
            }
        }
    }

    /// It waits while Xovê doesn't hear. Whether there's still a Xovê at the other end.
    fn say(&self, word: &Word) -> bool {
        let bytes = word.bytes();
        let mut left = &bytes[..];
        while !left.is_empty() {
            let mut went = 0;
            // SAFETY: the way is this program's, and the bytes live through the call.
            if unsafe { WriteFile(*self.way, Some(left), Some(&mut went), None) }.is_err() {
                return false;
            }
            left = &left[went as usize..];
        }
        true
    }
}

fn is_over(what: &Owned<HANDLE>) -> bool {
    // SAFETY: a question about a handle that's open.
    unsafe { WaitForSingleObject(**what, 0) == WAIT_OBJECT_0 }
}

/// Whether it's the program that opened this one, and the same as this one.
///
/// SAFETY: it may be any number, and isn't kept.
unsafe fn opened_this(xove: HANDLE) -> bool {
    // SAFETY: said above.
    let (id, its) = unsafe { (GetProcessId(xove), file_of(xove)) };
    let opened = programs::opener().is_ok_and(|opener| opener == id);
    // SAFETY: this program itself.
    id != 0 && opened && its.is_some() && its == unsafe { file_of(GetCurrentProcess()) }
}

/// Where a program's file is.
///
/// SAFETY: as `opened_this`.
unsafe fn file_of(program: HANDLE) -> Option<Vec<u16>> {
    let mut name = vec![0; 32_768];
    let mut long = name.len() as u32;
    // SAFETY: `name` has the room it says.
    unsafe {
        QueryFullProcessImageNameW(program, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut long).ok()?;
    }
    name.truncate(long as usize);
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(words: &[&str]) -> bool {
        Job::taken(words.iter().map(|word| (*word).to_owned())).is_some()
    }

    #[test]
    fn words_alone_never_make_it_record() {
        for words in [
            &[][..],
            &["4"],
            &["0", "0", "0", "0"],
            &["1", "2", "3", "4"],
            &["x", "y", "z", "w"],
            &["1", "2", "3", "4", "5"],
        ] {
            assert!(!taken(words), "{words:?}");
        }
    }

    #[test]
    fn only_the_same_program_that_opened_it_can_ask() {
        let all = programs::all().unwrap();
        let own = all.iter().find(|one| one.id == std::process::id()).unwrap();
        // SAFETY: questions about programs that are open: this one, and the one that opened it.
        unsafe {
            assert!(!opened_this(GetCurrentProcess()), "it didn't open itself");
            let opener = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, own.parent).unwrap();
            let opener = Owned::new(opener);
            assert!(file_of(*opener).is_some());
            assert!(!opened_this(*opener), "it's another program");
            assert!(!opened_this(HANDLE(0x7FF0 as *mut _)));
        }
    }
}
