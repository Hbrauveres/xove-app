//! What Windows has to know of the small picture's window: it's over every other one and never the one in use, it isn't
//! in the taskbar, and the mouse goes past what isn't drawn.
use crate::{frame::Frame, place::Rect};
use slint::winit_030::winit::window::Window;
use std::{cell::Cell, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::Threading::GetCurrentProcessId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW,
            GetWindowThreadProcessId, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE, STYLESTRUCT, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetLayeredWindowAttributes, SetWindowDisplayAffinity,
            SetWindowLongPtrW, SetWindowPos, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_MOUSEACTIVATE,
            WM_NCDESTROY, WM_STYLECHANGING, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        },
    },
};

const ALWAYS: u32 = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
/// Any number: it only has to differ from the others of this window.
const ID: usize = 0x584f;

pub struct Pane {
    hwnd: HWND,
    frame: Frame,
    /// The mouse goes past it now. Its messages read it too.
    past: Rc<Cell<bool>>,
    left_out: Cell<bool>,
}

fn styles(had: u32, past: bool) -> u32 {
    let rest = had & !(WS_EX_APPWINDOW | WS_EX_TRANSPARENT);
    rest | ALWAYS | if past { WS_EX_TRANSPARENT } else { 0 }
}

impl Pane {
    /// Before it's ever seen.
    pub fn take(window: &Window) -> Option<Self> {
        let frame = Frame::of(window)?;
        let hwnd = frame.address() as HWND;
        let past = Rc::new(Cell::new(true));
        let theirs = Rc::into_raw(past.clone());
        // SAFETY: the window is alive and of this thread. `theirs` is given back with it, in WM_NCDESTROY.
        unsafe {
            if SetWindowSubclass(hwnd, Some(hear), ID, theirs as usize) == 0 {
                drop(Rc::from_raw(theirs));
                return None;
            }
        }
        let this = Self {
            hwnd,
            frame,
            past,
            left_out: Cell::default(),
        };
        this.cover(true);
        this.style();
        // SAFETY: calls on our own window. A window of this kind shows nothing until it's said how much of it does.
        unsafe {
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, same);
        }
        Some(this)
    }

    /// The library below writes the styles again when it changes one of its own: `hear` puts these back.
    fn style(&self) {
        // SAFETY: calls on our own window.
        unsafe {
            let had = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            let now = styles(had, self.past.get());
            if now != had {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, now as isize);
            }
        }
    }

    pub fn cover(&self, on: bool) {
        self.frame.cover(on);
    }

    /// There, over every other window, and without being the one in use.
    pub fn put(&self, there: Rect) {
        // SAFETY: a call on our own window.
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                there.x,
                there.y,
                there.width,
                there.height,
                SWP_NOACTIVATE,
            );
        }
    }

    pub fn lets_the_mouse_past(&self, yes: bool) {
        if self.past.replace(yes) != yes {
            self.style();
        }
    }

    /// Out of what's captured of the screen. It's out of my own screenshots too, so only while it has to be. Whether
    /// it is.
    pub fn leave_out(&self, yes: bool) -> bool {
        if self.left_out.get() != yes {
            let how = if yes { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            // SAFETY: a call on our own window. A Windows older than this says no.
            if unsafe { SetWindowDisplayAffinity(self.hwnd, how) } != 0 {
                self.left_out.set(yes);
            }
        }
        self.left_out.get()
    }
}

/// Where the mouse is on the screens.
pub fn mouse() -> Option<[i32; 2]> {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: a place for the answer.
    (unsafe { GetCursorPos(&mut at) } != 0).then_some([at.x, at.y])
}

/// What's in front for a moment on the way from one program to another, and is none.
const BETWEEN: [&str; 8] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "TaskListThumbnailWnd",
    "TopLevelWindowForOverflowXamlIsland",
    "MultitaskingViewFrame",
    "XamlExplorerHostIslandWindow",
    "ForegroundStaging",
    "TaskSwitcherWnd",
];

/// Another program is in use. A dialog of ours, or Windows' own for choosing a file, isn't one. None: it can't be told yet.
pub fn is_another_in_use() -> Option<bool> {
    // SAFETY: questions about a window, which Windows answers also when it's gone, with room for the answers.
    unsafe {
        let used = GetForegroundWindow();
        if used.is_null() {
            return None;
        }
        let (mut whose, mut name) = (0, [0u16; 64]);
        GetWindowThreadProcessId(used, &mut whose);
        let long = GetClassNameW(used, name.as_mut_ptr(), name.len() as i32);
        let name = String::from_utf16_lossy(&name[..usize::try_from(long).unwrap_or(0)]);
        is_another(&name, whose, GetCurrentProcessId())
    }
}

fn is_another(class: &str, whose: u32, mine: u32) -> Option<bool> {
    if whose == mine {
        return Some(false);
    }
    (whose != 0 && !BETWEEN.contains(&class)).then_some(true)
}

unsafe extern "system" fn hear(
    hwnd: HWND,
    message: u32,
    what: WPARAM,
    more: LPARAM,
    _: usize,
    past: usize,
) -> LRESULT {
    let past = past as *const Cell<bool>;
    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_STYLECHANGING if what as i32 == GWL_EXSTYLE => {
            // SAFETY: with this message Windows lends the styles, to be changed before they count. `past` lives as long
            // as the window.
            unsafe {
                let new = &mut *(more as *mut STYLESTRUCT);
                new.styleNew = styles(new.styleNew, (*past).get());
            }
        }
        WM_NCDESTROY => {
            // SAFETY: the last message of the window, so nothing reads it after this.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(hear), ID);
                drop(Rc::from_raw(past));
            }
        }
        _ => {}
    }
    // SAFETY: the message goes on as it came.
    unsafe { DefSubclassProc(hwnd, message, what, more) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_takes_the_keyboard_nor_a_place_in_the_taskbar_whatever_else_changes() {
        for had in [0, WS_EX_APPWINDOW, WS_EX_TRANSPARENT | WS_EX_APPWINDOW] {
            for past in [true, false] {
                let now = styles(had, past);
                assert_eq!(now & ALWAYS, ALWAYS);
                assert_eq!(now & WS_EX_APPWINDOW, 0);
                assert_eq!(now & WS_EX_TRANSPARENT != 0, past);
            }
        }
    }

    #[test]
    fn a_window_of_ours_isnt_another_program_nor_is_what_windows_shows_on_the_way() {
        assert_eq!(is_another("#32770", 7, 7), Some(false), "a dialog of ours");
        assert_eq!(is_another("Chrome_WidgetWin_1", 8, 7), Some(true));
        assert_eq!(is_another("Progman", 8, 7), Some(true), "the desktop");
        for between in BETWEEN {
            assert_eq!(is_another(between, 8, 7), None);
        }
        assert_eq!(is_another("", 0, 7), None);
    }
}
