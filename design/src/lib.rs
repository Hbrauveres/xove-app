//! How Xovê looks. The pieces are in `ui/`, for any window to import from `ui/design.slint`; this is what the page
//! and the tests need to open them, and the line of toasts.
mod ambilight;
mod banner;
mod beside;
mod code;
mod scene;
mod toasts;
mod under;

pub use ambilight::{Grid, Picture, ambilight};
pub use banner::{Hsv, Kept, MOST, Palette, Random, Spot, colour, drawn, from_code, written};
pub use beside::{glow_around, tone_of};
pub use scene::{Background, Drawn, Look, Mood, Wanted, whole_banner};
pub use toasts::{Card, ToastLine, follow};
pub use under::{edge_under, glow_under};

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

/// What the code fields of a window of this crate do with their letters. The app does the same with its own.
macro_rules! codes_of {
    ($name:ident, $window:ty) => {
        pub fn $name(window: &$window) {
            use slint::{Global, ModelRc, SharedString};
            let codes = Codes::get(window);
            codes.on_letters(|boxes| {
                let letters = code::letters(&boxes).into_iter().map(SharedString::from);
                ModelRc::from(letters.collect::<Vec<_>>().as_slice())
            });
            codes.on_written(|boxes| code::written(&boxes).into());
            codes.on_edited(|old, new, caret| {
                let (boxes, caret) = code::edited(&old, &new, usize::try_from(caret).unwrap_or(0));
                CodeEdit {
                    code: code::code(&boxes).into(),
                    boxes: boxes.into(),
                    caret: caret as i32,
                }
            });
        }
    };
}

codes_of!(codes_of_page, Page);
codes_of!(codes_of_coded, Coded);

/// The light under a picture of a window of this crate. The app does the same with its own.
pub fn lights_of_roomed(window: &Roomed) {
    use slint::{Global, Image};
    let lights = UnderLight::get(window);
    lights.on_glow(|picture| {
        let picture = picture.to_rgba8_premultiplied();
        Image::from_rgba8_premultiplied(glow_under(picture.as_ref()))
    });
    lights.on_edge(|picture| {
        let picture = picture.to_rgba8_premultiplied();
        Image::from_rgba8_premultiplied(edge_under(picture.as_ref()))
    });
    lights.on_around(|picture| {
        let picture = picture.to_rgba8_premultiplied();
        Image::from_rgba8_premultiplied(glow_around(picture.as_ref()))
    });
    lights.on_tone(|picture| tone_of(picture.to_rgba8_premultiplied().as_ref()));
}

/// The background of the page with every piece.
pub fn background_of_page(window: &Page) -> Background {
    background_of!(window)
}

/// The background behind the window that only has it, to be measured.
pub fn background_of_behind(window: &Behind) -> Background {
    background_of!(window)
}
