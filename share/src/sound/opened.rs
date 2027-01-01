//! The program that records, seen from Xovê: opening it, hearing it and ending it. Nothing here waits for it.
use super::recorder::RECORD;
use anyhow::{Context, Result};
use std::{ffi::OsString, os::windows::ffi::OsStrExt, path::PathBuf, time::Duration};
use windows::{
    Win32::{
        Foundation::{
            DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation,
            WAIT_OBJECT_0,
        },
        Storage::FileSystem::{ReadFile, WriteFile},
        System::{
            Pipes::{CreatePipe, PIPE_NOWAIT, PeekNamedPipe, SetNamedPipeHandleState},
            Threading::*,
        },
    },
    core::{HSTRING, Owned, PWSTR},
};
use xove_core::sound::OFFERED;

/// How much can wait between the two programs: a sixth of a second. When it's full, what records leaves out the rest.
const FULL: u32 = 65_536;
/// How much is told at once.
const PIECE: usize = 4_096;
/// How long Windows may take to end a program that's told to.
const ENDS: Duration = Duration::from_millis(500);

/// What's opened, and the first words it's given.
pub struct Program {
    pub path: PathBuf,
    pub words: Vec<String>,
}

impl Program {
    /// Xovê itself, which then does nothing else.
    pub fn recorder() -> Result<Self> {
        anyhow::ensure!(OFFERED, "recording isn't offered");
        Ok(Self {
            // Windows says it, not whoever opened Xovê, and it decides nothing about what's allowed.
            // nosemgrep: rust.lang.security.current-exe.current-exe
            path: std::env::current_exe()?,
            words: Vec::new(),
        })
    }
}

/// It ends when the way to it closes, which is when this goes. `end` also sees that it does.
pub struct Opened {
    process: Owned<HANDLE>,
    says: Owned<HANDLE>,
    stop: Owned<HANDLE>,
    orders: Owned<HANDLE>,
    /// What it was told that isn't on its way yet.
    untold: Vec<u8>,
}

