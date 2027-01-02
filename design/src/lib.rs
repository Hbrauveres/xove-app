//! How Xovê looks. The pieces are in `ui/`, for any window to import from `ui/design.slint`; this is what the page
//! and the tests need to open them, and the line of toasts.
mod ambilight;
mod banner;
mod beside;
pub mod code;
mod home;
mod lines;
pub mod name;
mod said;
mod scene;
mod toasts;
mod tray;
mod typing;
mod waits;

pub use ambilight::{Grid, Picture, ambilight};
pub use banner::{Hsv, Kept, MOST, Palette, Random, Spot, colour, drawn, from_code, written};
pub use beside::{fitted, glow_around, tone_of, tones_of};
pub use home::{
    FACES, HOME_STREAMS, MOVED, Part, Plan, Seen, Spot as RoomSpot, Taken, Turns, WENT_LIVE, plan,
    without_colour,
};
pub use lines::{LEAVING, Lines, WAITING};
pub use said::said_picture;
pub use scene::{
    Along, Arrivals, Arriving, Background, Drawn, Goes, LIGHT_REACH, Lights, Lit, Look, Mood, Nothing,
    PageDrawn, PageWanted, SeenStream, StreamPlace, Wanted, banner_across, banner_squares, grid_around,
    has_graphics_card, whole_banner,
};
pub use scene::{LOST_FOR, lost};
pub use scene::{
    bar::Counts,
    built::{Act, MIDDLE as BUILT_MIDDLE},
    faces::Face,
};
pub use toasts::{Card, ToastLine, follow};
pub use tray::{TraySign, app_button, live_button, tray_icon};
pub use typing::{Press as KeyPress, Strikes};
pub use waits::{Mark, WaitDrawn, Waited, Waiting};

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
codes_of!(codes_of_kit, Kit);

/// The light under a picture of a window of this crate. The app does the same with its own.
pub fn lights_of_roomed(window: &Roomed) {
    use slint::{Global, Image};
    let lights = UnderLight::get(window);
    lights.on_without_colour(|picture| {
        let grey = picture.to_rgba8_premultiplied().as_ref().map(without_colour);
        grey.map(Image::from_rgba8_premultiplied).unwrap_or_default()
    });
    lights.on_fitted(|picture, points, corner| {
        let small = picture
            .to_rgba8_premultiplied()
            .map(|picture| fitted(&picture, points as usize, corner as usize));
        small.map(Image::from_rgba8_premultiplied).unwrap_or_default()
    });
    lights.on_around(|picture| {
        let picture = picture.to_rgba8_premultiplied();
        Image::from_rgba8_premultiplied(glow_around(picture.as_ref()))
    });
    lights.on_tone(|picture| tone_of(picture.to_rgba8_premultiplied().as_ref()));
}

/// How a window of this crate cuts names. The app does the same with its own.
pub fn names_of_roomed(window: &Roomed) {
    use slint::Global;
    Names::get(window).on_first(|text, many| name::first(&text, many).into());
}

/// Where a window's rooms go on Home, as its own types say it. `$turn` is a new number when they moved.
#[macro_export]
macro_rules! home_plan {
    ($rooms:expr, $turn:expr) => {{
        let plan = $crate::plan($rooms.iter().map(|room| (room.people.max(0) as u32, room.live)));
        let spots: Vec<_> = plan
            .spots
            .iter()
            .map(|spot| HomeSpot {
                part: match spot.part {
                    $crate::Part::Live => HomePart::Live,
                    $crate::Part::Around => HomePart::Around,
                    $crate::Part::Offline => HomePart::Offline,
                },
                row: spot.row as i32,
                column: spot.column as i32,
                columns: spot.columns as i32,
                order: spot.order as i32,
            })
            .collect();
        HomePlan {
            spots: slint::ModelRc::new(slint::VecModel::from(spots)),
            live: plan.live as i32,
            around: plan.around as i32,
            offline: plan.offline as i32,
            tall: plan.tall,
            turn: $turn,
        }
    }};
}

/// The strips of "someone is typing" on the page.
pub fn typing_of_page(window: &Page) {
    typing_lights!(window, Strikes::default());
}

/// The background of the page with every piece.
pub fn background_of_page(window: &Page) -> Background {
    background_of!(window)
}

/// The background behind the window that only has it, to be measured.
pub fn background_of_behind(window: &Behind) -> Background {
    background_of!(window)
}

/// The logos that say something, and the wait, of the page with every piece.
pub fn waits_of_page(window: &Page) {
    waits_of!(window);
}
