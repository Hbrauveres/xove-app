//! What can be shared: the open windows and the screens, with a small picture of each.
use crate::{
    capture::Capture,
    card::{Card, For, Scaler},
};
use anyhow::{Context, Result, bail};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::Threading::{
            GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, PWSTR, w},
};

/// A window, by the number Windows gives it. It may be gone by the time it's used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub isize);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScreenId(pub isize);

impl WindowId {
    pub(crate) fn handle(self) -> HWND {
        HWND(self.0 as *mut _)
    }

    /// The program it belongs to.
    pub fn process(self) -> Option<u32> {
        let mut process = 0;
        // SAFETY: `process` is ours to fill; a window that's gone leaves 0.
        unsafe { GetWindowThreadProcessId(self.handle(), Some(&mut process)) };
        (process != 0).then_some(process)
    }
}

impl ScreenId {
    pub(crate) fn handle(self) -> HMONITOR {
        HMONITOR(self.0 as *mut _)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Window(WindowId),
    Screen(ScreenId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: WindowId,
    pub title: String,
    /// The program's own name for itself, such as "Google Chrome".
    pub program: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub id: ScreenId,
    pub size: (u32, u32),
}

/// The windows a person would say are open, the one on top first. Never Xovê's own. `even` is there while it's minimised
/// too, as one that's shared already.
pub fn windows(even: Option<WindowId>) -> Vec<Window> {
    // SAFETY: only our own number.
    let own = unsafe { GetCurrentProcessId() };
    all_windows()
        .into_iter()
        .filter(|id| offered(*id, even == Some(*id)))
        .filter_map(|id| {
            let process = id.process().filter(|process| *process != own)?;
            let title = title(id)?;
            // Apps from Windows' shop are all inside the same program, so only the title says which one it is.
            let program = program(process).filter(|name| name != "Application Frame Host");
            Some(Window {
                program: program.unwrap_or_else(|| title.clone()),
                id,
                title,
            })
        })
        .collect()
}

/// In the order of the desk, from the left.
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn each(screen: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        // SAFETY: it's the list below, which waits for this.
        unsafe { &mut *(all.0 as *mut Vec<HMONITOR>) }.push(screen);
        true.into()
    }
    let mut all: Vec<HMONITOR> = Vec::new();
    // SAFETY: the list outlives the call, which is over when it returns.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut all as isize)) };
    let mut screens: Vec<_> = all
        .into_iter()
        .filter_map(|screen| {
            let mut about = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: `about` says its size, and is ours to fill.
            unsafe { GetMonitorInfoW(screen, &mut about) }
                .as_bool()
                .then_some(())?;
            let at = about.rcMonitor;
            let size = ((at.right - at.left) as u32, (at.bottom - at.top) as u32);
            let id = ScreenId(screen.0 as isize);
            Some(((at.left, at.top), Screen { id, size }))
        })
        .collect();
    screens.sort_by_key(|(at, _)| *at);
    screens.into_iter().map(|(_, screen)| screen).collect()
}

/// Whether a window of ours can be seen on this screen. A maximised one reaches a few points into the screen beside it,
/// and that isn't being there.
pub fn is_seen_on(window: isize, screen: ScreenId) -> bool {
    let window = WindowId(window).handle();
    let (mut place, mut about) = (RECT::default(), MONITORINFO::default());
    about.cbSize = size_of::<MONITORINFO>() as u32;
    // SAFETY: questions, about things that may be gone, whose answers go to places of the right size.
    let known = unsafe {
        !IsIconic(window).as_bool()
            && GetMonitorInfoW(screen.handle(), &mut about).as_bool()
            && DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut place).cast(),
                size_of::<RECT>() as u32,
            )
            .is_ok()
    };
    known && meets(place, about.rcMonitor)
}

