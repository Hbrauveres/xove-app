//! What Windows has to know of a window of Xovê's that's over every other one and isn't in the taskbar. The small
//! picture's is never the one in use, and the mouse goes past what isn't drawn of it.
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

const ALWAYS: u32 = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
/// Any number: it only has to differ from the others of this window.
const ID: usize = 0x584f;

/// Whether a press on it makes it the one in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// The small picture: the keyboard stays with the program under it.
    Never,
    /// A menu, which has the keyboard while it's open.
    Takes,
}

/// What its messages read too.
struct Kind {
    takes: Use,
    /// The mouse goes past it now.
    past: Cell<bool>,
}

pub struct Pane {
    hwnd: HWND,
    frame: Frame,
    kind: Rc<Kind>,
    left_out: Cell<bool>,
}

fn styles(had: u32, kind: &Kind) -> u32 {
    let rest = had & !(WS_EX_APPWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE);
    let never = if kind.takes == Use::Never {
        WS_EX_NOACTIVATE
    } else {
        0
    };
    rest | ALWAYS | never | if kind.past.get() { WS_EX_TRANSPARENT } else { 0 }
}

impl Pane {
    /// Before it's ever seen.
    pub fn take(window: &Window, takes: Use) -> Option<Self> {
        let frame = Frame::of(window)?;
        let hwnd = frame.address() as HWND;
        let kind = Rc::new(Kind {
            takes,
            past: Cell::new(takes == Use::Never),
        });
        let theirs = Rc::into_raw(kind.clone());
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
            kind,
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
            let now = styles(had, &self.kind);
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
        if self.kind.past.replace(yes) != yes {
            self.style();
        }
    }

    /// The one in use, with the keyboard.
    pub fn takes_the_keyboard(&self) {
        self.frame.come_forward();
    }

    /// Windows 11 rounds its corners, for one that can't be see-through. An older one leaves them as they are.
    pub fn is_rounded(&self) {
        self.frame.round();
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
    kind: usize,
) -> LRESULT {
    let kind = kind as *const Kind;
    match message {
        // SAFETY: `kind` lives as long as the window.
        WM_MOUSEACTIVATE if unsafe { (*kind).takes } == Use::Never => return MA_NOACTIVATE as LRESULT,
        WM_STYLECHANGING if what as i32 == GWL_EXSTYLE => {
            // SAFETY: with this message Windows lends the styles, to be changed before they count. `kind` lives as long
            // as the window.
            unsafe {
                let new = &mut *(more as *mut STYLESTRUCT);
                new.styleNew = styles(new.styleNew, &*kind);
            }
        }
        WM_NCDESTROY => {
            // SAFETY: the last message of the window, so nothing reads it after this.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(hear), ID);
                drop(Rc::from_raw(kind));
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
    use crate::OverWindow;
    use slint::{
        ComponentHandle,
        winit_030::{WinitWindowAccessor, winit},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowDisplayAffinity, IsWindowVisible};

    #[test]
    #[ignore = "makes a real window, and never shows it"]
    fn windows_takes_all_of_it_on_the_real_window() {
        let mut events = winit::event_loop::EventLoop::with_user_event();
        winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut events, true);
        crate::window::drawn_by(xove_design::has_graphics_card())
            .with_winit_event_loop_builder(events)
            .select()
            .unwrap();
        let over = OverWindow::new().unwrap();
        let shown = over.as_weak();
        slint::spawn_local(async move {
            let over = shown.upgrade().unwrap();
            let under = over.window().winit_window().await.unwrap();
            let pane = Pane::take(&under, Use::Never).unwrap();
            let hwnd = pane.hwnd;
            // SAFETY: questions about our own window, with room for the answers.
            let has = || unsafe {
                assert_eq!(IsWindowVisible(hwnd), 0);
                GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32
            };
            let all = ALWAYS | WS_EX_NOACTIVATE;
            assert_eq!(has() & (all | WS_EX_TRANSPARENT), all | WS_EX_TRANSPARENT);
            pane.put(Rect {
                x: 0,
                y: 0,
                width: 1280,
                height: 700,
            });
            assert_eq!(under.inner_size(), winit::dpi::PhysicalSize::new(1280, 700));
            pane.lets_the_mouse_past(false);
            assert_eq!(has() & (all | WS_EX_TRANSPARENT), all);
            // The library writes its own styles, and these stay.
            under.set_resizable(false);
            under.set_enabled_buttons(winit::window::WindowButtons::empty());
            assert_eq!(has() & (all | WS_EX_APPWINDOW), all);
            for out in [true, false] {
                assert_eq!(pane.leave_out(out), out);
                let mut how = 0;
                // SAFETY: as above.
                assert_ne!(unsafe { GetWindowDisplayAffinity(hwnd, &mut how) }, 0);
                assert_eq!(how, if out { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
            }
            has();
            let _ = slint::quit_event_loop();
        })
        .unwrap();
        slint::run_event_loop_until_quit().unwrap();
    }

    #[test]
    fn only_a_menu_takes_the_keyboard_and_none_has_a_place_in_the_taskbar_whatever_else_changes() {
        for had in [0, WS_EX_APPWINDOW, WS_EX_TRANSPARENT | WS_EX_APPWINDOW] {
            for (takes, past) in [(Use::Never, true), (Use::Never, false), (Use::Takes, false)] {
                let kind = Kind {
                    takes,
                    past: Cell::new(past),
                };
                let now = styles(had | WS_EX_NOACTIVATE, &kind);
                assert_eq!(now & ALWAYS, ALWAYS);
                assert_eq!(now & WS_EX_APPWINDOW, 0);
                assert_eq!(now & WS_EX_NOACTIVATE != 0, takes == Use::Never);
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
