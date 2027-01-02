//! The picker as it's really drawn, over made-up windows: nothing of this PC is ever in it. By hand, as it needs a screen.
use super::*;
use crate::{
    App, MarkMood, Place, RailRoom, Scene, Showing, Squares, Watching, made_up,
    pictures::Pictures,
    rooms::tests::press,
    streams::{Screen, Wanted, feed::tests::play},
};
use slint::winit_030::winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use xove_core::{
    now::Now,
    room::{Kind, Watch},
    sharing::Limits,
    view::Which,
};
use xove_share::{
    Share,
    testing::{pressed, window::TestWindow},
};

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

/// Some window: a bar at the top, and lines or shapes in one of a few colours.
fn some_window(number: u32, width: u32, height: u32) -> Image {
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

const HERE: [&str; 5] = ["BIA", "LEO", "RAFA", "DAVI", "GIL"];

/// The mouse rests on it.
fn points_at(window: &AppWindow, name: &str) {
    let one = super::tests::there(window, name).expect(name);
    let (at, size) = (one.absolute_position(), one.size());
    let position = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
    let moved = slint::platform::WindowEvent::PointerMoved { position };
    window.window().dispatch_event(moved);
}

/// The room now, with some of them watching what I share.
fn now(streams: &str) -> Now {
    let mut now = crate::room::tests::now(streams, &HERE);
    if let Some(room) = now.room.as_mut().filter(|room| !room.streams.is_empty()) {
        for (code, whose) in [("LEO", "HUGO"), ("DAVI", "HUGO"), ("RAFA", "BIA")] {
            room.watching.push(Watch {
                code: code.into(),
                sharer_code: whose.into(),
                kind: Kind::Screen,
            });
        }
    }
    now
}

/// My screen on the stage is the test's own small window, really captured.
async fn share_mine(window: &TestWindow, feeds: &Feeds) -> Share {
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
        .await
        .unwrap();
    feeds.mine_is(Which::new("HUGO", Kind::Screen));
    feeds.mine_shows(Kind::Screen, Some(window.source()));
    let (wants, takes) = (feeds.clone(), feeds.clone());
    share
        .mirror(
            move || wants.mine_wanted(Kind::Screen),
            move |picture| takes.mine_came(Kind::Screen, picture.unwrap()),
        )
        .unwrap();
    share
}

/// `XOVE_PICTURES` is a folder that exists, and `XOVE_PICTURES_ONLY` some of the names, with commas between them.
#[test]
#[ignore = "needs a screen, and a folder for the pictures"]
fn pictures_of_the_picker() {
    let only = crate::setting("XOVE_PICTURES_ONLY").unwrap_or_default();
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
    window.set_me("Hugo".into());
    window.set_my_initials(crate::person::initials("Hugo").into());
    window.set_may_invite(true);
    let work = tokio::runtime::Runtime::new().unwrap();
    let _inside = work.enter();
    let (api, _) = made_up::api(|_| made_up::Answer::no(404));
    let (core, _following) = xove_core::live::start(api.clone());
    let (wants, _wanted) = watch::channel(Wanted::default());
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let room = crate::room::connect(&window, work.handle(), &api, &core, &screen, wants);
    let drawn = screen.clone();
    xove_design::background_of!(&window).on_card(move |card| drawn.draw_on(card));
    let mine = TestWindow::open(480, 270);
    let share = work.block_on(share_mine(&mine, &feeds));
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
                2 => some_window(at as u32, 200, side.1),
                _ => some_window(at as u32, side.0, side.1),
            },
            icon: if letter == 'w' {
                icon(at as u32)
            } else {
                Image::default()
            },
        });
        ModelRc::new(VecModel::from_iter(rows))
    };
    sharing.set_sound_says("All but Discord".into());
    sharing.set_apps_go(crate::SoundApps::Some);
    let apps = |names: &[&str]| {
        let rows = names.iter().enumerate().map(|(at, name)| crate::SoundApp {
            id: at.to_string().into(),
            name: (*name).into(),
            // One that has no icon.
            icon: if at == 3 {
                Image::default()
            } else {
                icon(at as u32)
            },
            letter: name[..1].into(),
            plays: at < 2,
            goes: *name != "Discord",
        });
        ModelRc::new(VecModel::from_iter(rows))
    };
    let names = [
        "Elden Ring",
        "A window with a very long name that never fits in its card",
        "Firefox: patch notes",
        "Visual Studio Code",
        "Spotify",
        "File Explorer",
        "Discord",
    ];
    window.show().unwrap();
    let sample = include_bytes!("../streams/samples/two-colours.h264").to_vec();
    slint::spawn_local(async move {
        let _share = share;
        wait(500).await;
        play(&feeds, Which::new("BIA", Kind::Screen), true, [320, 180], sample);
        for (size, wide, tall) in [
            ("full-hd", 1920.0, 1080.0),
            ("smallest", 1280.0, 720.0),
            // A full HD screen at 200%, less its taskbar.
            ("scaled", 960.0, 492.0),
        ] {
            let scale = window.window().scale_factor();
            let pixels = |side: f32| (side * scale) as u32;
            window
                .window()
                .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
            for name in [
                "button",
                "windows",
                "few",
                "many",
                "screens",
                "quiet",
                "apps",
                "no-app",
                "nothing",
                "live",
                "beside",
                "folded",
                "covered",
                "change",
                "ended",
                "its-sound",
                "its-sound-off",
                "window-sound",
                "preview-on",
                "preview-off",
                "preview-menu",
                "preview-menu-off",
            ] {
                if !only.is_empty() && !only.split(',').any(|one| one == name) {
                    continue;
                }
                let sharing = Sharing::get(&window);
                let live = [
                    "live",
                    "beside",
                    "folded",
                    "covered",
                    "change",
                    "its-sound",
                    "its-sound-off",
                    "window-sound",
                    "preview-menu",
                    "preview-menu-off",
                ]
                .contains(&name);
                sharing.set_stand(if live {
                    SharingStand::Live
                } else {
                    SharingStand::None
                });
                let watching = Watching::get(&window);
                watching.invoke_set_folded(name == "folded");
                room.show(
                    &window,
                    &now(if live { "BIA screen,HUGO screen" } else { "" }),
                    &Pictures::default(),
                );
                if live {
                    let whose = if name == "beside" { "BIA" } else { "HUGO" };
                    watching.invoke_pick(format!("{whose} screen").into());
                }
                sharing.set_covered(name == "covered");
                sharing.set_looked(true);
                sharing.set_preview(!name.starts_with("preview") || !name.ends_with("off"));
                let screen = ["screens", "quiet", "apps", "no-app"].contains(&name);
                sharing.set_part(i32::from(screen));
                sharing.set_chosen(if screen { "s0" } else { "w0" }.into());
                sharing.set_has_sound(true);
                sharing.set_sound(!["quiet", "its-sound-off"].contains(&name));
                let many: Vec<_> = names.iter().cycle().copied().take(40).collect();
                let shown = match name {
                    "nothing" => &[][..],
                    "many" => &many[..],
                    "few" => &names[..3],
                    _ => &names[..],
                };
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
                let open = screen
                    || [
                        "windows",
                        "few",
                        "many",
                        "nothing",
                        "change",
                        "preview-on",
                        "preview-off",
                    ]
                    .contains(&name);
                if open {
                    if live {
                        press(&window, "Your share, menu");
                        wait(200).await;
                        press(&window, "Change source");
                    } else {
                        press(&window, "Share my screen");
                    }
                }
                sharing.set_ended(name == "ended");
                wait(700).await;
                if name.starts_with("preview-") {
                    if !open {
                        press(&window, "Your share, menu");
                        wait(300).await;
                    }
                    points_at(&window, "Home preview");
                    wait(900).await;
                }
                let its = name.contains("-sound");
                if its {
                    sharing.set_apps_looked(true);
                    sharing.set_apps(apps(&names));
                    sharing.set_apps_many(7);
                    sharing.set_sound_of_screen(name != "window-sound");
                    sharing.set_sound_page(sharing.get_sound_page() + 1);
                    wait(700).await;
                }
                if ["apps", "no-app"].contains(&name) {
                    press(&window, "All but Discord");
                    wait(100).await;
                    sharing.set_apps_looked(true);
                    sharing.set_apps(apps(if name == "apps" { &names } else { &[] }));
                    sharing.set_apps_many(if name == "apps" { 7 } else { 0 });
                    wait(700).await;
                }
                let picture = window.window().take_snapshot().unwrap();
                let file = folder.join(format!("share-{name}-{size}.png"));
                let (width, height) = (picture.width(), picture.height());
                image::save_buffer(file, picture.as_bytes(), width, height, image::ColorType::Rgba8).unwrap();
                if name.starts_with("preview-menu") {
                    press(&window, "Your share, menu");
                    wait(400).await;
                }
                if open || its || name == "ended" {
                    if name == "ended" {
                        press(&window, "Cancel");
                    } else {
                        press(&window, "Close");
                    }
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
