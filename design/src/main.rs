//! Opens the page with every piece. With `--pictures <folder>` it saves a picture of each view there and closes; a word
//! after that takes only the ones whose names start with it. With `--measure` it measures the background.
mod measure;

use slint::{ComponentHandle, Image, PhysicalSize, Rgb8Pixel, SharedPixelBuffer, Timer};
use std::{
    cell::RefCell, collections::VecDeque, error::Error, fs::File, path::PathBuf, rc::Rc, time::Duration,
};
use xove_design::{
    Page, ToastKind, ToastLine, background_of_page, codes_of_page, toasts_of_page, typing_of_page,
    waits_of_page,
};

/// A picture: its name, the view, and what's open over it (`Page.open-one`'s number).
const PICTURES: [(&str, i32, i32); 28] = [
    ("pieces", 0, NOTHING),
    ("states", 1, NOTHING),
    ("icons", 2, NOTHING),
    ("colours", 3, NOTHING),
    ("first", 5, NOTHING),
    ("first-person", 6, NOTHING),
    ("first-tall", 7, NOTHING),
    ("first-profile", 8, NOTHING),
    ("says-update", 9, 0),
    ("says-updating", 9, 1),
    ("says-done", 9, 2),
    ("says-asks", 9, 3),
    ("says-failed", 9, 4),
    ("says-installing", 9, 5),
    ("says-uninstalling", 9, 6),
    ("menu-message", 4, 0),
    ("menu-me", 4, 1),
    ("menu-person", 4, 2),
    ("menu-player", 4, 3),
    ("dialog-room", 4, 4),
    ("dialog-member", 4, 5),
    ("dialog-message", 4, 6),
    ("dialog-sign-out", 4, 7),
    ("toast", 4, NOTHING),
    ("toast-note", 4, NOTHING),
    ("toast-warning", 4, NOTHING),
    ("toast-bad", 4, NOTHING),
    ("toast-waiting", 4, NOTHING),
];
const NOTHING: i32 = -1;
/// For a view to be drawn after it's chosen.
const DRAWN: Duration = Duration::from_millis(1200);

fn main() -> Result<(), Box<dyn Error>> {
    // Read for what the page should do, never for a security decision.
    // nosemgrep: rust.lang.security.args.args
    let mut arguments = std::env::args().skip(1);
    let folder = match (arguments.next().as_deref(), arguments.next()) {
        (None, _) => None,
        (Some("--measure"), picture) => return measure::run(picture.map(PathBuf::from)),
        (Some("--pictures"), Some(folder)) => Some(PathBuf::from(folder)),
        _ => return Err("only `--pictures <folder> [name]` and `--measure` are known".into()),
    };
    let named = arguments.next().unwrap_or_default();
    let wanted: Vec<_> = PICTURES
        .into_iter()
        .filter(|(name, ..)| name.starts_with(&named))
        .collect();
    let page = Page::new()?;
    codes_of_page(&page);
    page.set_banner(example());
    let _background = background_of_page(&page);
    typing_of_page(&page);
    waits_of_page(&page);
    let toasts = toasts_of_page(&page);
    let said = toasts.clone();
    page.on_say(move |text, kind| match kind {
        ToastKind::Note => said.note(text),
        ToastKind::Good => said.good(text),
        ToastKind::Warning => said.warning(text),
        ToastKind::Bad => said.bad(text),
    });
    let Some(folder) = folder else {
        return Ok(page.run()?);
    };

    let failed: Rc<RefCell<Option<Box<dyn Error>>>> = Rc::default();
    let (first, errors) = (page.as_weak(), failed.clone());
    Timer::single_shot(DRAWN, move || take(first, folder, wanted.into(), errors, toasts));
    page.run()?;
    failed.take().map_or(Ok(()), Err)
}

/// The design's example of a banner: purple, then coral.
fn example() -> Image {
    const PURPLE: [f32; 3] = [138.0, 99.0, 217.0];
    const CORAL: [f32; 3] = [217.0, 111.0, 106.0];
    let mut picture = SharedPixelBuffer::<Rgb8Pixel>::new(680, 240);
    for (index, pixel) in picture.make_mut_slice().iter_mut().enumerate() {
        let place = ((index % 680) as f32 / 680.0 - 0.22) / 0.26;
        let part =
            |one: usize| (PURPLE[one] + (CORAL[one] - PURPLE[one]) * place.clamp(0.0, 1.0)).round() as u8;
        *pixel = Rgb8Pixel::new(part(0), part(1), part(2));
    }
    Image::from_rgb8(picture)
}

/// Each picture in turn, then it closes.
fn take(
    page: slint::Weak<Page>,
    folder: PathBuf,
    mut wanted: VecDeque<(&'static str, i32, i32)>,
    failed: Rc<RefCell<Option<Box<dyn Error>>>>,
    toasts: ToastLine,
) {
    let Some((name, view, open)) = wanted.pop_front() else {
        let _ = slint::quit_event_loop();
        return;
    };
    if let Some(page) = page.upgrade() {
        page.set_view(view);
        page.invoke_open_one(open);
        toasts.dismiss();
        match name {
            "toast" => toasts.good("Link copied"),
            "toast-note" => toasts.note("Rafa joined the room"),
            "toast-warning" => toasts.warning("Your mic is off."),
            "toast-bad" => toasts.bad("Couldn't save. Try again."),
            "toast-waiting" => {
                toasts.good("Saved");
                toasts.warning("Your mic is off.");
                toasts.bad("Couldn't save. Try again.");
            }
            _ => {}
        }
        // Only an open window knows its screen's scale, so it's here and not before.
        let scale = page.window().scale_factor();
        page.window().set_size(PhysicalSize::new(
            (1920.0 * scale) as u32,
            (1080.0 * scale) as u32,
        ));
    }
    Timer::single_shot(DRAWN, move || {
        let Some(shown) = page.upgrade() else { return };
        if let Err(error) = save(shown.window(), folder.join(format!("{name}.png"))) {
            *failed.borrow_mut() = Some(error);
            let _ = slint::quit_event_loop();
            return;
        }
        take(page, folder, wanted, failed, toasts);
    });
}

fn save(window: &slint::Window, path: PathBuf) -> Result<(), Box<dyn Error>> {
    let picture = window.take_snapshot()?;
    let mut file = png::Encoder::new(File::create(path)?, picture.width(), picture.height());
    file.set_color(png::ColorType::Rgba);
    file.set_depth(png::BitDepth::Eight);
    file.write_header()?.write_image_data(picture.as_bytes())?;
    Ok(())
}
