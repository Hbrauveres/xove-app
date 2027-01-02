//! Xovê's icon in Windows' tray. Windows says what was done to it with messages, to a window of its own that nobody sees.
//!
//! None of them does more than open Xovê or its menu.
use crate::place::Rect;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
    },
    UI::{
        HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
        Shell::{
            NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON, NIIF_NOSOUND,
            NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS,
            NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
            NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            CreateIcon, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, FindWindowW,
            GWLP_USERDATA, GetWindowLongPtrW, HICON, RegisterClassW, RegisterWindowMessageW, SM_CXICON,
            SM_CXSMICON, SetWindowLongPtrW, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_RBUTTONUP,
            WM_SETTINGCHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
        },
    },
};
use xove_design::{TraySign, tray_icon};

/// What the icon's messages are called.
const CALLS: u32 = WM_APP + 1;
/// The keyboard's press. Windows' own headers make it from the other one.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
/// Xovê has only one.
const ID: u32 = 1;

/// What was done to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Opens,
    /// What Windows said for it last was pressed.
    Said,
    /// Its menu was asked for, here on the screens, by the keyboard or the mouse.
    Menu {
        at: [i32; 2],
        by_keys: bool,
    },
}

/// What the rest of Xovê needs of an icon. The tests have one that isn't Windows'.
pub trait Icon {
    fn shows(&self, sign: TraySign, tip: &str);
    /// Windows says this for Xovê, in place of what it said before. Without a picture it has Xovê's.
    ///
    /// This is the one place to change once Xovê is installed: Windows then takes notifications with buttons
    /// (`About::buttons` in `xove_core::notify`, which `Tray::does` already carries out), and with Xovê's own name.
    fn says(&self, title: &str, line: &str, picture: Option<&Pixels>);
    /// What it said last is no longer true.
    fn takes_back(&self);
    /// How big a picture beside what it says is.
    fn picture_size(&self) -> u32;
    /// Where it is on the screens, when Windows knows.
    fn place(&self) -> Option<Rect>;
    /// The keyboard goes back to where it was asked from.
    fn takes_the_keyboard(&self);
}

/// A picture as Xovê draws it.
pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

struct State {
    window: Cell<HWND>,
    /// Sent to every window when the taskbar is made again, as after Explorer crashed: no icon is there any more.
    made_again: u32,
    shown: RefCell<(TraySign, String)>,
    /// How it was drawn the last time: its size, and for a light taskbar or not.
    drawn: Cell<Option<(u32, bool)>>,
    /// The mouse's other button was just let go on it. The keyboard asks for the menu without that.
    by_mouse: Cell<bool>,
    press: Box<dyn Fn(Press)>,
}

