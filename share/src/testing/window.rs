//! A small window of our own, with pictures made for it.
use crate::sources::{Source, WindowId};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, w},
};

/// Each corner's colour: red, green and blue.
pub const CORNERS: [[u8; 3]; 4] = [[200, 40, 40], [40, 180, 60], [50, 70, 210], [220, 200, 60]];
/// The number of the picture, as squares across the middle: white is 1. The rest of the middle is grey.
pub const BITS: u32 = 12;
pub const GREY: [u8; 3] = [128, 128, 128];

pub struct TestWindow {
    pub id: WindowId,
    size: Arc<Mutex<(i32, i32)>>,
    still: Arc<AtomicBool>,
    busy: Arc<AtomicI32>,
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

unsafe extern "system" fn answer(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: what Windows gave, given back.
    unsafe { DefWindowProcW(window, what, w, l) }
}

impl TestWindow {
    pub fn open(width: i32, height: i32) -> Self {
        Self::open_as(width, height, "Xovê's test", false)
    }

    /// `listed` as any program's window is, on the taskbar and in the picker of another program.
    pub fn open_as(width: i32, height: i32, title: &str, listed: bool) -> Self {
        let title = HSTRING::from(title);
        let kind = if listed {
            WS_EX_APPWINDOW
        } else {
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
        };
        let size = Arc::new(Mutex::new((width, height)));
        let (still, busy, over) = <(Arc<AtomicBool>, Arc<AtomicI32>, Arc<AtomicBool>)>::default();
        let (say, hear) = mpsc::channel();
        let its = (size.clone(), still.clone(), busy.clone(), over.clone());
        let thread = std::thread::spawn(move || {
            let (size, still, busy, over) = its;
            let mut drawn = 0;
            let mut now = *size.lock().unwrap();
            // SAFETY: Windows' own icon for a program.
            let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap();
            let class = WNDCLASSW {
                lpfnWndProc: Some(answer),
                hIcon: icon,
                lpszClassName: w!("xove-share-test"),
                ..Default::default()
            };
            // SAFETY: a window of this thread, which draws on it and closes it.
            unsafe {
                RegisterClassW(&class);
                let window = CreateWindowExW(
                    kind,
                    class.lpszClassName,
                    &title,
                    WS_POPUP,
                    8,
                    8,
                    now.0,
                    now.1,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                draw(window, now, 0);
                say.send(window.0 as isize).unwrap();
                let begin = Instant::now();
                while !over.load(Ordering::Relaxed) {
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                    let wanted = *size.lock().unwrap();
                    if wanted != now {
                        now = wanted;
                        let how = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                        SetWindowPos(window, None, 0, 0, now.0, now.1, how).unwrap();
                        draw(window, now, drawn);
                    }
                    let side = busy.load(Ordering::Relaxed);
                    if side > 0 {
                        noise(window, now, side, begin.elapsed().as_nanos() as u64 | 1);
                        std::thread::sleep(Duration::from_millis(14));
                        continue;
                    }
                    let picture = (begin.elapsed().as_millis() / 16) as u32;
                    if !still.load(Ordering::Relaxed) && picture != drawn {
                        draw(window, now, picture);
                        drawn = picture;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                DestroyWindow(window).unwrap();
            }
        });
        Self {
            id: WindowId(hear.recv().unwrap()),
            size,
            still,
            busy,
            over,
            thread: Some(thread),
        }
    }

    pub fn source(&self) -> Source {
        Source::Window(self.id)
    }

    pub fn resize(&self, width: i32, height: i32) {
        *self.size.lock().unwrap() = (width, height);
    }

    pub fn stay_still(&self, still: bool) {
        self.still.store(still, Ordering::Relaxed);
    }

    /// Squares of any colour, this large and all new each time, instead of the picture.
    pub fn be_busy(&self, side: i32) {
        self.busy.store(side, Ordering::Relaxed);
    }

    /// To the taskbar and back, without taking the keyboard from anyone.
    pub fn minimise(id: WindowId, on: bool) {
        let how = if on { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE };
        // SAFETY: it only asks; a window that's gone doesn't answer.
        let _ = unsafe { ShowWindowAsync(id.handle(), how) };
    }

    /// As a program does that stays by the clock when its window is closed.
    pub fn hide(&self, hidden: bool) {
        let how = if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE };
        // SAFETY: as above.
        let _ = unsafe { ShowWindowAsync(self.id.handle(), how) };
    }

    pub fn close(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

/// All of it at once, so no picture is ever half of two.
fn draw(window: HWND, (width, height): (i32, i32), number: u32) {
    let at = |x: i32, y: i32, w: i32, h: i32| RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    // SAFETY: everything made here is let go here.
    unsafe {
        let screen = GetDC(Some(window));
        let page = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, width, height);
        let before = SelectObject(page, picture.into());
        let fill = |place: RECT, [r, g, b]: [u8; 3]| {
            let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([r, g, b, 0])));
            FillRect(page, &place, brush);
            let _ = DeleteObject(brush.into());
        };
        let (w, h) = (width / 2, height / 2);
        for (i, colour) in CORNERS.into_iter().enumerate() {
            fill(
                at(i as i32 % 2 * w, i as i32 / 2 * h, width - w, height - h),
                colour,
            );
        }
        fill(at(0, height * 2 / 5, width, height / 5), GREY);
        let side = width / BITS as i32;
        for bit in 0..BITS {
            let colour = if number >> bit & 1 == 1 { [255; 3] } else { [0; 3] };
            fill(at(bit as i32 * side, height * 2 / 5, side, height / 5), colour);
        }
        BitBlt(screen, 0, 0, width, height, Some(page), 0, 0, SRCCOPY).unwrap();
        SelectObject(page, before);
        let _ = DeleteObject(picture.into());
        let _ = DeleteDC(page);
        ReleaseDC(Some(window), screen);
    }
}

fn noise(window: HWND, size: (i32, i32), side: i32, mut seed: u64) {
    let (width, height) = (size.0 / side, size.1 / side);
    let points: Vec<u32> = (0..width * height)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u32
        })
        .collect();
    let about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `points` has as many as `about` says.
    unsafe {
        let screen = GetDC(Some(window));
        let from = Some(points.as_ptr().cast());
        StretchDIBits(
            screen,
            0,
            0,
            size.0,
            size.1,
            0,
            0,
            width,
            height,
            from,
            &about,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        ReleaseDC(Some(window), screen);
    }
}
