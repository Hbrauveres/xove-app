//! The picker as it's really drawn, over made-up windows: nothing of this PC is ever in it. By hand, as it needs a screen.
use super::*;
use crate::{
    BigStream, Moving, RailRoom, RoomPerson, RoomStand, Showing, TileAt, Watching, rooms::tests::press,
};
use slint::winit_030::winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows};
use slint::{Rgba8Pixel, SharedPixelBuffer, Timer};
use std::time::Duration;

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

/// Some window: a bar at the top, and lines or shapes in one of a few colours.
fn made_up(number: u32, width: u32, height: u32) -> Image {
    let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let base = [
        [38, 52, 74],
        [58, 40, 72],
        [32, 62, 58],
        [74, 50, 36],
        [44, 44, 52],
    ][number as usize % 5];
    for (at, point) in picture.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (at as u32 % width, at as u32 / width);
        let line = y > 40 && (y / 9) % 3 == 0 && x > 24 && x < 60 + (y * 37 + number * 91) % (width - 90);
        let more = if y < 20 {
            24
        } else if line {
            60
        } else {
            (x + y) * 30 / (width + height)
        };
        let [r, g, b] = base.map(|one| (one + more).min(255) as u8);
        *point = Rgba8Pixel { r, g, b, a: 255 };
    }
    Image::from_rgba8_premultiplied(picture)
}

fn icon(number: u32) -> Image {
    let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(32, 32);
    let colour = [
        [230, 90, 70],
        [90, 120, 240],
        [80, 190, 130],
        [240, 190, 70],
        [180, 110, 220],
    ][number as usize % 5];
    for (at, point) in picture.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((at % 32) as f32 - 15.5, (at / 32) as f32 - 15.5);
        if x.hypot(y) < 15.0 {
            *point = Rgba8Pixel {
                r: colour[0],
                g: colour[1],
                b: colour[2],
                a: 255,
            };
        }
    }
    Image::from_rgba8_premultiplied(picture)
}

/// The room's page as someone in it has it. Mine is the only stream when `live`.
fn in_the_room(window: &AppWindow) {
    let watching = Watching::get(window);
    watching.set_stand(RoomStand::Inside);
    watching.set_me(RoomPerson {
        code: "ME".into(),
        name: "Hugo".into(),
        initials: "HU".into(),
        ..Default::default()
    });
    watching.on_tile(|_, _, width, height, _| TileAt {
        x: 0.0,
        y: 0.0,
        width,
        height,
    });
}

fn my_screen(window: &AppWindow, live: bool) {
    let watching = Watching::get(window);
    let mine = BigStream {
        id: "ME screen".into(),
        code: "ME".into(),
        name: "Hugo".into(),
        initials: "HU".into(),
        live_for: "12:40".into(),
        ..Default::default()
    };
    watching.set_any(live);
    watching.set_count(i32::from(live));
    watching.set_big(ModelRc::new(VecModel::from_iter(live.then_some(mine))));
    watching.set_big_moving(ModelRc::new(VecModel::from_iter(live.then(Moving::default))));
}

/// `XOVE_PICTURES` is a folder that exists.
#[test]
#[ignore = "needs a screen, and a folder for the pictures"]
fn pictures_of_the_picker() {
    let folder = PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
    let mut events = EventLoop::with_user_event();
    events.with_any_thread(true);
    crate::window::drawn_by(xove_design::has_graphics_card())
        .with_winit_event_loop_builder(events)
        .select()
        .unwrap();
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.set_open_room(RailRoom {
        code: "SOFA".into(),
        name: "Sofá".into(),
        letters: "So".into(),
        ..Default::default()
    });
    window.set_open("SOFA".into());
    in_the_room(&window);
    let sharing = Sharing::get(&window);
    sharing.set_can(true);
    sharing.set_rate(1);
    let list = |names: &[&str], letter: char, side: (u32, u32)| {
        let rows = names.iter().enumerate().map(|(at, name)| Shareable {
            id: format!("{letter}{at}").into(),
            name: (*name).into(),
            // One that gives no picture, and one of another shape.
            picture: match at {
                4 => Image::default(),
                2 => made_up(at as u32, 200, side.1),
                _ => made_up(at as u32, side.0, side.1),
            },
            icon: if letter == 'w' {
                icon(at as u32)
            } else {
                Image::default()
            },
        });
        ModelRc::new(VecModel::from_iter(rows))
    };
    let names = [
        "Elden Ring",
        "Discord",
        "Firefox: patch notes",
        "Visual Studio Code",
        "Spotify",
        "File Explorer",
        "A window with a very long name that never fits in its card",
    ];
    window.show().unwrap();
    slint::spawn_local(async move {
        for (size, wide, tall) in [("full-hd", 1920.0, 1080.0), ("smallest", 1280.0, 720.0)] {
            let scale = window.window().scale_factor();
            let pixels = |side: f32| (side * scale) as u32;
            window
                .window()
                .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
            for name in ["button", "windows", "screens", "nothing", "live", "change"] {
                let sharing = Sharing::get(&window);
                let live = ["live", "change"].contains(&name);
                sharing.set_stand(if live {
                    SharingStand::Live
                } else {
                    SharingStand::None
                });
                my_screen(&window, live);
                sharing.set_looked(true);
                sharing.set_part(i32::from(name == "screens"));
                sharing.set_chosen(if name == "screens" { "s0" } else { "w0" }.into());
                let shown = if name == "nothing" { &[][..] } else { &names[..] };
                if name == "nothing" {
                    sharing.set_chosen(Default::default());
                }
                sharing.set_windows(list(shown, 'w', (480, 270)));
                sharing.set_screens(list(
                    &["Screen 1, 2560 × 1440", "Screen 2, 1920 × 1080"],
                    's',
                    (768, 432),
                ));
                wait(500).await;
                let open = !["button", "live"].contains(&name);
                if open {
                    press(&window, if live { "Change window" } else { "Share my screen" });
                }
                wait(700).await;
                let picture = window.window().take_snapshot().unwrap();
                let file = folder.join(format!("share-{name}-{size}.png"));
                let (width, height) = (picture.width(), picture.height());
                image::save_buffer(file, picture.as_bytes(), width, height, image::ColorType::Rgba8).unwrap();
                if open {
                    press(&window, "Cancel");
                    wait(400).await;
                }
            }
        }
        window.hide().unwrap();
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop().unwrap();
}
