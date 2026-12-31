//! Keeps Windows from turning the display off while I watch someone, and the PC from sleeping while I watch or share.
use std::sync::Mutex;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Power::{
            POWER_REQUEST_TYPE, PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired,
            PowerRequestSystemRequired, PowerSetRequest,
        },
        SystemServices::POWER_REQUEST_CONTEXT_VERSION,
        Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
    },
};

/// None until the program starts it, so no test keeps a PC awake.
static AWAKE: Mutex<Option<Awake<Request>>> = Mutex::new(None);

/// From now on what's said here counts. Without it Xovê works the same, and Windows sleeps as it's set to.
pub fn start() {
    match Request::new() {
        Ok(request) => *open() = Some(Awake::new(request)),
        Err(error) => eprintln!("Windows can't be kept awake: {error}"),
    }
}

/// Whether someone's video shows here now.
pub fn watching(yes: bool) {
    if let Some(awake) = &mut *open() {
        awake.needs(|needs| needs.watching = yes);
    }
}

pub fn sharing(yes: bool) {
    if let Some(awake) = &mut *open() {
        awake.needs(|needs| needs.sharing = yes);
    }
}

/// Whether my camera is on.
pub fn filming(yes: bool) {
    if let Some(awake) = &mut *open() {
        awake.needs(|needs| needs.filming = yes);
    }
}

/// Xovê closes: nothing is asked of Windows any more.
pub fn ends() {
    drop(open().take());
}

fn open() -> std::sync::MutexGuard<'static, Option<Awake<Request>>> {
    AWAKE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Needs {
    watching: bool,
    sharing: bool,
    filming: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keep {
    Display,
    System,
}

impl Needs {
    /// Whoever only shares may be away from the PC, with its display off.
    fn keep(self, what: Keep) -> bool {
        match what {
            Keep::Display => self.watching,
            // Windows asks for both when the display is to stay on.
            Keep::System => self.watching || self.sharing || self.filming,
        }
    }
}

trait Asks {
    fn ask(&mut self, what: Keep, on: bool);
}

struct Awake<A> {
    needs: Needs,
    windows: A,
}

impl<A: Asks> Awake<A> {
    fn new(windows: A) -> Self {
        Self {
            needs: Needs::default(),
            windows,
        }
    }

    /// Windows counts what it's asked, so only a change is said.
    fn needs(&mut self, change: impl FnOnce(&mut Needs)) {
        let before = self.needs;
        change(&mut self.needs);
        for what in [Keep::System, Keep::Display] {
            let on = self.needs.keep(what);
            if on != before.keep(what) {
                self.windows.ask(what, on);
            }
        }
    }
}

/// Windows' own object for it. Unlike `SetThreadExecutionState`, it belongs to no thread.
struct Request(HANDLE);

// SAFETY: a power request's handle can be used and closed from any thread.
unsafe impl Send for Request {}

impl Request {
    fn new() -> std::io::Result<Self> {
        // What `powercfg /requests` shows.
        let mut why: Vec<u16> = "Xovê is showing or sharing a stream\0".encode_utf16().collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: why.as_mut_ptr(),
            },
        };
        // SAFETY: the context and its words, which end in a zero, live until the call returns, and Windows copies them.
        let handle = unsafe { PowerCreateRequest(&raw const context) };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(handle))
    }
}

impl Asks for Request {
    fn ask(&mut self, what: Keep, on: bool) {
        let kind: POWER_REQUEST_TYPE = match what {
            Keep::Display => PowerRequestDisplayRequired,
            Keep::System => PowerRequestSystemRequired,
        };
        // SAFETY: the handle is this object's own, open until it's dropped.
        let done = unsafe {
            if on {
                PowerSetRequest(self.0, kind)
            } else {
                PowerClearRequest(self.0, kind)
            }
        };
        if done == 0 {
            let error = std::io::Error::last_os_error();
            eprintln!("Windows wouldn't change what it keeps on: {error}");
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: the handle is this object's own, and nothing uses it after this. Closing it ends what it asked for.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Asks for Vec<(Keep, bool)> {
        fn ask(&mut self, what: Keep, on: bool) {
            self.push((what, on));
        }
    }

    #[test]
    fn the_display_stays_on_only_for_who_watches_and_the_pc_awake_for_who_shares_too() {
        use Keep::{Display, System};
        let mut awake = Awake::new(Vec::new());
        let mut says = |watching, sharing| {
            awake.needs(|needs| {
                *needs = Needs {
                    watching,
                    sharing,
                    filming: false,
                }
            });
            std::mem::take(&mut awake.windows)
        };
        assert_eq!(says(false, false), []);
        assert_eq!(says(false, true), [(System, true)]);
        assert_eq!(says(true, true), [(Display, true)]);
        assert_eq!(says(true, true), [], "Windows counts them: never twice");
        assert_eq!(says(true, false), []);
        assert_eq!(says(false, false), [(System, false), (Display, false)]);
        assert_eq!(says(true, false), [(System, true), (Display, true)]);
        assert_eq!(says(false, true), [(Display, false)]);
        assert_eq!(says(false, false), [(System, false)]);

        // One of the two ends, and the other one goes on.
        let mut awake = Awake::new(Vec::new());
        awake.needs(|needs| (needs.sharing, needs.filming) = (true, true));
        awake.needs(|needs| needs.sharing = false);
        assert_eq!(awake.windows, [(System, true)]);
        awake.needs(|needs| needs.filming = false);
        assert_eq!(awake.windows, [(System, true), (System, false)]);
    }

    #[test]
    fn windows_takes_what_is_asked() {
        let request = Request::new().unwrap();
        for ask in [PowerSetRequest, PowerClearRequest] {
            for kind in [PowerRequestSystemRequired, PowerRequestDisplayRequired] {
                // SAFETY: the handle is open until the end of this test.
                let done = unsafe { ask(request.0, kind) };
                assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
            }
        }
    }
}