pub struct TrayIcon(Box<State>);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Into a text of a fixed size, whole letters only.
fn fill(to: &mut [u16], text: &str) {
    let mut at = 0;
    for letter in text.chars() {
        let mut units = [0; 2];
        let units = letter.encode_utf16(&mut units);
        if at + units.len() >= to.len() {
            break;
        }
        to[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
    to[at] = 0;
}

/// The taskbar's own colour, which isn't the programs'. Dark when Windows doesn't say.
pub fn is_light() -> bool {
    number("Themes\\Personalize", "SystemUsesLightTheme").is_some_and(|value| value != 0)
}

/// Windows' own switch for the notifications of every program is off. Each program has one too, which Windows only tells
/// those that are installed.
pub fn is_silenced() -> bool {
    number("PushNotifications", "ToastEnabled") == Some(0)
}

/// One of the person's own settings of Windows, only read.
fn number(part: &str, name: &str) -> Option<u32> {
    let key = wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\{part}"));
    let name = wide(name);
    let (mut value, mut size) = (0u32, 4u32);
    // SAFETY: texts that end in 0, and room for a number of 4 bytes, all alive during the call.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (error == 0).then_some(value)
}

/// How big Windows draws a small icon, or a large one, where the taskbar is.
fn size(large: bool) -> u32 {
    let name = wide("Shell_TrayWnd");
    // SAFETY: a text that ends in 0, and questions about a window, which Windows answers also when it's gone.
    let size = unsafe {
        let bar = FindWindowW(name.as_ptr(), null());
        let dpi = match GetDpiForWindow(bar) {
            0 => GetDpiForSystem(),
            dpi => dpi,
        };
        GetSystemMetricsForDpi(if large { SM_CXICON } else { SM_CXSMICON }, dpi)
    };
    u32::try_from(size).ok().filter(|size| *size > 0).unwrap_or(16)
}

/// Windows' own kind of picture, freed when it's dropped: Windows keeps a copy of what it's given.
pub struct Drawn(HICON);

impl Drawn {
    pub fn of(picture: &SharedPixelBuffer<Rgba8Pixel>) -> Option<Self> {
        let pixels = picture.as_slice().iter();
        let colours: Vec<u8> = pixels.flat_map(|one| [one.b, one.g, one.r, one.a]).collect();
        let (wide, tall) = (picture.width() as i32, picture.height() as i32);
        // One bit for each pixel, in lines of whole pairs of bytes. What's see-through is in the colours.
        let past = vec![0u8; (picture.width().div_ceil(16) * 2 * picture.height()) as usize];
        // SAFETY: both have as many bytes as this size needs, and are only read during the call.
        let icon = unsafe {
            CreateIcon(
                GetModuleHandleW(null()),
                wide,
                tall,
                1,
                32,
                past.as_ptr(),
                colours.as_ptr(),
            )
        };
        (!icon.is_null()).then_some(Self(icon))
    }
}

impl Drop for Drawn {
    fn drop(&mut self) {
        // SAFETY: made by `of`, and nobody else has it.
        unsafe { DestroyIcon(self.0) };
    }
}

impl State {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window.get(),
            uID: ID,
            ..Default::default()
        }
    }

    fn tell(what: u32, data: &NOTIFYICONDATAW) -> bool {
        // SAFETY: `data` says its own size, and is only read during the call.
        unsafe { Shell_NotifyIconW(what, data) != 0 }
    }

    /// Puts it in the tray, or changes the one that's there.
    fn draw(&self) {
        let (size, on_light) = (size(false), is_light());
        let shown = self.shown.borrow();
        let Some(picture) = Drawn::of(&tray_icon(shown.0, size, on_light)) else {
            return;
        };
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CALLS;
        data.hIcon = picture.0;
        fill(&mut data.szTip, &shown.1);
        if !Self::tell(NIM_MODIFY, &data) {
            // It isn't there. Right after signing in to Windows the taskbar isn't either: `made_again` comes then.
            if !Self::tell(NIM_ADD, &data) {
                return;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Self::tell(NIM_SETVERSION, &data);
        }
        self.drawn.set(Some((size, on_light)));
    }

    /// The taskbar may be of another colour or scale.
    fn follows_windows(&self) {
        if self.drawn.get() != Some((size(false), is_light())) {
            self.draw();
        }
    }

    /// True: it was ours, and nothing else has to hear it.
    fn hears(&self, message: u32, what: WPARAM, more: LPARAM) -> bool {
        match message {
            CALLS => {
                // With this version what was done is here, and where in the other one.
                let does = (more as u32) & 0xffff;
                let by_mouse = self.by_mouse.replace(does == WM_RBUTTONUP);
                match does {
                    NIN_SELECT | NIN_KEYSELECT => (self.press)(Press::Opens),
                    NIN_BALLOONUSERCLICK => (self.press)(Press::Said),
                    WM_CONTEXTMENU => {
                        let side = |at: usize| i32::from((what >> at) as u16 as i16);
                        let at = [side(0), side(16)];
                        let by_keys = !by_mouse;
                        (self.press)(Press::Menu { at, by_keys });
                    }
                    _ => {}
                }
                true
            }
            // Nobody closes it but Xovê.
            WM_CLOSE => true,
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                self.follows_windows();
                false
            }
            _ if message == self.made_again && message != 0 => {
                self.draw();
                false
            }
            _ => false,
        }
    }
}

