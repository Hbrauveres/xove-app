//! What can be shared: the open windows and the screens, with a small picture of each, and a camera.
use crate::{
    Looking,
    capture::Capture,
    card::{Card, For, Scaler},
    sound::apps::without_exe,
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
        UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR},
};
use xove_core::{press::Press, sharing::Listed};

/// EDD_GET_DEVICE_INTERFACE_NAME: the monitor's own name, with the plug it's on.
const INTERFACE_NAME: u32 = 1;

/// A window, by the number Windows gives it. It may be gone by the time it's used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub isize);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScreenId(pub isize);

/// A camera, by a number made of Windows' own name for it and the plug it's on: it's the same the next time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CameraId(pub u64);

impl CameraId {
    pub(crate) fn of(name: &str) -> Self {
        // FNV-1a. Rust's own way of making one may change with its version.
        let mix =
            |sum: u64, byte: u8| (sum ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x100_0000_01b3);
        Self(name.bytes().fold(0xcbf2_9ce4_8422_2325, mix))
    }
}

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
    Camera(CameraId),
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
/// or on another desktop too, as one that's shared already.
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

/// Which monitor it is, and on which plug. It outlives the screen's number and its `DISPLAY1`: after a reset of the card,
/// Windows can give both to another monitor, and that one was never chosen. None when Windows knows no monitor there.
pub(crate) fn screen_name(screen: ScreenId) -> Option<String> {
    let mut about = MONITORINFOEXW::default();
    about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: it says which of the two kinds it is by its size, and begins with the other one.
    let known = unsafe { GetMonitorInfoW(screen.handle(), (&raw mut about).cast()) }.as_bool();
    known.then_some(())?;
    let mut names = Vec::new();
    // Two that show the same are one screen.
    for at in 0.. {
        let mut monitor = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let place = PCWSTR(about.szDevice.as_ptr());
        // SAFETY: the name ends with a zero, and `monitor` says its size and is ours to fill.
        let there = unsafe { EnumDisplayDevicesW(place, at, &mut monitor, INTERFACE_NAME) };
        if !there.as_bool() {
            break;
        }
        let name = &monitor.DeviceID;
        let end = name.iter().position(|letter| *letter == 0).unwrap_or(name.len());
        if end > 0 && monitor.StateFlags.contains(DISPLAY_DEVICE_ACTIVE) {
            names.push(String::from_utf16_lossy(&name[..end]));
        }
    }
    names.sort();
    (!names.is_empty()).then(|| names.join(" "))
}

fn screen_called(name: &str) -> Option<ScreenId> {
    let ids = screens().into_iter().map(|screen| screen.id);
    ids.into_iter()
        .find(|id| screen_name(*id).as_deref() == Some(name))
}

/// What was chosen, whatever its number is now. A screen that isn't there, or that can't be told from another, is None:
/// never the one that has its number now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chosen {
    pub source: Source,
    screen: Option<String>,
}

impl Chosen {
    pub fn new(source: Source) -> Self {
        let screen = match source {
            Source::Screen(screen) => screen_name(screen),
            Source::Window(_) | Source::Camera(_) => None,
        };
        Self { source, screen }
    }

    #[cfg(test)]
    pub fn called(source: Source, screen: &str) -> Self {
        let screen = Some(screen.into());
        Self { source, screen }
    }

    pub fn now(&self) -> Option<Source> {
        match self.source {
            Source::Window(_) | Source::Camera(_) => Some(self.source),
            Source::Screen(_) => self.screen.as_deref().and_then(screen_called).map(Source::Screen),
        }
    }

