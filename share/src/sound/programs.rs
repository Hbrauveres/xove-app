//! Which programs run, and which of them have sound.
use crate::sources::WindowId;
use anyhow::Result;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            Diagnostics::ToolHelp::*,
        },
        UI::WindowsAndMessaging::{EnumChildWindows, GetShellWindow},
    },
    core::{BOOL, Interface},
};
use xove_core::{
    sharing::Process,
    sound::{Apart, Program},
};

/// The name of the program that shows every app of Windows' own shop inside a window of its own.
const FRAME: &str = "ApplicationFrameHost.exe";

/// Every program that runs.
pub fn all() -> Result<Vec<Program>> {
    let mut all = Vec::new();
    // SAFETY: `one` says its size and is ours to fill; the list is let go of once.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut one = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(list, &mut one);
        while more.is_ok() {
            let length = one.szExeFile.iter().position(|letter| *letter == 0);
            let file = &one.szExeFile[..length.unwrap_or(one.szExeFile.len())];
            all.push(Program {
                process: Process {
                    id: one.th32ProcessID,
                    parent: one.th32ParentProcessID,
                },
                file: String::from_utf16_lossy(file),
            });
            more = Process32NextW(list, &mut one);
        }
        let _ = CloseHandle(list);
    }
    Ok(all)
}

/// The ones that opened a way to play sound, on any device, whether or not they play now: so none of it is missed when
/// they do.
pub fn playing() -> Result<Vec<u32>> {
    let mut playing = Vec::new();
    // SAFETY: plain questions, whose answers are checked, on a thread that Windows' COM was started on.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for at in 0..devices.GetCount()? {
            // One may be unplugged at any moment.
            let _ = on(&devices, at, &mut playing);
        }
    }
    playing.sort_unstable();
    playing.dedup();
    Ok(playing)
}

/// SAFETY: as `playing`.
unsafe fn on(devices: &IMMDeviceCollection, at: u32, playing: &mut Vec<u32>) -> windows::core::Result<()> {
    // SAFETY: said above.
    unsafe {
        let manager: IAudioSessionManager2 = devices.Item(at)?.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for at in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(at) else {
                continue;
            };
            if session
                .GetState()
                .is_ok_and(|state| state != AudioSessionStateExpired)
                && let Ok(id) = session.cast::<IAudioSessionControl2>()?.GetProcessId()
            {
                playing.push(id);
            }
        }
    }
    Ok(())
}

/// What's never recorded with others.
pub fn apart() -> Apart {
    // SAFETY: only a question, and none is an answer.
    let desktop = unsafe { GetShellWindow() };
    Apart {
        own: std::process::id(),
        desktop: WindowId(desktop.0 as isize).process(),
    }
}

/// The program a window is really of.
pub fn of_window(window: WindowId, all: &[Program]) -> Option<u32> {
    let id = window.process()?;
    let framed = all
        .iter()
        .any(|one| one.process.id == id && one.file.eq_ignore_ascii_case(FRAME));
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