fn meets(window: RECT, screen: RECT) -> bool {
    const EDGE: i32 = 16;
    window.right.min(screen.right) - window.left.max(screen.left) > EDGE
        && window.bottom.min(screen.bottom) - window.top.max(screen.top) > EDGE
}

fn all_windows() -> Vec<WindowId> {
    unsafe extern "system" fn each(window: HWND, all: LPARAM) -> BOOL {
        // SAFETY: it's the list below, which waits for this.
        unsafe { &mut *(all.0 as *mut Vec<WindowId>) }.push(WindowId(window.0 as isize));
        true.into()
    }
    let mut all = Vec::new();
    // SAFETY: the list outlives the call, which is over when it returns.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    all
}

/// Whether it's one that Alt+Tab shows, with something to capture.
fn offered(id: WindowId, even_minimised: bool) -> bool {
    let window = id.handle();
    let (mut cloaked, mut at) = (0u32, RECT::default());
    // SAFETY: questions about a window that may be gone, answered in what's ours.
    unsafe {
        if !IsWindowVisible(window).as_bool() || (IsIconic(window).as_bool() && !even_minimised) {
            return false;
        }
        // On another desktop, or an app that Windows keeps asleep.
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let _ = GetWindowRect(window, &mut at);
        cloaked == 0
            && !style.contains(WS_EX_TOOLWINDOW)
            && !style.contains(WS_EX_NOACTIVATE)
            && (!owned || style.contains(WS_EX_APPWINDOW))
            && at.right - at.left > 1
            && at.bottom - at.top > 1
            && GetShellWindow() != window
    }
}

fn title(id: WindowId) -> Option<String> {
    let mut words = [0; 512];
    // SAFETY: Windows writes at most what fits.
    let length = unsafe { GetWindowTextW(id.handle(), &mut words) } as usize;
    let title = String::from_utf16_lossy(&words[..length]);
    (!title.trim().is_empty()).then_some(title)
}

/// Where a program's file is.
pub(crate) fn path(process: u32) -> Option<String> {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the handle is ours and closed once; `length` says what fits.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let asked =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        asked.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

/// What the program calls itself, or its file's name.
fn program(process: u32) -> Option<String> {
    let path = path(process)?;
    let said = description(&path).filter(|name| !name.trim().is_empty());
    said.or_else(|| {
        let file = path.rsplit('\\').next()?;
        Some(file.trim_end_matches(".exe").to_owned())
    })
}

fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: Windows says how much it writes, and what it points at is inside `about`, with its length.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut about = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, about.as_mut_ptr().cast()).ok()?;
        let (mut at, mut length) = (std::ptr::null_mut(), 0);
        let languages = w!("\\VarFileInfo\\Translation");
        VerQueryValueW(about.as_ptr().cast(), languages, &mut at, &mut length)
            .as_bool()
            .then_some(())?;
        if at.is_null() || length < 4 {
            return None;
        }
        let [language, page] = at.cast::<[u16; 2]>().read_unaligned();
        let name = HSTRING::from(format!(
            "\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"
        ));
        VerQueryValueW(about.as_ptr().cast(), &name, &mut at, &mut length)
            .as_bool()
            .then_some(())?;
        if at.is_null() || length == 0 {
            return None;
        }
        let words = std::slice::from_raw_parts(at.cast::<u16>(), length as usize);
        Some(String::from_utf16_lossy(words).trim_end_matches('\0').to_owned())
    }
}

/// A small picture, 4 bytes a point: red, green, blue and how solid it is, which the three already count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Small {
    pub width: u32,
    pub height: u32,
    pub points: Vec<u8>,
}