    pub fn listed(&self) -> Listed {
        let there = match self.source {
            // SAFETY: only a question.
            Source::Window(window) => unsafe { IsWindow(Some(window.handle())) }.as_bool(),
            // Nothing tells it from another: it's this number, or none.
            Source::Screen(id) if self.screen.is_none() => screens().iter().any(|screen| screen.id == id),
            Source::Screen(_) => match self.now() {
                Some(now) if now != self.source => return Listed::Renumbered,
                now => now.is_some(),
            },
            // It says itself when it's gone.
            Source::Camera(_) => true,
        };
        if there { Listed::There } else { Listed::Missing }
    }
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
fn offered(id: WindowId, even_away: bool) -> bool {
    let window = id.handle();
    let (mut cloaked, mut at) = (0u32, RECT::default());
    // SAFETY: questions about a window that may be gone, answered in what's ours.
    unsafe {
        if !IsWindowVisible(window).as_bool() || (IsIconic(window).as_bool() && !even_away) {
            return false;
        }
        // On another desktop, or an app that Windows keeps asleep.
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let _ = GetWindowRect(window, &mut at);
        (cloaked == 0 || even_away)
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
    about_file(&path).or_else(|| path.rsplit('\\').next().map(without_exe))
}

/// What a program's file says it's called.
pub(crate) fn about_file(path: &str) -> Option<String> {
    description(path).filter(|name| !name.trim().is_empty())
}

fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: only a question.
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    let mut about = vec![0u8; size as usize];
    // SAFETY: Windows writes at most what it's told fits.
    unsafe { GetFileVersionInfoW(&path, None, size, about.as_mut_ptr().cast()) }.ok()?;
    let (at, _) = place_of(&about, "\\VarFileInfo\\Translation")?;
    let [language, page] = words(&about, at, 2)?[..] else {
        return None;
    };
    let name = format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription");
    let (at, length) = place_of(&about, &name)?;
    let words = words(&about, at, length)?;
    Some(String::from_utf16_lossy(&words).trim_end_matches('\0').to_owned())
}

/// Where in `about` one of the things a file says about itself is, and how long the file says it is.
fn place_of(about: &[u8], name: &str) -> Option<(usize, usize)> {
    let (mut at, mut length) = (std::ptr::null_mut(), 0);
    // SAFETY: `about` is as Windows filled it. It only says where, and nothing is read from there.
    let there = unsafe { VerQueryValueW(about.as_ptr().cast(), &HSTRING::from(name), &mut at, &mut length) };
    let at = at.addr().checked_sub(about.as_ptr().addr())?;
    there.as_bool().then_some((at, length as usize))
}

/// Any program writes how long its words are, so only what's really there is read.
fn words(about: &[u8], at: usize, count: usize) -> Option<Vec<u16>> {
    let bytes = about.get(at..at.checked_add(count.checked_mul(2)?)?)?;
    let pairs = bytes.as_chunks().0.iter();
    Some(pairs.map(|pair| u16::from_le_bytes(*pair)).collect())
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
    let window = id.handle();
    // SAFETY: questions to a window that may be gone or not answer, which is waited for a moment only. Its icon stays the
    // program's.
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
        drawn(HICON(icon as *mut _))
    }
}

/// The first icon in a program's file.
pub(crate) fn file_icon(path: &str) -> Option<Small> {
    let mut icon = HICON::default();
    // SAFETY: the path and the place for the icon live through the call, and the icon is ours to let go of.
    unsafe {
        ExtractIconExW(&HSTRING::from(path), 0, Some(&mut icon), None, 1);
        if icon.is_invalid() {
            return None;
        }
        let small = drawn(icon);
        let _ = DestroyIcon(icon);
        small
    }
}

/// SAFETY: it's an icon, or was one.
unsafe fn drawn(icon: HICON) -> Option<Small> {
    const SIDE: i32 = 32;
    // SAFETY: everything made here is let go here.
    unsafe {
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
            let drawn = DrawIconEx(page, 0, 0, icon, SIDE, SIDE, 0, None, DI_NORMAL);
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

/// Takes small pictures of windows and screens, on the card, for the picker that a press opened.
pub struct Photographer(Arc<Card>);

impl Photographer {
    pub fn new(_: &Press<Looking>) -> Result<Self> {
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
        small(&capture, most)
    }
}

/// What's captured now, in its own shape inside `most`.
pub(crate) fn small(capture: &Capture, most: (u32, u32)) -> Result<Small> {
    let card = capture.card();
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
    fn a_file_says_its_name_and_a_wrong_length_is_nothing() {
        let own = |file: &str| format!("{}\\System32\\{file}", std::env::var("SystemRoot").unwrap());
        assert!(description(&own("kernel32.dll")).is_some_and(|name| !name.trim().is_empty()));
        assert_eq!(description(&own("drivers\\etc\\hosts")), None);
        assert_eq!(description("nowhere.exe"), None);

        assert_eq!(words(b"\0\0a\0b\0", 2, 2), Some(vec![97, 98]));
        for (at, count) in [(2, 3), (7, 0), (0, usize::MAX), (usize::MAX, 1)] {
            assert_eq!(words(b"\0\0a\0b\0", at, count), None);
        }
    }

    #[test]
    fn a_camera_has_the_same_number_the_next_time_and_another_ones_is_different() {
        let link = r"\\?\usb#vid_046d&pid_0825&mi_00#6&1a2b&0&0000#{e5323777}\global";
        assert_eq!(CameraId::of(link), CameraId::of(&link.to_uppercase()));
        assert_ne!(CameraId::of(link), CameraId::of(&link.replace("0825", "0826")));
        assert_eq!(
            CameraId::of("a"),
            CameraId(0xaf63_dc4c_8601_ec8c),
            "for as long as files are kept"
        );
    }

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
