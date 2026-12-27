//! How Xovê looks. The pieces are in `ui/`, for any window to import from `ui/design.slint`; this is what the page
//! and the tests need to open them, and the line of toasts.
mod ambilight;
mod banner;
mod toasts;

pub use banner::banner;
pub use toasts::{Card, ToastLine, follow};

slint::include_modules!();

/// The line of toasts of a window of this crate. The app does the same with its own.
macro_rules! toasts_of {
    ($name:ident, $window:ty) => {
        pub fn $name(window: &$window) -> ToastLine {
            use slint::{ComponentHandle, Global, ModelRc, VecModel};
            use std::rc::Rc;
            let cards: Rc<VecModel<ToastCard>> = Rc::default();
            Toasts::get(window).set_cards(ModelRc::from(cards.clone()));
            let shown = window.as_weak();
            let line = ToastLine::new(move |pile| {
                follow(
                    &cards,
                    pile,
                    |card| card.id,
                    |card| ToastCard {
                        id: card.id,
                        text: card.text.as_str().into(),
                        kind: card.kind,
                        place: card.place,
                    },
                );
                if let Some(window) = shown.upgrade() {
                    let toasts = Toasts::get(&window);
                    let front = pile.iter().find(|card| card.place == 0);
                    toasts.set_text(
                        front
                            .map(|card| card.text.as_str().into())
                            .unwrap_or_default(),
                    );
                    toasts.set_kind(front.map(|card| card.kind).unwrap_or_default());
                    toasts.set_waiting(pile.iter().filter(|card| card.place > 0).count() as i32);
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