/// The program's icon, as its window has it.
pub fn icon(id: WindowId) -> Option<Small> {
    const SIDE: i32 = 32;
    let window = id.handle();
    // SAFETY: questions to a window that may be gone or not answer, which is waited for a moment only. Its icon stays the
    // program's; everything made here is let go here.
    unsafe {
        let ask = |which: u32| {
            let mut answer = 0;
            let how = SMTO_ABORTIFHUNG | SMTO_BLOCK;
            SendMessageTimeoutW(
                window,
                WM_GETICON,
                WPARAM(which as usize),
                LPARAM(0),
                how,
                50,
                Some(&mut answer),
            );
            answer
        };
        let found = [ICON_BIG, ICON_SMALL2]
            .into_iter()
            .map(ask)
            .find(|icon| *icon != 0);
        let icon = found
            .or_else(|| Some(GetClassLongPtrW(window, GCLP_HICON)).filter(|icon| *icon != 0))
            .or_else(|| Some(GetClassLongPtrW(window, GCLP_HICONSM)).filter(|icon| *icon != 0))?;
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE,
                biHeight: -SIDE, // from the top
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let page = CreateCompatibleDC(None);
        let mut points = std::ptr::null_mut();
        let made = CreateDIBSection(Some(page), &about, DIB_RGB_COLORS, &mut points, None, 0);
        let small = made.ok().and_then(|picture| {
            let before = SelectObject(page, picture.into());
            let drawn = DrawIconEx(page, 0, 0, HICON(icon as *mut _), SIDE, SIDE, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            let bytes = std::slice::from_raw_parts(points.cast::<u8>(), (SIDE * SIDE * 4) as usize);
            let points = bytes
                .as_chunks()
                .0
                .iter()
                .flat_map(|[blue, green, red, clear]| [*red, *green, *blue, *clear]);
            let points = points.collect();
            SelectObject(page, before);
            let _ = DeleteObject(picture.into());
            drawn.ok()?;
            Some(Small {
                width: SIDE as u32,
                height: SIDE as u32,
                points,
            })
        });
        let _ = DeleteDC(page);
        small
    }
}

/// Takes small pictures of windows and screens, on the card.
pub struct Photographer(Arc<Card>);

impl Photographer {
    pub fn new() -> Result<Self> {
        Ok(Self(Arc::new(Card::open()?)))
    }

    /// Looks at it for as long as one picture takes, and keeps its shape inside `most`. It waits: not for the window's thread.
    pub fn picture(&self, source: Source, most: (u32, u32)) -> Result<Small> {
        let capture = Capture::start(self.0.clone(), source)?;
        let end = Instant::now() + Duration::from_millis(500);
        while capture.count() == 0 {
            if Instant::now() > end {
                bail!("it gave no picture");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        small(&self.0, &capture, most)
    }
}

/// What's captured now, in its own shape inside `most`.
pub(crate) fn small(card: &Card, capture: &Capture, most: (u32, u32)) -> Result<Small> {
    let picture = capture.picture();
    let picture = picture.as_ref().context("it gave no picture")?;
    let (_, _, width, height) = xove_core::sharing::fit(picture.size, most);
    let size = (width, height);
    let small = card.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, For::Drawing)?;
    Scaler::new(card, picture.size, size, false)?.draw(&picture.texture, &small)?;
    let through = card.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, For::Reading)?;
    let points = card.read(&small, &through, height as usize, |bytes, pitch| {
        let rows = bytes.chunks_exact(pitch).map(|row| &row[..width as usize * 4]);
        rows.flat_map(|row| row.as_chunks().0)
            .flat_map(|[blue, green, red, _]| [*red, *green, *blue, 255])
            .collect()
    })?;
    Ok(Small {
        width,
        height,
        points,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_on_every_screen_it_can_be_seen_on() {
        let place = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let (first, second) = (place(0, 0, 1920, 1080), place(1920, 0, 3840, 1080));
        let across = place(1800, 100, 2600, 700);
        assert!(meets(across, first) && meets(across, second));
        let maximised = place(-8, -8, 1928, 1088);
        assert!(meets(maximised, first) && !meets(maximised, second));
        assert!(!meets(place(100, 1200, 900, 1800), first), "below it");
    }
}
