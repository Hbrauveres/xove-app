//! The program that records: Xovê, opened by Xovê to do only this. One thread asks Windows for the sound, and may be kept
//! waiting for ever. The other one never does, so it always sees when it's time to end, and ends both.
use super::{listen::Listener, programs};
use anyhow::{Result, bail};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType, WriteFile},
        System::Threading::*,
    },
    core::{Owned, PWSTR},
};
use xove_core::{
    recording::{AT_ONCE, Word},
    sound::{OFFERED, Process, Target, brings},
};

/// The word that says it. Four more follow: its way to Xovê, Xovê, the way to be told to stop, and what to record.
pub const RECORD: &str = "--record";
/// The longest that Windows is waited for at once.
pub const ROUND: Duration = Duration::from_millis(200);
/// How many words can wait for Xovê, about a hundredth of a second each. When it doesn't hear them, the new ones are left
/// out.
const WAITING: usize = 20;
/// How often it looks whether it's time to end.
const LOOK: Duration = Duration::from_millis(50);
/// How long the sound has to be let go of.
pub const LEAVES: Duration = Duration::from_secs(1);
/// How it ends when it wasn't Xovê that opened it.
const REFUSED: u32 = 2;

/// Windows' side of it, or a made-up one.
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
        record(given, Listener::start);
    }
}

/// Records what the words say until it's told to stop, or Xovê ends.
pub fn record<E: Ear>(
    given: impl Iterator<Item = String>,
    open: impl FnOnce(Target, &AtomicBool) -> Result<E> + Send + 'static,
) -> ! {
    end(Job::taken(given).map_or(REFUSED, |job| job.work(open)))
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
    target: Target,
}

impl Job {
    /// None unless it's Xovê that opened this program, and gave it all of that.
    fn taken(given: impl Iterator<Item = String>) -> Option<Self> {
        let given: Vec<_> = given.take(5).collect();
        let [way, xove, stop, target] = &given[..] else {
            return None;
        };
        let target = Target::read(target)?;
        let handle = |number: &String| number.parse::<usize>().ok().map(|it| HANDLE(it as *mut _));
        let (way, xove, stop) = (handle(way)?, handle(xove)?, handle(stop)?);
        // SAFETY: only questions, and a number that isn't a handle of this program is no answer. After them they're ours: Xovê
        // gave this program its own.
        unsafe {
            let right = GetFileType(way) == FILE_TYPE_PIPE
                && WaitForSingleObject(stop, 0) == WAIT_TIMEOUT
                && opened_this(xove);
            right.then(|| Self {
                way: Owned::new(way),
                xove: Owned::new(xove),
                stop: Owned::new(stop),
                target,
            })
        }
    }

    fn work<E: Ear>(self, open: impl FnOnce(Target, &AtomicBool) -> Result<E> + Send + 'static) -> u32 {
        let (tell, told) = sync_channel(WAITING);
        let over = Arc::new(AtomicBool::new(false));
        let (target, stops) = (self.target, over.clone());
        let ears = std::thread::Builder::new().name("the sound".into());
        let ears = ears.spawn(move || {
            if let Err(e) = listen(target, open, &tell, &stops) {
                let _ = tell.send(Word::Failed(format!("{e:#}")));
            }
        });
        if ears.is_err() {
            return 1;
        }
        let mut leaves: Option<Instant> = None;
        loop {
            match told.recv_timeout(LOOK) {
                Ok(word) if leaves.is_none() => {
                    if !self.say(&word) {
                        leaves = Some(Instant::now());
                    }
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return 0,
            }
            if is_over(&self.stop) || is_over(&self.xove) {
                leaves.get_or_insert_with(Instant::now);
            }
            if let Some(since) = leaves {
                over.store(true, Ordering::Release);
                if since.elapsed() > LEAVES {
                    return 1;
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

/// The thread that Windows may keep.
fn listen<E: Ear>(
    target: Target,
    open: impl FnOnce(Target, &AtomicBool) -> Result<E>,
    tell: &SyncSender<Word>,
    over: &AtomicBool,
) -> Result<()> {
    if records_xove(target, &programs::all()?) {
        bail!("that would record Xovê itself");
    }
    let mut ear = open(target, over)?;
    // Whoever hears nothing has no room for more, and what's late is worth nothing.
    let says = |word| drop(tell.try_send(word));
    says(Word::Ready);
    while !over.load(Ordering::Acquire) {
        ear.wait(ROUND);
        let mut quiet = true;
        while !over.load(Ordering::Acquire)
            && let Some(samples) = ear.read()?
        {
            quiet = false;
            samples
                .chunks(AT_ONCE)
                .for_each(|some| says(Word::Samples(some.to_vec())));
        }
        if quiet {
            says(Word::Quiet);
        }
    }
    Ok(())
}

/// Xovê opened this program, so whoever has Xovê's sound opened this one too.
fn records_xove(target: Target, all: &[Process]) -> bool {
    matches!(target, Target::Program(id) if brings(id, std::process::id(), all))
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
            &["all"],
            &["0", "0", "0", "all"],
            &["1", "2", "3", "all"],
            &["x", "y", "z", "all"],
            &["1", "2", "3", "all", "more"],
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

    #[test]
    fn it_refuses_to_record_itself_and_who_opened_it() {
        let all = programs::all().unwrap();
        let own = std::process::id();
        let opener = all.iter().find(|one| one.id == own).unwrap().parent;
        for id in [0, own, opener] {
            assert!(records_xove(Target::Program(id), &all), "{id}");
        }
        assert!(!records_xove(Target::Program(u32::MAX), &all));
        assert!(!records_xove(Target::AllButXove, &all));
    }
}
