//! Windows' own frame, without its title bar: Xovê draws one in its place, and this tells Windows which part of the
//! window is what. So moving, snapping, resizing, Alt+Space and the shadow stay Windows' work.
use crate::place::{Rect, Screen, seen, smallest};
use slint::winit_030::winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{
            DWM_BB_ENABLE, DWM_BLURBEHIND, DWM_CLOAKED_SHELL, DWMWA_CLOAK, DWMWA_CLOAKED,
            DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            DwmEnableBlurBehindWindow, DwmGetWindowAttribute, DwmSetWindowAttribute,
        },
        Gdi::{
            CreateSolidBrush, DeleteObject, EnumDisplayMonitors, FillRect, GetDC, GetMonitorInfoW, HDC,
            HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, RDW_INTERNALPAINT,
            RDW_UPDATENOW, RedrawWindow, ReleaseDC, ScreenToClient,
        },
    },
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent},
        Shell::{
            ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, DefSubclassProc,
            RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
        },
        WindowsAndMessaging::{
            EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetForegroundWindow, GetWindowLongW,
            GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, HTBOTTOM, HTBOTTOMLEFT,
            HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE, HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTTOP,
            HTTOPLEFT, HTTOPRIGHT, IsIconic, IsWindowVisible, IsZoomed, MINMAXINFO, MONITORINFOF_PRIMARY,
            NCCALCSIZE_PARAMS, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SIZE_MAXIMIZED,
            SIZE_RESTORED, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME, SW_RESTORE, SW_SHOWMAXIMIZED,
            SW_SHOWMINNOACTIVE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SendMessageW, SetForegroundWindow, SetWindowPlacement, SetWindowPos, ShowWindow, WINDOWPLACEMENT,
            WINDOWPOS, WM_DPICHANGED, WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO,
            WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
            WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCXBUTTONDBLCLK, WM_NCXBUTTONDOWN, WM_NCXBUTTONUP, WM_SIZE,
            WM_SIZING, WM_SYSCOMMAND, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WM_XBUTTONDBLCLK,
            WM_XBUTTONDOWN, WM_XBUTTONUP, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, XBUTTON1,
        },
    },
};

/// The bar's buttons. Windows has the mouse over them: only so does it show its layouts over the middle one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}

/// What the window needs to know from Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// The button the mouse is on, and whether it's held down.
    Mouse(Option<Button>, bool),
    /// The bar was pressed, on a button or not.
    BarPressed,
    /// The mouse's own button for going back, or forward.
    Goes { forward: bool },
    /// Its edge was taken, by the mouse or the keyboard, or let go.
    Held(bool),
    /// It moved, changed size, or was maximized or restored.
    Moved,
}

/// The bar's height, each button's width and how far its arrows go from the left, before the display's scale, and the colour behind everything.
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub height: f32,
    pub button: f32,
    pub arrows: f32,
    pub behind: [u8; 3],
    /// It has one more button, before Windows' own: the window's, as anything under the bar is. Without it, the
    /// arrows are there, and are the window's too.
    pub has_cog: bool,
}

struct State {
    bar: Bar,
    on: Cell<Option<Button>>,
    held: Cell<Option<Button>>,
    /// The person is moving or resizing it right now.
    dragged: Cell<bool>,
    /// By its edge.
    pulled: Cell<bool>,
    /// The size it was drawn at before having it.
    ready: Cell<Option<LPARAM>>,
    has_cog: Rc<Cell<bool>>,
    news: Box<dyn Fn(News)>,
}

#[derive(Clone, Copy)]
pub struct Frame(HWND);

/// Any number: it only has to differ from the one Slint uses for its own.
const ID: usize = 0x586f;

