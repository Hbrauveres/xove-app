//! Opening the person's own browser, and one page of Windows' settings.
use std::{io, ptr::null, ptr::null_mut, thread};
use windows_sys::Win32::{
    System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};
use xove_core::Url;

/// Opens a web address and nothing else: Windows would open any file or program given to it the same way.
/// `failed` is called, from another thread, when there was no browser to open it.
pub fn open(address: &Url, failed: impl FnOnce(io::Error) + Send + 'static) {
    if !matches!(address.scheme(), "http" | "https") {
        return failed(io::ErrorKind::InvalidInput.into());
    }
    opens(address.as_str(), failed);
}

/// Windows' own page where its notifications are turned on and off.
pub fn open_notification_settings() {
    opens("ms-settings:notifications", |error| {
        eprintln!("Windows' settings didn't open: {error}");
    });
}

fn opens(address: &str, failed: impl FnOnce(io::Error) + Send + 'static) {
    let address: Vec<u16> = address.encode_utf16().chain([0]).collect();
    // Starting a browser can take Windows a moment, and the window goes on meanwhile.
    thread::spawn(move || {
        // SAFETY: texts that end in 0, alive during the call. This thread asks for what the call needs, and gives it back.
        let answer = unsafe {
            let ready = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let open: Vec<u16> = "open\0".encode_utf16().collect();
            let answer = ShellExecuteW(
                null_mut(),
                open.as_ptr(),
                address.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if ready >= 0 {
                CoUninitialize();
            }
            answer as isize
        };
        // Anything up to 32 is an error.
        if answer <= 32 {
            failed(io::Error::from_raw_os_error(answer as i32));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_address_is_opened() {
        for other in [
            "file:///C:/Windows/notepad.exe",
            "xove-dev://signed-in",
            "ms-settings:",
        ] {
            let (tell, told) = std::sync::mpsc::channel();
            open(&Url::parse(other).unwrap(), move |error| {
                tell.send(error.kind()).unwrap()
            });
            assert_eq!(told.try_recv(), Ok(io::ErrorKind::InvalidInput), "{other}");
        }
    }
}