unsafe extern "system" fn hear(window: HWND, message: u32, what: WPARAM, more: LPARAM) -> LRESULT {
    // SAFETY: nothing, or the state that `new` put there. It's taken away before the state goes.
    let state = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref() };
    if state.is_some_and(|state| state.hears(message, what, more)) {
        return 0;
    }
    // SAFETY: the message goes on as it came.
    unsafe { DefWindowProcW(window, message, what, more) }
}

impl TrayIcon {
    /// `press` is called from inside Windows' messages: it only takes note.
    pub fn new(sign: TraySign, tip: &str, press: impl Fn(Press) + 'static) -> io::Result<Self> {
        let (class, name) = (wide("Xove tray"), wide("TaskbarCreated"));
        // SAFETY: texts that end in 0, alive during the calls, and `hear`, which lives as long as the program.
        let (window, made_again) = unsafe {
            let program = GetModuleHandleW(null());
            let kind = WNDCLASSW {
                lpfnWndProc: Some(hear),
                hInstance: program,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            // The second time it's there already.
            RegisterClassW(&kind);
            // Not one for messages only: those aren't told of the taskbar, nor of its colour.
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                program,
                null::<c_void>(),
            );
            (window, RegisterWindowMessageW(name.as_ptr()))
        };
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        let state = Box::new(State {
            window: Cell::new(window),
            made_again,
            shown: RefCell::new((sign, tip.to_owned())),
            drawn: Cell::default(),
            by_mouse: Cell::default(),
            press: Box::new(press),
        });
        // SAFETY: our own window. The state is in a box, so it stays where it is until `drop`.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, (&raw const *state) as isize) };
        state.draw();
        Ok(Self(state))
    }
}

impl Icon for TrayIcon {
    fn shows(&self, sign: TraySign, tip: &str) {
        let new = (sign, tip.to_owned());
        if *self.0.shown.borrow() != new {
            self.0.shown.replace(new);
            self.0.draw();
        }
    }

    fn says(&self, title: &str, line: &str, picture: Option<&Pixels>) {
        // Windows shows it on its own dark or light, so Xovê's has the sign on its tile, as on the taskbar.
        let picture = match picture {
            Some(picture) => Drawn::of(picture),
            None => Drawn::of(&xove_design::app_button(self.picture_size())),
        };
        let mut data = self.0.data();
        data.uFlags = NIF_INFO;
        fill(&mut data.szInfoTitle, title);
        fill(&mut data.szInfo, line);
        data.dwInfoFlags = NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        if let Some(picture) = &picture {
            data.hBalloonIcon = picture.0;
            data.dwInfoFlags |= NIIF_USER | NIIF_LARGE_ICON;
        }
        State::tell(NIM_MODIFY, &data);
    }

    fn takes_back(&self) {
        // An empty line takes away what's there.
        let mut data = self.0.data();
        data.uFlags = NIF_INFO;
        State::tell(NIM_MODIFY, &data);
    }

    fn picture_size(&self) -> u32 {
        size(true)
    }

