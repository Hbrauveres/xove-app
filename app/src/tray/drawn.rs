//! The menu as it's really drawn, in each state. Its window is made and never seen: it only runs by hand.
use super::*;
use crate::{MicStand, TrayMenu};
use slint::winit_030::winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows};

fn in_the_room(menu: &TrayMenu, line: &str) {
    menu.set_about(TrayAbout::Room);
    menu.set_name("Sofá".into());
    menu.set_letters("So".into());
    menu.set_line(line.into());
}

fn is_as(menu: &TrayMenu, name: &str) {
    let voice = Voice::get(menu);
    voice.set_mic(MicStand::Off);
    menu.set_about(TrayAbout::Nothing);
    menu.set_screen(name.starts_with("live"));
    menu.set_camera(name == "live-two");
    let says = |title: &str, line: &str| {
        menu.set_name(title.into());
        menu.set_line(line.into());
    };
    match name {
        "room" | "keys" | "low" => in_the_room(menu, "Watching Leo"),
        "live" => in_the_room(menu, "Sharing your screen"),
        "live-two" => {
            in_the_room(menu, "Sharing screen and camera");
            voice.set_mic(MicStand::On);
            voice.set_silent(true);
        }
        "long" => {
            in_the_room(menu, "Watching Maximiliana Aparecida dos Santos");
            menu.set_name("The room with the longest name there is".into());
            voice.set_why_not("Only who's streaming can speak".into());
        }
        "notice" => {
            menu.set_about(TrayAbout::Notice);
            says("New role in Sofá", "You are now a moderator");
        }
        "update" => {
            menu.set_about(TrayAbout::Update);
            menu.set_sign(Image::from_rgba8(tray_icon(TraySign::Update, SIGN, false)));
            says("Update needed", "This version can’t be used");
        }
        "signed-out" => {
            menu.set_about(TrayAbout::SignedOut);
            says("Signed out", "Nothing new arrives");
        }
        _ => {}
    }
}

#[test]
#[ignore = "draws real windows, and never shows them"]
fn pictures_of_the_menu() {
    let folder = std::path::PathBuf::from(crate::setting("XOVE_PICTURES").unwrap());
    let mut events = EventLoop::with_user_event();
    events.with_any_thread(true);
    let card = xove_design::has_graphics_card();
    window::drawn_by(card)
        .with_winit_event_loop_builder(events)
        .select()
        .unwrap();
    slint::spawn_local(async move {
        for see_through in [true, false] {
            let menu = Menu::new(see_through).unwrap();
            assert!(menu.is_made().await);
            let screen = crate::frame::screens().into_iter().find(|screen| screen.main);
            for name in [
                "out",
                "room",
                "keys",
                "live",
                "live-two",
                "long",
                "notice",
                "update",
                "signed-out",
                "low",
            ] {
                is_as(&menu.window, name);
                let mut screen = screen.unwrap();
                if name == "low" {
                    screen.free.height = (300.0 * screen.scale) as i32;
                }
                menu.draws(
                    Rect {
                        x: 900,
                        y: 1040,
                        width: 24,
                        height: 32,
                    },
                    &screen,
                    name == "keys",
                );
                crate::made_up::pause().await;
                for _ in 0..6 {
                    crate::made_up::pause().await;
                }
                let picture = menu.window.window().take_snapshot().unwrap();
                let how = if see_through { "" } else { "-plain" };
                image::RgbaImage::from_raw(picture.width(), picture.height(), picture.as_bytes().to_vec())
                    .unwrap()
                    .save(folder.join(format!("menu-{name}{how}.png")))
                    .unwrap();
                // On its way out, as when something else is pressed.
                menu.window.set_on(false);
                let window = menu.window.window();
                crate::made_up::until("it's gone", || !window.is_visible()).await;
            }
        }
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}