impl Frame {
    pub fn of(window: &Window) -> Option<Self> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(Self(handle.hwnd.get() as HWND)),
            _ => None,
        }
    }

    /// For what asks Windows from another thread, where the window can only be named.
    pub fn address(&self) -> isize {
        self.0 as isize
    }

    /// Takes the window's bar away, before it's ever seen. `news` is called from inside Windows' messages: it only
    /// takes note, and does nothing slow.
    ///
    /// `has_cog` can change at any time.
    pub fn take(
        window: &Window,
        bar: Bar,
        has_cog: Rc<Cell<bool>>,
        news: impl Fn(News) + 'static,
    ) -> Option<Self> {
        let Self(hwnd) = Self::of(window)?;
        let state = Box::into_raw(Box::new(State {
            bar,
            on: Cell::default(),
            held: Cell::default(),
            dragged: Cell::default(),
            pulled: Cell::default(),
            ready: Cell::default(),
            has_cog,
            news: Box::new(news),
        }));
        // SAFETY: the window is alive and of this thread. `state` is freed with it, in WM_NCDESTROY.
        unsafe {
            if SetWindowSubclass(hwnd, Some(hear), ID, state as usize) == 0 {
                drop(Box::from_raw(state));
                return None;
            }
            // Solid: the library below asks for a window that can be seen through, and then what's behind shows in
            // the part that isn't drawn yet.
            let solid = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE,
                fEnable: 0,
                hRgnBlur: null_mut(),
                fTransitionOnMaximized: 0,
            };
            DwmEnableBlurBehindWindow(hwnd, &solid);
            // Windows asks again what's frame and what isn't.
            let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, same);
        }
        Some(Self(hwnd))
    }

    /// Where what's seen of the window goes: Windows' edges for resizing are around it, and can't be seen.
    pub fn put(self, seen: Rect) {
        let (x, y) = edges(self.0);
        // SAFETY: a call on our own window.
        unsafe {
            SetWindowPos(
                self.0,
                null_mut(),
                seen.x - x,
                seen.y,
                seen.width + 2 * x,
                seen.height + y,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Where it is, and whether it's maximized: then, where it goes back to. Nothing while it's minimized.
    pub fn place(self) -> Option<(Rect, bool)> {
        // SAFETY: calls on our own window, with room for their answers.
        unsafe {
            if IsIconic(self.0) != 0 || !framed(self.0) {
                return None;
            }
            let maximized = IsZoomed(self.0) != 0;
            let mut whole: RECT = std::mem::zeroed();
            if maximized {
                let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
                placement.length = size_of::<WINDOWPLACEMENT>() as u32;
                if GetWindowPlacement(self.0, &mut placement) == 0 {
                    return None;
                }
                // This one is counted from the free space's corner.
                let info = monitor_info(MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST))?;
                let (x, y) = (
                    info.rcWork.left - info.rcMonitor.left,
                    info.rcWork.top - info.rcMonitor.top,
                );
                whole = placement.rcNormalPosition;
                whole = RECT {
                    left: whole.left + x,
                    top: whole.top + y,
                    right: whole.right + x,
                    bottom: whole.bottom + y,
                };
            } else if GetWindowRect(self.0, &mut whole) == 0 {
                return None;
            }
            let (x, y) = edges(self.0);
            let seen = Rect {
                x: whole.left + x,
                y: whole.top,
                width: whole.right - whole.left - 2 * x,
                height: whole.bottom - whole.top - y,
            };
            Some((seen, maximized))
        }
    }

    /// The screen with most of it, also while it's in the taskbar.
    pub fn screen(self) -> Option<Screen> {
        // SAFETY: a question about our own window.
        screen(unsafe { MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST) })
    }

    /// Maximized in one step, and going back to `seen` afterwards.
    pub fn maximize(self, seen: Rect) {
        // SAFETY: calls on our own window, with room for their answers.
        unsafe {
            let Some(info) = monitor_info(MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST)) else {
                return;
            };
            // Counted from the free space's corner.
            let (left, top) = (
                seen.x - (info.rcWork.left - info.rcMonitor.left),
                seen.y - (info.rcWork.top - info.rcMonitor.top),
            );
            let (x, y) = edges(self.0);
            let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
            placement.length = size_of::<WINDOWPLACEMENT>() as u32;
            placement.showCmd = SW_SHOWMAXIMIZED as u32;
            placement.rcNormalPosition = RECT {
                left: left - x,
                top,
                right: left + seen.width + x,
                bottom: top + seen.height + y,
            };
            SetWindowPlacement(self.0, &placement);
        }
    }

    pub fn is_minimized(self) -> bool {
        // SAFETY: a question with nothing to keep alive.
        unsafe { IsIconic(self.0) != 0 }
    }

    /// How much of it is in sight, from 0 to 1, whatever program is in use. None in the taskbar or on another desktop.
    pub fn in_sight(self) -> f64 {
        struct Over {
            ours: HWND,
            places: Vec<Rect>,
        }
        unsafe extern "system" fn add(hwnd: HWND, over: LPARAM) -> i32 {
            // SAFETY: `over` is the one below, alive until EnumWindows is done.
            let over = unsafe { &mut *(over as *mut Over) };
            // They come from the front to the back: what's after ours covers nothing of it.
            if hwnd == over.ours {
                return 0;
            }
            over.places.extend(covers(hwnd).then(|| bounds(hwnd)).flatten());
            1
        }
        let Some(mine) =
            bounds(self.0).filter(|_| !self.is_minimized() && cloaked(self.0) & DWM_CLOAKED_SHELL == 0)
        else {
            return 0.0;
        };
        let mut over = Over {
            ours: self.0,
            places: Vec::new(),
        };
        // SAFETY: `add` runs only during this call.
        unsafe { EnumWindows(Some(add), (&raw mut over) as LPARAM) };
        seen(mine, &over.places)
    }

    /// Right under the window in use, instead of over it.
    pub fn go_behind(self) {
        // SAFETY: calls on our own window, and a question about another one, which Windows answers also when it's gone.
        unsafe {
            let used = GetForegroundWindow();
            // One that's always on top is over this one already, and what's put under it would be always on top too.
            let on_top = GetWindowLongW(used, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            if !used.is_null() && used != self.0 && !on_top {
                let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                SetWindowPos(self.0, used, 0, 0, 0, 0, same);
            }
        }
    }

    /// Into the taskbar, leaving the program in use as it is.
    pub fn minimize(self) {
        // SAFETY: a call on our own window.
        unsafe { ShowWindow(self.0, SW_SHOWMINNOACTIVE) };
    }

    pub fn scale(self) -> f64 {
        // SAFETY: a question about our own window.
        f64::from(unsafe { GetDpiForWindow(self.0) }) / 96.0
    }

    /// Hidden from the screen while Windows treats it as shown, so it's never seen half ready.
    pub fn cover(self, on: bool) {
        let on = i32::from(on);
        // SAFETY: the value is one i32, as this attribute asks.
        unsafe {
            DwmSetWindowAttribute(self.0, DWMWA_CLOAK as u32, (&raw const on).cast(), 4);
        }
    }

    /// As Windows 11 rounds its own menus. An older one says no, and nothing changes.
    pub fn round(self) {
        let round = DWMWCP_ROUND;
        // SAFETY: the value is one i32, as this attribute asks.
        unsafe {
            DwmSetWindowAttribute(
                self.0,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const round).cast(),
                4,
            );
        }
    }

    pub fn press(self, button: Button) {
        press(self.0, button);
    }

    pub fn is_in_front(self) -> bool {
        // SAFETY: a question with nothing to keep alive.
        unsafe { GetForegroundWindow() == self.0 }
    }

    pub fn come_forward(self) {
        // SAFETY: calls on our own window.
        unsafe {
            if IsIconic(self.0) != 0 {
                ShowWindow(self.0, SW_RESTORE);
            }
            SetForegroundWindow(self.0);
        }
    }
}