    fn place(&self) -> Option<Rect> {
        let which = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.0.window.get(),
            uID: ID,
            ..Default::default()
        };
        let mut place = RECT::default();
        // SAFETY: `which` says its own size, and there's room for the answer.
        let answer = unsafe { Shell_NotifyIconGetRect(&which, &mut place) };
        (answer == 0).then_some(Rect {
            x: place.left,
            y: place.top,
            width: place.right - place.left,
            height: place.bottom - place.top,
        })
    }

    fn takes_the_keyboard(&self) {
        State::tell(NIM_SETFOCUS, &self.0.data());
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        State::tell(NIM_DELETE, &self.0.data());
        // SAFETY: our own window, of this thread. Nothing reads the state from here on.
        unsafe {
            SetWindowLongPtrW(self.0.window.get(), GWLP_USERDATA, 0);
            DestroyWindow(self.0.window.get());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// One with no window, so nothing of it is in the person's tray.
    fn state() -> (State, Rc<RefCell<Vec<Press>>>) {
        let heard: Rc<RefCell<Vec<Press>>> = Rc::default();
        let hears = heard.clone();
        let state = State {
            window: Cell::new(null_mut()),
            made_again: 0,
            shown: RefCell::new((TraySign::Out, "Xovê".into())),
            drawn: Cell::default(),
            by_mouse: Cell::default(),
            press: Box::new(move |press| hears.borrow_mut().push(press)),
        };
        (state, heard)
    }

    #[test]
    fn a_press_opens_xove_and_the_other_button_its_menu() {
        let (state, heard) = state();
        for what in [NIN_SELECT, NIN_KEYSELECT, NIN_BALLOONUSERCLICK] {
            assert!(state.hears(CALLS, 0, (1 << 16 | what) as LPARAM));
        }
        // At the left of the main screen.
        let at = (900usize << 16) | usize::from(-40i16 as u16);
        assert!(state.hears(CALLS, at, (1 << 16 | WM_CONTEXTMENU) as LPARAM));
        // The mouse over it, and a button that goes down, are nothing yet.
        for what in [0x200, 0x201, 0x204] {
            assert!(state.hears(CALLS, 0, (1 << 16 | what) as LPARAM));
        }
        assert!(state.hears(CALLS, 0, (1 << 16 | WM_RBUTTONUP) as LPARAM));
        assert!(state.hears(CALLS, at, (1 << 16 | WM_CONTEXTMENU) as LPARAM));
        let menu = |by_keys| Press::Menu {
            at: [-40, 900],
            by_keys,
        };
        let opens = Press::Opens;
        assert_eq!(
            *heard.borrow(),
            [opens, opens, Press::Said, menu(true), menu(false)]
        );
    }

    #[test]
    fn no_other_message_does_anything() {
        let (state, heard) = state();
        assert!(state.hears(WM_CLOSE, 0, 0), "it stays");
        for message in (WM_APP..WM_APP + 64).filter(|message| *message != CALLS) {
            assert!(!state.hears(message, 1, 1));
        }
        for what in 0..0x1000 {
            let known = [NIN_SELECT, NIN_KEYSELECT, NIN_BALLOONUSERCLICK, WM_CONTEXTMENU];
            if !known.contains(&what) {
                state.hears(CALLS, 0, what as LPARAM);
            }
        }
        assert!(heard.borrow().is_empty());
    }

    #[test]
    fn what_doesnt_fit_is_cut_between_letters() {
        let mut to = [1; 6];
        fill(&mut to, "Xovê em Sofá");
        assert_eq!(String::from_utf16_lossy(&to[..5]), "Xovê ");
        assert_eq!(to[5], 0);
        let mut to = [1; 4];
        fill(&mut to, "ab🛋c");
        assert_eq!(to, [u16::from(b'a'), u16::from(b'b'), 0, 1]);
    }

    #[test]
    #[ignore = "puts an icon in the person's own tray for a moment"]
    fn its_really_in_the_tray_and_leaves_it() {
        let icon = TrayIcon::new(TraySign::Out, "Xovê", |_| {}).unwrap();
        assert!(icon.0.drawn.get().is_some(), "Windows took it");
        icon.shows(TraySign::InRoom, "Xovê, in Sofá");
        // Explorer started again: it's put there by itself, and there's still only one.
        assert!(!icon.0.hears(icon.0.made_again, 0, 0));
        let gone = icon.0.data();
        assert!(State::tell(NIM_MODIFY, &gone));
        println!("it's at {:?}", icon.place());
        drop(icon);
        assert!(!State::tell(NIM_MODIFY, &gone));
    }

    #[test]
    fn windows_takes_the_picture_at_every_size() {
        for size in [16, 20, 24, 32] {
            assert!(Drawn::of(&tray_icon(TraySign::Live, size, false)).is_some());
        }
    }
}
