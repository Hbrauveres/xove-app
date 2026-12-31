//! Which programs run, and which one a window is of.
use crate::sources::WindowId;
use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Diagnostics::ToolHelp::*,
        UI::WindowsAndMessaging::{EnumChildWindows, GetShellWindow},
    },
    core::{BOOL, Owned},
};
use xove_core::sound::Process;

/// The name of the program that shows every app of Windows' own shop inside a window of its own.
const FRAME: &str = "ApplicationFrameHost.exe";

/// Every program that runs.
pub fn all() -> Result<Vec<Process>> {
    let mut all = Vec::new();
    // SAFETY: `one` says its size and is ours to fill; the list is let go of once.
    unsafe {
        let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut one = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(*list, &mut one);
        while more.is_ok() {
            let length = one.szExeFile.iter().position(|letter| *letter == 0);
            let file = &one.szExeFile[..length.unwrap_or(one.szExeFile.len())];
            all.push(Process {
                id: one.th32ProcessID,
                parent: one.th32ParentProcessID,
                file: String::from_utf16_lossy(file),
            });
            more = Process32NextW(*list, &mut one);
        }
    }
    Ok(all)
}

/// The one that opened this program.
pub fn opener() -> Result<u32> {
    let own = std::process::id();
    let own = all()?.into_iter().find(|one| one.id == own);
    Ok(own.context("this program isn't in the list")?.parent)
}

/// The desktop's own program.
pub fn desktop() -> Option<u32> {
    // SAFETY: only a question, and none is an answer.
    let desktop = unsafe { GetShellWindow() };
    WindowId(desktop.0 as isize).process()
}

/// The program a window is really of.
pub fn of_window(window: WindowId, all: &[Process]) -> Option<u32> {
    let id = window.process()?;
    let framed = all
        .iter()
        .any(|one| one.id == id && one.file.eq_ignore_ascii_case(FRAME));
    if !framed {
        return Some(id);
    }
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: it's the place below, which waits for this.
        let (frame, found) = unsafe { &mut *(found.0 as *mut (u32, Option<u32>)) };
        *found = WindowId(window.0 as isize).process().filter(|id| id != frame);
        found.is_none().into()
    }
    let mut found = (id, None);
    // SAFETY: `found` outlives the call, which is over when it returns.
    let _ = unsafe { EnumChildWindows(Some(window.handle()), Some(each), LPARAM(&raw mut found as isize)) };
    found.1
}