/// Something one sees instead of what's behind it: not ours, nor what programs lay over the whole screen to draw on.
fn covers(hwnd: HWND) -> bool {
    let mut program = 0;
    // SAFETY: questions about a window, which Windows answers also when it's gone.
    let style = unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }
        GetWindowThreadProcessId(hwnd, &mut program);
        GetWindowLongW(hwnd, GWL_EXSTYLE) as u32
    };
    let laid_over = WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    program != std::process::id() && style & laid_over == 0 && cloaked(hwnd) == 0
}

/// Why Windows doesn't show it although it's there, or 0.
fn cloaked(hwnd: HWND) -> u32 {
    let mut why = 0u32;
    // SAFETY: the value is one u32, as this attribute asks.
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut why).cast(), 4) };
    why
}

/// What one sees of it, without the edges for resizing that Windows counts in.
fn bounds(hwnd: HWND) -> Option<Rect> {
    let mut place = RECT::default();
    let size = size_of::<RECT>() as u32;
    // SAFETY: the value is one RECT, as this attribute asks.
    let answer = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut place).cast(),
            size,
        )
    };
    (answer == 0).then(|| rect(place))
}

/// Every screen of this PC.
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        // SAFETY: `list` is the one below, alive until EnumDisplayMonitors is done.
        let list = unsafe { &mut *(list as *mut Vec<Screen>) };
        list.extend(screen(monitor));
        1
    }
    let mut list: Vec<Screen> = Vec::new();
    // SAFETY: `add` runs only during this call.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), (&raw mut list) as LPARAM) };
    list
}

