//! How Xovê looks. The pieces are in `ui/`, for any window to import from `ui/design.slint`; this is what the page
//! and the tests need to open them, and the line of toasts.
mod toasts;

pub use toasts::{OnScreen, ToastLine};

slint::include_modules!();

/// The line of toasts of a window of this crate. The app does the same with its own.
macro_rules! toasts_of {
    ($name:ident, $window:ty) => {
        pub fn $name(window: &$window) -> ToastLine {
            use slint::{ComponentHandle, Global};
            let shown = window.as_weak();
            let line = ToastLine::new(move |on_screen| {
                if let Some(window) = shown.upgrade() {
                    let toasts = Toasts::get(&window);
                    toasts.set_text(on_screen.text.into());
                    toasts.set_bad(on_screen.bad);
                    toasts.set_waiting(on_screen.waiting as i32);
                }
            });
            let toasts = Toasts::get(window);
            let (dismissed, held) = (line.clone(), line.clone());
            toasts.on_dismiss(move || dismissed.dismiss());
            toasts.on_hold(move |on| held.hold(on));
            line
        }
    };
}

toasts_of!(toasts_of_page, Page);
toasts_of!(toasts_of_floats, Floats);
