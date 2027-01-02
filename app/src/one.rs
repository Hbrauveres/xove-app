//! One Xovê at a time: a second one asks the first to come forward, and ends.
use std::{
    io,
    ptr::null,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};

/// A signal of Windows' that programs of the same person find by its name. It carries nothing else.
struct Signal(HANDLE);

// SAFETY: Windows lets any thread use a handle.
unsafe impl Send for Signal {}
// SAFETY: the same.
unsafe impl Sync for Signal {}

impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: opened below, and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// Being the only one. When it's dropped, another can be.
pub struct First {
    signal: Arc<Signal>,
    over: Arc<AtomicBool>,
    listening: Option<JoinHandle<()>>,
}

/// `None` when another one of the same `name` is open. It was asked to come forward, if the person `opened` this one.
pub fn first(name: &str, opened: bool) -> io::Result<Option<First>> {
    // "Local": only this person's session of Windows. A \ would mean a folder.
    let name = format!("Local\\Xove {}", name.replace('\\', " "));
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: a name that ends in 0, alive during the call.
    let (handle, error) = unsafe { (CreateEventW(null(), 0, 0, wide.as_ptr()), GetLastError()) };
    if handle.is_null() {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let signal = Signal(handle);
    if error != ERROR_ALREADY_EXISTS {
        return Ok(Some(First {
            signal: Arc::new(signal),
            over: Arc::default(),
            listening: None,
        }));
    }
    if !opened {
        return Ok(None);
    }
    // SAFETY: calls with nothing to keep alive. The person has just opened this one, so Windows lets it, and only it,
    // say who can come to the front.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(signal.0);
    }
    Ok(None)
}

impl First {
    /// Calls `asked`, from a thread of its own, each time another Xovê is opened. It only passes the word on.
    pub fn listen(&mut self, asked: impl Fn() + Send + 'static) {
        let (signal, over) = (self.signal.clone(), self.over.clone());
        self.listening = Some(thread::spawn(move || {
            // SAFETY: `signal` keeps it open during the wait.
            while unsafe { WaitForSingleObject(signal.0, INFINITE) } == WAIT_OBJECT_0
                && !over.load(Ordering::SeqCst)
            {
                asked();
            }
        }));
    }
}

impl Drop for First {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // SAFETY: it's still open: `self` has it.
        unsafe { SetEvent(self.signal.0) };
        // The thread lets go of the name too.
        if let Some(listening) = self.listening.take() {
            let _ = listening.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn a_second_one_calls_the_first_and_another_name_is_apart() {
        let name = format!("test {}", std::process::id());
        let mut one = first(&name, true).unwrap().expect("nobody has this name");
        let (tell, told) = mpsc::channel();
        one.listen(move || tell.send(()).unwrap());
        for _ in 0..2 {
            assert!(first(&name, true).unwrap().is_none());
            told.recv_timeout(Duration::from_secs(5)).expect("it's told");
        }
        // Windows started it, and nobody asked for its window.
        assert!(first(&name, false).unwrap().is_none());
        assert!(first(&format!("{name} b"), true).unwrap().is_some());
        assert!(told.try_recv().is_err());
        // Once the first is over, the next one is the first.
        drop(one);
        assert!(first(&name, true).unwrap().is_some());
    }
}