impl Opened {
    /// The way between the two has no name that a third one could open: the program is given its end of it, a way to know
    /// that Xovê ended, and one to be told to stop, and one to be told what to record. It gets nothing else that Xovê has open.
    pub fn open(program: &Program) -> Result<Self> {
        let (mut says, mut tells) = (HANDLE::default(), HANDLE::default());
        let (mut hears, mut orders) = (HANDLE::default(), HANDLE::default());
        // SAFETY: plain calls, whose answers are checked. Each handle has one owner, and what's passed lives through each.
        unsafe {
            CreatePipe(&mut says, &mut tells, None, FULL)?;
            let (says, tells) = (Owned::new(says), Owned::new(tells));
            SetHandleInformation(*tells, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
            CreatePipe(&mut hears, &mut orders, None, FULL)?;
            let (hears, orders) = (Owned::new(hears), Owned::new(orders));
            SetHandleInformation(*hears, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
            // Only this end: what has no room there stays in `untold`, and isn't waited for.
            SetNamedPipeHandleState(*orders, Some(&PIPE_NOWAIT), None, None)?;
            let stop = Owned::new(CreateEventW(None, true, false, None)?);
            let stops = to_hand(*stop, PROCESS_SYNCHRONIZE)?;
            let xove = to_hand(
                GetCurrentProcess(),
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            )?;
            let process = start(program, [*tells, *xove, *stops, *hears])?;
            Ok(Self {
                process,
                says,
                stop,
                orders,
                untold: Vec::new(),
            })
        }
    }

    /// What it said since the last time, at most as much as can wait. An error when it ended, or closed its end.
    pub fn hear(&self, into: &mut Vec<u8>) -> Result<()> {
        read_what_is_there(&self.says, into)
    }

    /// Goes after what was told before. It's on its way once `is_told`, which has to be asked until then.
    pub fn tell(&mut self, what: &[u8]) {
        self.untold.extend_from_slice(what);
    }

    /// Never waits. An error when it ended, or closed its end.
    pub fn is_told(&mut self) -> Result<bool> {
        while !self.untold.is_empty() {
            // What doesn't fit whole doesn't go at all.
            let some = &self.untold[..self.untold.len().min(PIECE)];
            let mut went = 0;
            // SAFETY: the way is ours, and the bytes live through the call.
            unsafe { WriteFile(*self.orders, Some(some), Some(&mut went), None) }.context("it ended")?;
            if went == 0 {
                return Ok(false);
            }
            self.untold.drain(..went as usize);
        }
        Ok(true)
    }

    /// It gets `time` to let go of the sound as Windows asks, and then it's ended. Whether it's gone.
    pub fn end(self, time: Duration) -> bool {
        let process = self.ask_to_end();
        is_gone(&process, time) || {
            // SAFETY: a program that we opened.
            let _ = unsafe { TerminateProcess(*process, 1) };
            is_gone(&process, ENDS)
        }
    }

    fn ask_to_end(self) -> Owned<HANDLE> {
        // SAFETY: the event is ours.
        let _ = unsafe { SetEvent(*self.stop) };
        // The ways between the two close here: it may be waiting to say something.
        self.process
    }

    #[cfg(test)]
    pub fn end_by_itself(self, time: Duration) -> bool {
        is_gone(&self.ask_to_end(), time)
    }

    #[cfg(test)]
    pub fn way(&self) -> HANDLE {
        *self.says
    }
}

/// Only what's there already, and at most as much as can wait. An error when nobody is at the other end.
pub fn read_what_is_there(way: &Owned<HANDLE>, into: &mut Vec<u8>) -> Result<()> {
    into.clear();
    let mut there = 0;
    // SAFETY: only as much as is there is asked for, so it never waits, and `into` has room for it.
    unsafe {
        PeekNamedPipe(**way, None, 0, None, Some(&mut there), None).context("it ended")?;
        if there > 0 {
            into.resize(there.min(FULL) as usize, 0);
            let mut came = 0;
            ReadFile(**way, Some(into), Some(&mut came), None).context("it ended")?;
            into.truncate(came as usize);
        }
    }
    Ok(())
}

fn is_gone(process: &Owned<HANDLE>, time: Duration) -> bool {
    // SAFETY: the handle is ours, and open.
    unsafe { WaitForSingleObject(**process, time.as_millis() as u32) == WAIT_OBJECT_0 }
}

/// One of ours, as the other program gets it: to do only `what` with it.
///
/// SAFETY: `what` is open.
unsafe fn to_hand(what: HANDLE, access: PROCESS_ACCESS_RIGHTS) -> Result<Owned<HANDLE>> {
    let mut handed = HANDLE::default();
    // SAFETY: said above, and `handed` is ours to fill.
    unsafe {
        let me = GetCurrentProcess();
        DuplicateHandle(
            me,
            what,
            me,
            &mut handed,
            access.0,
            true,
            DUPLICATE_HANDLE_OPTIONS(0),
        )?;
        Ok(Owned::new(handed))
    }
}

/// SAFETY: `handed` are open, and may be handed on.
unsafe fn start(program: &Program, handed: [HANDLE; 4]) -> Result<Owned<HANDLE>> {
    let mut line = format!("\"{}\"", program.path.display());
    let numbers = handed.map(|handle| (handle.0 as usize).to_string());
    let words = program.words.iter().map(String::as_str);
    let ours = [RECORD].into_iter().chain(numbers.iter().map(String::as_str));
    for word in words.chain(ours) {
        line.push(' ');
        line.push_str(word);
    }
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let around = surroundings(std::env::vars_os());
    // SAFETY: what's passed lives until the program is open, and the list says how much room it needs.
    unsafe {
        let mut size = 0;
        // It only says the size, as an error.
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
        let mut room = vec![0_usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
        let only = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(handed.as_ptr().cast()),
            size_of_val(&handed),
            None,
            None,
        );
        let how = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_of::<STARTUPINFOEXW>() as u32,
                // The mouse doesn't say that something opens.
                dwFlags: STARTF_FORCEOFFFEEDBACK,
                ..Default::default()
            },
            lpAttributeList: list,
        };
        let mut opened = PROCESS_INFORMATION::default();
        let done = only.and_then(|()| {
            CreateProcessW(
                &HSTRING::from(program.path.as_path()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                Some(around.as_ptr().cast()),
                None,
                &how.StartupInfo,
                &mut opened,
            )
        });
        DeleteProcThreadAttributeList(list);
        done.context("what records can't be opened")?;
        drop(Owned::new(opened.hThread));
        Ok(Owned::new(opened.hProcess))
    }
}

/// The settings it's started with: Windows' own, and none of Xovê's, which may have a session.
fn surroundings(all: impl Iterator<Item = (OsString, OsString)>) -> Vec<u16> {
    let kept = all.filter(|(name, _)| {
        let name = name.to_string_lossy().to_ascii_uppercase();
        !name.starts_with("XOVE_")
    });
    let mut block: Vec<u16> = kept
        .flat_map(|(name, value)| {
            let name = name.encode_wide().chain([u16::from(b'=')]);
            name.chain(value.encode_wide()).chain([0]).collect::<Vec<_>>()
        })
        .collect();
    block.push(0);
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_none_of_xoves_settings() {
        let all = [
            ("PATH", r"C:\é"),
            ("XOVE_SESSION", "secret"),
            ("xove_x", "y"),
            ("Z", ""),
        ];
        let block = surroundings(all.map(|(name, value)| (name.into(), value.into())).into_iter());
        assert_eq!(String::from_utf16(&block).unwrap(), "PATH=C:\\é\0Z=\0\0");
    }
}
