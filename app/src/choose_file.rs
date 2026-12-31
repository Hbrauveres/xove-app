//! Windows' own window to choose a picture. It has a thread of its own, so Xovê's window goes on moving behind it.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr::null};
use tokio::sync::oneshot;
use windows_sys::Win32::{
    Foundation::HWND,
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    },
};

/// The longest path Windows has.
const LONGEST: usize = 32_768;

/// The file the person chose, or none. Until then `owner` waits behind it.
pub async fn picture(owner: isize) -> Option<PathBuf> {
    let (tell, told) = oneshot::channel();
    let asking = std::thread::Builder::new().name("choosing a file".into());
    asking.spawn(move || tell.send(ask(owner as HWND))).ok()?;
    told.await.ok()?
}

fn ask(owner: HWND) -> Option<PathBuf> {
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    // Its name and what it shows, each ended by a 0, and the list by one more.
    let kinds = wide("PNG, JPEG, WebP\0*.png;*.jpg;*.jpeg;*.webp\0\0");
    let title = wide("Choose a picture\0");
    let mut path = vec![0u16; LONGEST];
    let mut asked = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: kinds.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: LONGEST as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: everything `asked` points to outlives the call, `path` is as long as it says, and what's started on this
    // thread is ended on it.
    let chosen = unsafe {
        let started = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let chosen = GetOpenFileNameW(&raw mut asked) != 0;
        if started {
            CoUninitialize();
        }
        chosen
    };
    let end = path.iter().position(|letter| *letter == 0)?;
    (chosen && end > 0).then(|| OsString::from_wide(&path[..end]).into())
}