fn screen(monitor: HMONITOR) -> Option<Screen> {
    let info = monitor_info(monitor)?;
    let (mut x, mut y) = (96, 96);
    // SAFETY: two numbers to fill in.
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    Some(Screen {
        whole: rect(info.rcMonitor),
        free: rect(info.rcWork),
        scale: f64::from(x) / 96.0,
        main: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    // SAFETY: the size says how much there is to fill in.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info)
    }
}

fn rect(from: RECT) -> Rect {
    Rect {
        x: from.left,
        y: from.top,
        width: from.right - from.left,
        height: from.bottom - from.top,
    }
}

/// Not so in full screen, when Windows' frame is all gone.
fn framed(hwnd: HWND) -> bool {
    // SAFETY: a question about a window.
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION }
}

/// How wide Windows' edges for resizing are, at the sides and at the bottom.
fn edges(hwnd: HWND) -> (i32, i32) {
    // SAFETY: questions about a window and the system.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let more = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        (
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + more,
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + more,
        )
    }
}

fn press(hwnd: HWND, button: Button) {
    // SAFETY: a question and a message for our own window, answered later.
    unsafe {
        let does = match button {
            Button::Minimize => SC_MINIMIZE,
            Button::Maximize if IsZoomed(hwnd) != 0 => SC_RESTORE,
            Button::Maximize => SC_MAXIMIZE,
            Button::Close => SC_CLOSE,
        };
        PostMessageW(hwnd, WM_SYSCOMMAND, does as WPARAM, 0);
    }
}

fn button_of(part: WPARAM) -> Option<Button> {
    match part as u32 {
        HTMINBUTTON => Some(Button::Minimize),
        HTMAXBUTTON => Some(Button::Maximize),
        HTCLOSE => Some(Button::Close),
        _ => None,
    }
}

/// The edge a point takes hold of. The sides and the bottom are around the inside, and the top is over the bar: there's
/// no frame above it. Windows names the others itself, but not at a scale of 200%.
fn edge_at(at: POINT, (width, height): (i32, i32), edge: (i32, i32)) -> Option<u32> {
    let beside = at.x < 0 || at.x >= width;
    let top = at.y < edge.1;
    let below = at.y >= height;
    if !(beside || top || below) {
        return None;
    }
    // A corner reaches along both of its edges, so it's easy to take hold of.
    let (left, right) = (at.x < edge.0, at.x >= width - edge.0);
    let (up, down) = (at.y < 2 * edge.1, at.y >= height - edge.1);
    Some(match (up, down, left, right) {
        (true, _, true, _) => HTTOPLEFT,
        (true, _, _, true) => HTTOPRIGHT,
        (_, true, true, _) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (_, _, true, _) => HTLEFT,
        (_, _, _, true) => HTRIGHT,
        (true, ..) => HTTOP,
        _ => HTBOTTOM,
    })
}

/// Which part of the window a point of the screen is on, for what Windows takes as the inside.
fn part_at(hwnd: HWND, bar: Bar, screen: LPARAM) -> u32 {
    let mut at = POINT {
        x: i32::from(screen as i16),
        y: i32::from((screen >> 16) as i16),
    };
    // SAFETY: questions about our own window, with room for their answers.
    let (inside, dpi, maximized) = unsafe {
        let mut inside: RECT = std::mem::zeroed();
        ScreenToClient(hwnd, &mut at);
        GetClientRect(hwnd, &mut inside);
        (inside, GetDpiForWindow(hwnd), IsZoomed(hwnd) != 0)
    };
    let edge = (!maximized).then(|| edges(hwnd));
    part_of(at, (inside.right, inside.bottom), edge, bar, dpi as f32 / 96.0)
}

