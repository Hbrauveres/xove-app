//! Hears from Windows that the PC goes to sleep, and that it woke up. A program isn't told by its connections: they look
//! open and quiet, and what waits for a while doesn't count the time asleep.
//! <https://learn.microsoft.com/windows/win32/api/powerbase/nf-powerbase-powerregistersuspendresumenotification>
use std::{ffi::c_void, io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HANDLE},
    System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification},
    UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND},
};

type Tell = Box<dyn Fn() + Send + Sync>;

/// `tell` runs at both moments, on a thread of Windows' own, until the program ends. Before it sleeps, Windows gives a
/// program about two seconds.
pub fn follow(tell: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
    let tell: Tell = Box::new(tell);
    // It's never stopped, so both live as long as the program.
    let what = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(hear),
        Context: std::ptr::from_mut(Box::leak(Box::new(tell))).cast(),
    }));
    let recipient: HANDLE = std::ptr::from_mut(what).cast();
    let mut registration = null_mut();
    // SAFETY: with this flag the recipient is these parameters, which live as long as the program, and so does what
    // they point to. `registration` is there to be written.
    let error = unsafe {
        PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, recipient, &raw mut registration)
    };
    if error == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

/// That someone is at the PC again comes later, or never, and changes nothing.
unsafe extern "system" fn hear(tell: *const c_void, what: u32, _: *const c_void) -> u32 {
    if matches!(what, PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC) {
        // SAFETY: it's the `Tell` given in `follow`, which is never freed and can be called from any thread.
        let tell = unsafe { &*tell.cast::<Tell>() };
        tell();
    }
    ERROR_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::PBT_APMRESUMESUSPEND;

    #[test]
    fn going_to_sleep_and_waking_up_are_heard_and_nothing_else() {
        let times = Arc::new(AtomicU32::new(0));
        let count = times.clone();
        let tell: Tell = Box::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        for (what, so_far) in [
            (PBT_APMSUSPEND, 1),
            (PBT_APMRESUMEAUTOMATIC, 2),
            (PBT_APMRESUMESUSPEND, 2),
        ] {
            // SAFETY: as Windows calls it, with a `Tell` that lives until the end of this test.
            let answer = unsafe { hear((&raw const tell).cast(), what, std::ptr::null()) };
            assert_eq!((answer, times.load(Ordering::Relaxed)), (ERROR_SUCCESS, so_far));
        }
    }

    #[test]
    fn windows_takes_what_is_asked() {
        follow(|| {}).unwrap();
    }
}