/// The same, by numbers alone. `edge` is how wide the edges are, when there are any.
fn part_of(at: POINT, inside: (i32, i32), edge: Option<(i32, i32)>, bar: Bar, scale: f32) -> u32 {
    if let Some(edge) = edge.and_then(|edge| edge_at(at, inside, edge)) {
        return edge;
    }
    if at.y >= (bar.height * scale).round() as i32 {
        return HTCLIENT;
    }
    if !bar.has_cog && (at.x as f32) < bar.arrows * scale {
        return HTCLIENT;
    }
    match ((inside.0 - at.x) as f32 / (bar.button * scale)).ceil() as i32 {
        ..=1 => HTCLOSE,
        2 => HTMAXBUTTON,
        3 => HTMINBUTTON,
        4 if bar.has_cog => HTCLIENT,
        _ => HTCAPTION,
    }
}

/// A taskbar that hides itself needs a line of the screen to notice the mouse at its edge.
fn leave_room_for_taskbar(hwnd: HWND, inside: &mut RECT) {
    // SAFETY: questions about the window's screen, with room for their answers.
    unsafe {
        let Some(info) = monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) else {
            return;
        };
        let hides = |edge: u32| {
            let mut bar: APPBARDATA = std::mem::zeroed();
            bar.cbSize = size_of::<APPBARDATA>() as u32;
            bar.uEdge = edge;
            bar.rc = info.rcMonitor;
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0
        };
        const LINE: i32 = 2;
        if hides(ABE_BOTTOM) {
            inside.bottom -= LINE;
        } else if hides(ABE_TOP) {
            inside.top += LINE;
        } else if hides(ABE_LEFT) {
            inside.left += LINE;
        } else if hides(ABE_RIGHT) {
            inside.right -= LINE;
        }
    }
}

/// A size as WM_SIZE carries it.
fn packed(width: i32, height: i32) -> LPARAM {
    (width as u32 & 0xffff | (height as u32) << 16) as LPARAM
}

/// Windows leaves drawing for when the mouse rests: during a drag, that's too late.
fn draw_now(hwnd: HWND) {
    // SAFETY: a call on our own window.
    unsafe { RedrawWindow(hwnd, null(), null_mut(), RDW_INTERNALPAINT | RDW_UPDATENOW) };
}

fn fill(hwnd: HWND, on: HDC, [red, green, blue]: [u8; 3]) {
    // SAFETY: a brush of our own, let go of here.
    unsafe {
        let mut inside: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut inside);
        let brush = CreateSolidBrush(u32::from_le_bytes([red, green, blue, 0]));
        FillRect(on, &inside, brush);
        DeleteObject(brush);
    }
}

impl State {
    fn mouse(&self, on: Option<Button>, held: Option<Button>) {
        if (self.on.replace(on), self.held.replace(held)) != (on, held) {
            (self.news)(News::Mouse(on, on.is_some() && on == held));
        }
    }
}

unsafe extern "system" fn hear(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    state: usize,
) -> LRESULT {
    // SAFETY: hands on the message as it came.
    let pass = || unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_NCDESTROY {
        // SAFETY: the last message the window gets, so nothing uses the state after it.
        unsafe {
            RemoveWindowSubclass(hwnd, Some(hear), ID);
            drop(Box::from_raw(state as *mut State));
        }
        return pass();
    }
    // SAFETY: it lives until the message above.
    let state = unsafe { &*(state as *const State) };
    match message {
        WM_ERASEBKGND => {
            fill(hwnd, wparam as HDC, state.bar.behind);
            1
        }
        WM_ENTERSIZEMOVE | WM_EXITSIZEMOVE => {
            state.dragged.set(message == WM_ENTERSIZEMOVE);
            if message == WM_EXITSIZEMOVE && state.pulled.take() {
                (state.news)(News::Held(false));
            }
            pass()
        }
        // Only by its edge: moved by its bar, it may come out of a maximized one, and takes its new sizes at once.
        WM_SIZING => {
            if !state.pulled.replace(true) {
                (state.news)(News::Held(true));
            }
            pass()
        }
        WM_NCCALCSIZE if wparam != 0 && framed(hwnd) => {
            // SAFETY: what this message carries.
            let sizes = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
            let top = sizes.rgrc[0].top;
            let answer = pass();
            sizes.rgrc[0].top = top;
            // SAFETY: a question about our own window.
            if unsafe { IsZoomed(hwnd) } != 0 {
                // A maximized window goes past the screen by its edges, on every side.
                sizes.rgrc[0].top += edges(hwnd).1;
                leave_room_for_taskbar(hwnd, &mut sizes.rgrc[0]);
            }
            answer
        }
        WM_NCHITTEST if framed(hwnd) => match pass() {
            inside if inside == HTCLIENT as LRESULT => {
                let bar = Bar {
                    has_cog: state.has_cog.get(),
                    ..state.bar
                };
                part_at(hwnd, bar, lparam) as LRESULT
            }
            edge => edge,
        },
        WM_GETMINMAXINFO => {
            let answer = pass();
            // SAFETY: a question about our own window.
            let at = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            if let Some(screen) = screen(at) {
                let (width, height) = smallest(&screen);
                let (x, y) = edges(hwnd);
                // SAFETY: what this message carries.
                let limits = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                limits.ptMinTrackSize = POINT {
                    x: width + 2 * x,
                    y: height + y,
                };
            }
            answer
        }
        WM_DPICHANGED => {
            let answer = pass();
            // SAFETY: what this message carries, and calls on our own window.
            unsafe {
                let maximized = IsZoomed(hwnd) != 0;
                if framed(hwnd) && !maximized {
                    // The library below adds the height of a bar that isn't there. This is the place Windows asked for.
                    let to = &*(lparam as *const RECT);
                    let (width, height) = (to.right - to.left, to.bottom - to.top);
                    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                    SetWindowPos(hwnd, null_mut(), to.left, to.top, width, height, flags);
                }
                if IsIconic(hwnd) == 0 {
                    // Maximized or in full screen it has the same pixels as before, so Windows says nothing. Slint has
                    // to hear it: they're another size to the eye now, and it would put the old one back.
                    let mut inside: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut inside);
                    let how = if maximized { SIZE_MAXIMIZED } else { SIZE_RESTORED };
                    SendMessageW(hwnd, WM_SIZE, how as WPARAM, packed(inside.right, inside.bottom));
                }
            }
            answer
        }
        WM_NCMOUSEMOVE => {
            let on = button_of(wparam);
            state.mouse(on, state.held.get());
            if on.is_none() {
                return pass();
            }
            // Asked again each time, or Windows doesn't say when the mouse leaves.
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: what it asks for is above.
            unsafe { TrackMouseEvent(&mut track) };
            // Passed on too: this is how Windows knows to show its layouts.
            pass()
        }
        WM_NCMOUSELEAVE => {
            state.mouse(None, None);
            pass()
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => match button_of(wparam) {
            // Windows would draw its own old button here.
            Some(button) => {
                (state.news)(News::BarPressed);
                state.mouse(Some(button), Some(button));
                0
            }
            None => {
                (state.news)(News::BarPressed);
                pass()
            }
        },
        WM_NCLBUTTONUP => {
            let on = button_of(wparam);
            let held = state.held.get();
            state.mouse(on, None);
            match on {
                Some(button) => {
                    if held == on {
                        press(hwnd, button);
                    }
                    0
                }
                None => pass(),
            }
        }
        // Windows would make a command of these, for whoever wants it.
        WM_XBUTTONDOWN | WM_XBUTTONDBLCLK | WM_NCXBUTTONDOWN | WM_NCXBUTTONDBLCLK => 1,
        WM_XBUTTONUP | WM_NCXBUTTONUP => {
            let button = (wparam >> 16) as u16;
            (state.news)(News::Goes {
                forward: button != XBUTTON1,
            });
            1
        }
        // Growing by its edge: drawn at the new size before it has it, so what appears is already there.
        WM_WINDOWPOSCHANGING if state.dragged.get() && framed(hwnd) => {
            let answer = pass();
            // SAFETY: what this message carries, once Windows has settled it, and questions about our own window.
            let (to, inside, maximized) = unsafe {
                let mut inside: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut inside);
                (&*(lparam as *const WINDOWPOS), inside, IsZoomed(hwnd) != 0)
            };
            let edge = edges(hwnd);
            let new = (to.cx - 2 * edge.0, to.cy - edge.1);
            let grows =
                new.0 >= inside.right && new.1 >= inside.bottom && new != (inside.right, inside.bottom);
            if to.flags & SWP_NOSIZE == 0 && !maximized && grows {
                let size = packed(new.0, new.1);
                // SAFETY: the message Windows sends when it's done, sent to our own window ahead of time.
                unsafe { SendMessageW(hwnd, WM_SIZE, SIZE_RESTORED as WPARAM, size) };
                draw_now(hwnd);
                state.ready.set(Some(size));
            }
            answer
        }
        // Drawn already, above.
        WM_SIZE if wparam == SIZE_RESTORED as WPARAM && state.ready.get() == Some(lparam) => 0,
        // Not the size expected, so what was drawn ahead doesn't count.
        WM_SIZE => {
            state.ready.set(None);
            pass()
        }
        WM_WINDOWPOSCHANGED => {
            // SAFETY: what this message carries.
            let resized = unsafe { (*(lparam as *const WINDOWPOS)).flags } & SWP_NOSIZE == 0;
            if resized {
                // What it gains when it grows, until it's drawn: Windows would show it white.
                // SAFETY: our own window's, given back right after.
                unsafe {
                    let on = GetDC(hwnd);
                    fill(hwnd, on, state.bar.behind);
                    ReleaseDC(hwnd, on);
                }
            }
            let answer = pass();
            if resized && state.dragged.get() && state.ready.take().is_none() {
                draw_now(hwnd);
            }
            (state.news)(News::Moved);
            answer
        }
        _ => pass(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_edge_and_corner_can_be_taken_hold_of() {
        let edge = |x, y| edge_at(POINT { x, y }, (1000, 600), (8, 8));
        for (x, y, is) in [
            (-4, 300, HTLEFT),
            (1003, 300, HTRIGHT),
            (500, 603, HTBOTTOM),
            (500, 3, HTTOP),
            (-4, 3, HTTOPLEFT),
            (3, 3, HTTOPLEFT),
            (1003, 12, HTTOPRIGHT),
            (-4, 603, HTBOTTOMLEFT),
            (3, 603, HTBOTTOMLEFT),
            (1003, 596, HTBOTTOMRIGHT),
        ] {
            assert_eq!(edge(x, y), Some(is), "{x}, {y}");
        }
        for (x, y) in [(0, 300), (999, 300), (500, 599), (500, 8), (999, 8)] {
            assert_eq!(edge(x, y), None, "{x}, {y}");
        }
    }

    #[test]
    fn the_bar_is_its_three_buttons_and_the_rest_of_it() {
        let bar = Bar {
            height: 36.0,
            button: 46.0,
            arrows: 80.0,
            behind: [0; 3],
            has_cog: false,
        };
        for (scale, edge) in [(1.0, 8), (1.5, 11), (2.0, 13)] {
            let part = |x: f32, y: f32, edge| {
                let at = POINT {
                    x: 2000 - (x * scale) as i32,
                    y: (y * scale) as i32,
                };
                part_of(at, (2000, 1200), edge, bar, scale)
            };
            let edges = Some((edge, edge));
            let with_cog = |x: f32| {
                let at = POINT {
                    x: 2000 - (x * scale) as i32,
                    y: (20.0 * scale) as i32,
                };
                part_of(at, (2000, 1200), edges, Bar { has_cog: true, ..bar }, scale)
            };
            assert_eq!(
                [115.0, 160.0, 190.0].map(with_cog),
                [HTMINBUTTON, HTCLIENT, HTCAPTION]
            );
            // The arrows, which are there when the cog isn't.
            let whole = 2000.0 / scale;
            let from_left = |x: f32| part(whole - x, 20.0, edges);
            assert_eq!([2.0, 78.0, 100.0].map(from_left), [HTCLIENT, HTCLIENT, HTCAPTION]);
            assert_eq!(with_cog(whole - 20.0), HTCAPTION);
            for (from_right, is) in [
                (20.0, HTCLOSE),
                (69.0, HTMAXBUTTON),
                (115.0, HTMINBUTTON),
                (150.0, HTCAPTION),
            ] {
                assert_eq!(part(from_right, 20.0, edges), is, "{from_right} at {scale}");
                assert_eq!(part(from_right, 37.0, edges), HTCLIENT, "under it, at {scale}");
                // Maximized, the screen's very top is the bar.
                assert_eq!(
                    part(from_right, 0.0, None),
                    is,
                    "{from_right} at the top, at {scale}"
                );
            }
        }
    }
}
