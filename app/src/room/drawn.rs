//! The room as it's really drawn, with made-up people and videos from a folder. It needs a screen, so it only runs by
//! hand. The window stays under every other one.
use super::{
    tests::{now, place},
    *,
};
use crate::{
    App, HomePart, HomePlan, HomeSpot, MarkMood, Place, Showing, Squares, ToastKind, Toasts,
    card::tests as cards,
    made_up,
    rooms::tests::press,
    streams::{
        Feeds,
        feed::tests::{coloured, play, unknown},
    },
};
use slint::{
    platform::WindowEvent,
    winit_030::winit::{platform::windows::EventLoopBuilderExtWindows, window::WindowLevel},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

const LONG_TITLE: &str = "A window with a very long name that never fits in its card";

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

#[test]
#[ignore = "needs a screen, and folders for the pictures and the videos"]
fn pictures_of_the_room() {
    let folder = PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
    // Those of who speaks need none.
    let videos = crate::setting("XOVE_VIDEOS").map(PathBuf::from);
    let only = crate::setting("XOVE_ONLY").unwrap_or_default();
    let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
    events.with_any_thread(true);
    crate::window::drawn_by(xove_design::has_graphics_card())
        .with_winit_event_loop_builder(events)
        .with_winit_window_attributes_hook(|window| {
            window
                .with_active(false)
                .with_window_level(WindowLevel::AlwaysOnBottom)
        })
        .select()
        .unwrap();
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.set_me("Hugo".into());
    window.set_my_initials(crate::person::initials("Hugo").into());
    window.set_in_use(true);
    window.set_seated(true);
    window.set_may_invite(true);
    window.set_may_settings(true);
    let named = |code: &str, name: &str, letters: &str| crate::RailRoom {
        code: code.into(),
        name: name.into(),
        letters: letters.into(),
        people: 6,
        live: code == "SOFA",
        ..Default::default()
    };
    let rooms = vec![
        named("SOFA", "Sofá", "So"),
        named("FRI", "Friday games", "Fr"),
        named("MOV", "Movies", "Mo"),
    ];
    window.set_open_room(rooms[0].clone());
    window.set_rooms(ModelRc::new(VecModel::from(rooms)));
    window.set_open("SOFA".into());
    window.set_in_room("SOFA".into());
    crate::Sharing::get(&window).set_can(true);
    crate::rooms::lights(&window);
    crate::rooms::names(&window);
    crate::rooms::drawn::activity(&window);
    let work = tokio::runtime::Runtime::new().unwrap();
    let look = Arc::new(Mutex::new(String::new()));
    let told = look.clone();
    let (api, _) = made_up::api(move |what| {
        if what.ends_with("/outside") {
            return made_up::Answer::ok(told.lock().unwrap().as_str());
        }
        if what == "GET /api/rooms/SOFA/members" {
            return made_up::Answer::ok(cards::members(&["LEO"]));
        }
        let person = what.strip_prefix("GET /api/people/").and_then(cards::profile_of);
        person.map_or_else(|| made_up::Answer::no(404), made_up::Answer::ok)
    });
    let (core, _following) = live(&api);
    let (wants, _wanted) = watch::channel(Wanted::default());
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let inside = connect(&window, work.handle(), &api, &core, &screen, wants);
    inside.shows_who_speaks(&feeds);
    let mut known = now("", &[]);
    known.rooms[0].role = xove_core::rooms::Role::Owner;
    let (_news, heard) = watch::channel(known);
    crate::card::connect(
        &window,
        work.handle(),
        &api,
        heard,
        &crate::signing::toasts(&window),
    );
    let background = xove_design::background_of!(&window);
    let drawn = screen.clone();
    let steps = screen.clone();
    background.before(move || steps.step());
    background.on_card(move |card| drawn.draw_on(card));
    let made: Rc<RefCell<Vec<(Instant, Duration)>>> = Rc::default();
    let told = made.clone();
    background.on_frame(move |took| told.borrow_mut().push((Instant::now(), took)));
    window.show().unwrap();
    let mut answers = inside.answers().unwrap();
    let screens = Rc::new(RefCell::new(Vec::new()));
    slint::spawn_local(async move {
        wait(500).await;
        for (at, which) in [
            "BIA screen",
            "LEO camera",
            "RAFA screen",
            "GIL screen",
            "BIA camera",
            "NINA screen",
            "DAVI camera",
            "ANA screen",
            "CAIO screen",
            "LIA screen",
            "THEO camera",
        ]
        .iter()
        .enumerate()
        {
            // With no videos, a small one of colours.
            let Some(videos) = &videos else {
                coloured(&feeds, &super::which(which).unwrap());
                continue;
            };
            // There are six videos: from the seventh on, each plays another one's.
            let video = [1, 2, 3, 4, 5, 6, 5, 3, 4, 1, 2][at];
            let whole = std::fs::read(videos.join(format!("{video}.h264"))).unwrap();
            let size = if at == 5 { [720, 1280] } else { [1920, 1080] };
            play(&feeds, super::which(which).unwrap(), true, size, whole);
        }
        let few = ["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
        let all = [
            "BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI", "ANA", "CAIO", "LIA", "THEO",
        ];
        // Ten live, and as many of them as a picture has.
        let ten = "BIA screen,LEO camera,RAFA screen,GIL screen,DAVI camera,ANA screen,CAIO screen,LIA screen,THEO camera,NINA screen";
        let first = |count: usize| ten.split(',').take(count).collect::<Vec<_>>().join(",");
        let mut version = 0;
        for (size, wide, tall) in [("full-hd", 1920.0, 1080.0), ("smallest", 1280.0, 720.0)] {
            let scale = window.window().scale_factor();
            let pixels = |side: f32| (side * scale) as u32;
            window
                .window()
                .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
            for name in [
                // Not for the picture: how evenly it goes away and back.
                "leaves-900",
                "comes-1200",
                // The room's bar, everywhere it goes.
                "bar-one",
                "bar-alone",
                "bar-many-1",
                "bar-many-2",
                "bar-many-3",
                "bar-more",
                "bar-mics",
                "glide-120",
                "glide-240",
                "glide-400",
                "bar-folded",
                "bar-folded-menu",
                "bar-home",
                "bar-home-long",
                "bar-home-rooms",
                "bar-home-end",
                "bar-home-toast",
                "bar-home-name",
                "bar-home-menu",
                "bar-other",
                "bar-settings",
                "bar-settings-end",
                "one",
                "stage",
                "awake",
                "corner",
                "corner-free",
                "corner-away",
                "folded",
                "folded-me",
                "share-off",
                "voice",
                "voice-off",
                "voice-unavailable",
                "voice-menu",
                "voice-folded",
                "picker",
                "picker-chosen",
                "picker-change",
                "picker-title",
                "picker-sharp",
                "picker-loading",
                "many",
                "two",
                "back",
                "pile",
                "mixed",
                "over",
                "start-450",
                "start-900",
                "end-150",
                "end-300",
                "grow-150",
                "add-150",
                "add-300",
                "alone-150",
                "alone-300",
                "lift",
                "empty",
                "empty-folded",
                "loading",
                "row",
                "ends-five",
                "ends-six",
                "ends-seven",
                "ends-ten",
                "ends-near",
                "ends-middle",
                "ends-last",
                "ends-two",
                "ends-small",
                "ends-next",
                "ends-drop",
                "ends-narrow",
                "ends-out",
                "watch-few",
                "watch-many",
                "watch-list",
                "watch-scrolls",
                "slide-60",
                "slide-120",
                "slide-200",
                "shut-60",
                "shut-120",
                "more-120",
                "cant-show",
                "settings",
                "person",
                "filled",
                "filled-many",
                "sound",
                "me",
                "tall",
                "tall-150",
                "tall-300",
                "back-150",
                "small",
                "small-sound",
                "settings-many",
                "face-150",
                "face-300",
                "small-menu",
                "mine",
                "mine-mark",
                "mine-next",
                "mine-all",
                "mine-back",
                "narrow",
                "out",
                "out-one",
                "out-folded",
                "out-empty",
                "full",
                "waiting",
                "offered",
                "arrive-150",
                "arrive-400",
                "arrive-600",
                "arrive-800",
                "swap-120",
                "swap-220",
                "opens-250",
                "lost",
                "lost-many",
                "filled-lost",
                "sharing",
                "asks-failed",
                "asks-earlier",
                "card",
                "card-names",
                "card-member",
                "card-hint",
                "card-roles",
                "card-bare",
                "card-menu",
                "pip",
                "pip-near",
                "pip-crowd",
                "pip-crowd-next",
                "pip-crowd-least",
                "pip-crowd-most",
                "pip-crowd-under",
                "pip-mine",
                "pip-tall",
                "pip-least",
                "pip-most",
                "pip-lost",
                "pip-loading",
                "pip-settings",
                "leaves-60",
                "leaves-120",
                "leaves-200",
                "leaves-400",
                "invites-200",
                "comes-1",
                "invites-1",
                "comes-60",
                "comes-130",
                "comes-200",
                "comes-300",
                "comes-390",
                "comes-480",
                "comes-800",
                "turns-120",
                "turns-220",
                "gone-150",
                "gone-300",
                "away-button",
                "away",
                "away-exit",
                "away-hint",
                "away-other",
                "away-crowd",
                "away-mine",
                "away-screen",
                "over-280-rest",
                "over-280-on",
                "over-280-menu",
                "over-432-rest",
                "over-432-on",
                "over-432-menu",
                "over-700-rest",
                "over-700-on",
                "over-700-menu",
                "over-432-camera",
                "over-700-camera",
                "over-280-live",
                "over-432-share",
                "goes-60",
                "goes-150",
                "goes-250",
                "goes-500",
                "exits-60",
                "exits-150",
                "exits-250",
                "exits-400",
                "exits-900",
            ] {
                // That one covers the whole screen, and shows only when it's asked for.
                if !((only.is_empty() && !name.starts_with("filled"))
                    || only.split(',').any(|one| one == name))
                {
                    continue;
                }
                // Half a screen.
                let people: &[&str] = if ["ends", "slide", "shut", "more", "watch", "pip-crowd", "away-crowd"]
                    .iter()
                    .any(|one| name.starts_with(one))
                {
                    &all
                } else {
                    &few
                };
                let across = if ["pile", "narrow", "ends-narrow"].contains(&name) {
                    wide / 2.0
                } else {
                    wide
                };
                window
                    .window()
                    .set_size(slint::PhysicalSize::new(pixels(across), pixels(tall)));
                let watching = Watching::get(&window);
                // Over the other programs, on a made-up screen that's this window: nothing of it is on the real one.
                let away = ["away", "goes", "exits", "over-"].iter().any(|one| name.starts_with(one));
                let goes_along = ["pip", "leaves", "comes", "invites", "turns", "gone"]
                    .iter()
                    .any(|one| name.starts_with(one));
                let some = match name {
                    "ends-five" => first(5),
                    "ends-six" | "more-120" => first(6),
                    "ends-seven" => first(7),
                    _ if name.starts_with("pip-crowd") || name == "away-crowd" => first(10) + ",BIA camera",
                    "ends-two" => first(10) + ",RAFA camera,BIA camera",
                    _ => first(10),
                };
                let streams = match name {
                    _ if people.len() == all.len() => some.as_str(),
                    "one" | "bar-alone" | "bar-home" | "bar-home-name" | "bar-home-menu" | "bar-home-long" | "bar-home-rooms" | "bar-home-end" => "BIA screen",
                    "bar-many-1" => "BIA screen,LEO camera,RAFA screen",
                    "bar-many-2" | "bar-one" | "bar-more" | "bar-mics" | "bar-folded" | "bar-folded-menu" => {
                        "BIA screen,LEO camera,RAFA screen,GIL screen"
                    }
                    "bar-many-3" => "BIA screen,LEO camera,RAFA screen,GIL screen,DAVI camera",
                    "bar-home-toast" => "BIA screen,LEO camera,RAFA screen,GIL screen",
                    _ if name.starts_with("bar") || name.starts_with("glide") => "",
                    "pip-mine" | "away-mine" | "away-screen" => "HUGO screen,LEO camera",
                    "over-432-camera" | "over-700-camera" => "BIA screen,LEO camera,BIA camera,RAFA screen",
                    _ if name.starts_with("over-") => "BIA screen,LEO camera,RAFA screen",
                    _ if away => "BIA screen,LEO camera,BIA camera,RAFA screen",
                    "pip-tall" => "NINA screen,LEO camera",
                    "pip-loading" => "DAVI screen,LEO camera",
                    _ if goes_along => "BIA screen,LEO camera,BIA camera,RAFA screen",
                    "face-150" | "face-300" | "corner" | "corner-free" | "corner-away" | "small-sound" => {
                        "BIA screen,LEO camera,BIA camera"
                    }
                    "many" | "back" => "BIA screen,LEO camera,RAFA screen,GIL screen,BIA camera,NINA screen",
                    "mixed" | "tall" | "tall-150" | "tall-300" => "BIA screen,NINA screen",
                    "empty" | "empty-folded" | "out-empty" => "",
                    _ if name.starts_with("voice") => "",
                    "out-one" => "BIA screen",
                    "loading" => "DAVI screen,LEO camera",
                    "row" => "BIA screen,LEO camera,RAFA screen,GIL screen,NINA screen,DAVI camera",
                    "cant-show" => "GIL camera,LEO camera",
                    "mine" | "mine-mark" | "mine-next" | "mine-all" | "mine-back" => {
                        "BIA screen,LEO camera,RAFA screen,GIL screen,NINA screen"
                    }
                    _ => "BIA screen,LEO camera,RAFA screen",
                };
                let mut now = now(streams, people);
                if name.starts_with("bar") {
                    now.rooms[0].voice = Voices::Everyone;
                }
                let bia = Which::new("BIA", Kind::Screen);
                if let Some(room) = now.room.as_mut().filter(|room| !room.streams.is_empty()) {
                    let some: &[&str] = match name {
                        "watch-few" => &["LEO"],
                        "watch-many" | "watch-list" => &all[1..9],
                        "watch-scrolls" => &all[1..],
                        _ => &["LEO", "RAFA", "GIL", "DAVI"],
                    };
                    for code in some.iter().copied() {
                        room.watching.push(xove_core::room::Watch {
                            code: code.into(),
                            sharer_code: bia.code.clone(),
                            kind: bia.kind,
                        });
                    }
                }
                if name.starts_with("voice") {
                    now.rooms[0].voice = Voices::Everyone;
                }
                let speaking = if name == "voice" || name == "voice-folded" {
                    &["LEO", "HUGO"][..]
                } else {
                    &[]
                };
                let voice = Voice::get(&window);
                voice.set_mic(if speaking.is_empty() {
                    crate::MicStand::Off
                } else {
                    crate::MicStand::On
                });
                voice.set_why_not(if name == "voice-unavailable" { "This room has no voice" } else { "" }.into());
                voice.set_silent(name == "voice-off");
                feeds.speak(speaking.iter().map(|code| (*code).to_owned()).collect());
                let whole = now.clone();
                let from_outside = ["out", "full", "arrive"].iter().any(|one| name.starts_with(one))
                    || name == "ends-out"
                    || ["waiting", "offered"].contains(&name);
                if from_outside {
                    *look.lock().unwrap() = from_there(now.room.as_ref().unwrap(), videos.as_ref().expect("XOVE_VIDEOS"), name);
                    version += 1;
                    now.rooms[0].version = version;
                    now.room = None;
                    now.at = Some("SOFA".into());
                    now.seat = match name {
                        "waiting" => Seat::Waiting { place: 3 },
                        "offered" => Seat::Offered { seconds: 58 },
                        _ => Seat::Out,
                    };
                    if now.seat == Seat::Out {
                        (now.wants, now.at) = (None, None);
                    }
                }
                window.set_offline(if name.contains("lost") {
                    "Connection lost. Trying again".into()
                } else {
                    "".into()
                });
                let asks = name.starts_with("asks");
                window.set_open(if asks { "" } else { "SOFA" }.into());
                window.set_home_asks_failed(asks);
                crate::Sharing::get(&window).set_stand(if ["sharing", "picker-change"].contains(&name) {
                    crate::SharingStand::Live
                } else {
                    crate::SharingStand::None
                });
                if name == "cant-show" {
                    unknown(&feeds, &Which::new("GIL", Kind::Camera));
                }
                watching.set_filled(false);
                watching.invoke_show_many(false);
                // Nobody was chosen by the picture before.
                for code in all {
                    watching.invoke_forget(format!("{code} screen").into());
                    watching.invoke_forget(format!("{code} camera").into());
                }
                watching.invoke_set_folded(name.contains("folded"));
                let sharing = crate::Sharing::get(&window);
                sharing.set_can(name != "share-off");
                sharing.set_looked(name != "picker-loading");
                let titles = [LONG_TITLE, "Elden Ring", "Spotify"];
                let known = if name == "picker-loading" { 0 } else { 3 };
                sharing.set_windows(ModelRc::new(VecModel::from_iter(
                    titles.into_iter().take(known).map(|title| crate::Shareable {
                        id: title.into(),
                        name: title.into(),
                        ..Default::default()
                    }),
                )));
                watching.invoke_pick("BIA screen".into());
                inside.show(&window, &now, &Pictures::default());
                if from_outside {
                    inside.answered(answers.recv().await.unwrap());
                    inside.show(&window, &now, &Pictures::default());
                }
                watching.invoke_fold_corner(name == "corner-away");
                if name == "corner-free" {
                    watching.invoke_set_corner(0.3, 0.7, 0.38);
                } else {
                    watching.invoke_set_corner(1.0, 0.0, 0.24);
                }
                if name == "voice-menu" {
                    let row = |name: &str, on| crate::Entry {
                        kind: crate::EntryKind::Option,
                        id: name.into(),
                        text: name.into(),
                        on,
                        ..Default::default()
                    };
                    let rows = vec![row("Microphone (HyperX QuadCast S)", true), row("Headset (Bluetooth)", false)];
                    voice.set_microphones(ModelRc::new(VecModel::from(rows)));
                    voice.set_listed(voice.get_listed() + 1);
                }
                match name {
                    "many" | "back" | "pile" | "mixed" | "over" | "start-450" | "start-900" | "end-150"
                    | "end-300" => {
                        watching.invoke_show_many(true);
                    }
                    "ends-drop" => watching.invoke_add("THEO camera".into()),
                    "two" | "lift" | "back-150" | "alone-150" | "alone-300" => {
                        watching.invoke_add("LEO camera".into())
                    }
                    "mine" | "mine-mark" | "mine-next" | "mine-all" => {
                        watching.invoke_add("RAFA screen".into());
                        watching.invoke_add("NINA screen".into());
                        watching.invoke_show_many(name == "mine-all");
                        if name == "mine-all" {
                            watching.invoke_undo();
                        }
                    }
                    _ if name.starts_with("bar-many") => watching.invoke_add("LEO camera".into()),
                    "bar-folded" | "bar-folded-menu" => watching.invoke_set_folded(true),
                    "mine-back" => watching.invoke_add("NINA screen".into()),
                    "tall" => watching.invoke_pick("NINA screen".into()),
                    "filled" | "filled-lost" => watching.set_filled(true),
                    "lost-many" => watching.invoke_show_many(true),
                    "small-sound" => watching.invoke_set_sound("LEO camera".into(), false),
                    "settings-many" => watching.invoke_show_many(true),
                    "filled-many" => {
                        watching.invoke_show_many(true);
                        watching.set_filled(true);
                    }
                    _ => {}
                }
                let middle = slint::LogicalPosition::new(wide * 0.6, tall * 0.4);
                window.window().dispatch_event(
                    if [
                        "awake",
                        "bar-one",
                        "bar-alone",
                        "bar-more",
                        "bar-mics",
                        "corner",
                        "corner-away",
                        "filled",
                        "filled-many",
                        "row",
                        "sound",
                    ]
                    .contains(&name)
                    {
                        WindowEvent::PointerMoved { position: middle }
                    } else {
                        WindowEvent::PointerExited
                    },
                );
                wait(900).await;
                if goes_along {
                    let pip = crate::Pip::get(&window);
                    pip.set_size(match name {
                        "pip-least" | "pip-crowd-least" => 100.0,
                        "pip-most" | "pip-crowd-most" => 900.0,
                        _ => 360.0,
                    });
                    pip.set_across(0.993);
                    pip.set_down(if name == "pip-crowd-under" { 0.0 } else { 0.983 });
                    let from = crate::Pressed::get(&window);
                    from.set_x(30.0);
                    from.set_y(90.0);
                    crate::room::say_video(
                        &window,
                        Some("SOFA"),
                        &if name == "pip-lost" {
                            xove_core::status::Video::NotReached(String::new())
                        } else {
                            xove_core::status::Video::NotInRoom
                        },
                    );
                    match name {
                        _ if name.starts_with("leaves") => {}
                        _ if name.starts_with("invites") => RoomSettings::get(&window).set_page(SettingsPage::Invites),
                        "pip-settings" => RoomSettings::get(&window).set_page(SettingsPage::General),
                        _ => crate::rooms::go_home(&window),
                    }
                    if !name.starts_with("leaves") {
                        wait(1200).await;
                    }
                    if name.starts_with("pip-") {
                        let TileAt { x, y, width, height } = window.get_pip_at();
                        let position = slint::LogicalPosition::new(x + width * 0.4, y + height * 0.6);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                        wait(300).await;
                        if name == "pip-crowd-next" {
                            press(&window, "6 more streams");
                            wait(600).await;
                            let [x, y, across, down] = place(&window, "3 more streams");
                            let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                            let shown = window.window();
                            shown.dispatch_event(WindowEvent::PointerMoved { position });
                            wait(1200).await;
                        }
                    }
                }
                if away {
                    let (corner, size) = (crate::over::corner_of(window.window()), window.window().size());
                    let whole = crate::place::Rect {
                        x: corner[0] as i32,
                        y: corner[1] as i32,
                        width: size.width as i32,
                        height: size.height as i32,
                    };
                    *screens.borrow_mut() = vec![crate::place::Screen {
                        whole,
                        free: whole,
                        scale: f64::from(window.window().scale_factor()),
                        main: true,
                    }];
                    if inside.its_window().is_none() {
                        inside.may_go_over(crate::over::Desk::Made(screens.clone()));
                        wait(300).await;
                        let over = inside.its_window().unwrap();
                        let under = over.window.window().winit_window().await.unwrap();
                        assert_eq!(under.is_visible(), Some(false));
                    }
                    let pip = crate::Pip::get(&window);
                    let across = name.strip_prefix("over-").and_then(|rest| rest[..3].parse::<f32>().ok());
                    pip.set_size(across.map_or(360.0, |across| across / 1.2));
                    pip.set_across(0.993);
                    pip.set_down(0.983);
                    watching.invoke_show_many(false);
                    crate::Sharing::get(&window).set_is_screen(name == "away-screen");
                    // The streams come whole first.
                    wait(900).await;
                    if !name.starts_with("goes") && name != "away-button" {
                        pip.invoke_go_out();
                        inside.its_window().unwrap().window.window().take_snapshot().unwrap();
                        wait(900).await;
                    }
                }
                let point = |over: Option<&crate::OverWindow>, what: &str| {
                    let piece = match over {
                        Some(over) => i_slint_backend_testing::ElementHandle::find_by_accessible_label(over, what).next(),
                        None => i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, what).next(),
                    }
                    .expect(what);
                    let (at, size) = (piece.absolute_position(), piece.size());
                    let position =
                        slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
                    let shown = over.map_or(window.window(), |over| over.window());
                    shown.dispatch_event(WindowEvent::PointerMoved { position });
                };
                let notch = |by: f32| {
                    let [x, y, ..] = place(&window, "Streams");
                    let [_, _, across, down] = place(&window, "Streams");
                    let position = slint::LogicalPosition::new(x + across / 2.0, y + down * 0.6);
                    let (delta_x, delta_y) = (0.0, -60.0 * by);
                    let shown = window.window();
                    shown.dispatch_event(WindowEvent::PointerScrolled {
                        position,
                        delta_x,
                        delta_y,
                    });
                };
                // Back to the first ones, from wherever the picture before left the row.
                if people.len() == all.len() && !goes_along {
                    (0..6).for_each(|_| notch(-1.0));
                    if ["ends-middle", "ends-small", "shut-60", "shut-120"].contains(&name) {
                        notch(1.0);
                    }
                    if name == "ends-last" {
                        (0..6).for_each(|_| notch(1.0));
                    }
                    wait(600).await;
                }
                let paint = || {
                    if videos.is_some() || !name.starts_with("bar") {
                        return;
                    }
                    for one in streams.split(',').filter(|one| !one.is_empty()) {
                        coloured(&feeds, &super::which(one).unwrap());
                    }
                };
                paint();
                let elsewhere = ["bar-home", "bar-settings", "bar-other"].iter().any(|one| name.starts_with(one));
                if elsewhere {
                    let mut mine = window.get_open_room();
                    if name == "bar-home-long" {
                        mine.name = "Friday games and movies with everyone".into();
                    }
                    window.set_mine(mine.clone());
                    window.set_mine_may_invite(true);
                    window.set_mine_may_settings(true);
                    if name.starts_with("bar-home") {
                        let mut rooms = vec![mine];
                        let count = if ["bar-home", "bar-home-long", "bar-home-name", "bar-home-menu"].contains(&name) { 5 } else { 14 };
                        rooms.extend((1..count).map(|at| crate::RailRoom {
                            code: format!("ROOM{at}").into(),
                            name: format!("Room {at}").into(),
                            letters: "Ro".into(),
                            people: if at < 4 { 2 } else { 0 },
                            ..Default::default()
                        }));
                        window.set_home_plan(xove_design::home_plan!(rooms, window.get_home_plan().turn + 1));
                        window.set_rooms(ModelRc::new(VecModel::from(rooms)));
                        crate::rooms::go_home(&window);
                    } else if name == "bar-other" {
                        // Nobody there shares.
                        let person = |code: &str| serde_json::json!({ "code": code, "name": code, "picture": null, "since": "2026-12-29T01:00:00Z" });
                        *look.lock().unwrap() = serde_json::json!({
                            "total": 20, "taken": 2, "waiting": 0, "people": [person("Theo"), person("Lia")], "streams": [],
                        })
                        .to_string();
                        let mut there = now.clone();
                        there.rooms.push(crate::rooms::tests::room("ROOM1"));
                        there.at = Some("ROOM1".into());
                        window.set_open_room(crate::RailRoom {
                            code: "ROOM1".into(),
                            name: "Movies".into(),
                            letters: "Mo".into(),
                            people: 2,
                            ..Default::default()
                        });
                        window.set_open("ROOM1".into());
                        inside.show(&window, &there, &Pictures::default());
                        inside.answered(answers.recv().await.unwrap());
                        inside.show(&window, &there, &Pictures::default());
                    } else {
                        RoomSettings::get(&window).set_page(SettingsPage::General);
                        RoomSettings::get(&window).set_name("Sofá da sala".into());
                        RoomSettings::get(&window).set_saved_name("Sofá".into());
                    }
                    wait(1200).await;
                    paint();
                    if name.ends_with("-end") {
                        window.window().dispatch_event(WindowEvent::PointerScrolled {
                            position: slint::LogicalPosition::new(wide * 0.5, tall * 0.5),
                            delta_x: 0.0,
                            delta_y: -9000.0,
                        });
                    }
                    if name == "bar-home-toast" {
                        Toasts::get(&window).set_cards(ModelRc::new(VecModel::from(vec![crate::ToastCard {
                            id: 1,
                            text: "Your share didn't start".into(),
                            kind: ToastKind::Bad,
                            place: 0,
                        }])));
                        let TileAt { x, y, width, height } = window.get_pip_at();
                        let position = slint::LogicalPosition::new(x + width * 0.4, y + height * 0.6);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    wait(900).await;
                }
                match name {
                    "bar-more" | "bar-home-menu" => press(&window, "Options"),
                    "bar-home-name" => {
                        let [x, y, across, down] = place(&window, "Back to Sofá");
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "bar-mics" => {
                        let row = |name: &str, on| crate::Entry {
                            kind: crate::EntryKind::Option,
                            id: name.into(),
                            text: name.into(),
                            on,
                            ..Default::default()
                        };
                        let rows = vec![row("Microphone (HyperX QuadCast S)", true), row("Headset (Bluetooth)", false)];
                        voice.set_microphones(ModelRc::new(VecModel::from(rows)));
                        press(&window, "Choose the microphone");
                        voice.set_listed(voice.get_listed() + 1);
                    }
                    "bar-folded-menu" => press(&window, "Share a screen or a camera"),
                    "ends-near" | "ends-next" | "ends-small" => {
                        let what = match name {
                            "ends-near" => "4 more streams",
                            "ends-next" => "Multiview",
                            _ => "Watch Gil's screen",
                        };
                        let [x, y, across, down] = place(&window, what);
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "watch-few" | "watch-many" | "watch-list" | "watch-scrolls" => {
                        let faces = i_slint_backend_testing::ElementQuery::from_root(&window)
                            .match_inherits("Watchers")
                            .find_first()
                            .unwrap();
                        let (there, size) = (faces.absolute_position(), faces.size());
                        // Beside them, or on them.
                        let across = match name {
                            "watch-list" => 0.7,
                            "watch-scrolls" => 0.5,
                            _ => 4.0,
                        };
                        let position = slint::LogicalPosition::new(
                            there.x + size.width * across,
                            there.y + size.height / 2.0,
                        );
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "settings" | "settings-many" => press(&window, "Stream settings"),
                    "corner" => {
                        let [x, y, across, down] = place(&window, "Bia's camera, over the stage");
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "mine-mark" | "mine-next" | "mine-all" => {
                        let [x, y, across, down] = place(
                            &window,
                            match name {
                                "mine-mark" => "Take Rafa's screen out of multiview",
                                "mine-next" => "Multiview",
                                _ => "Show all streams",
                            },
                        );
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "away-button" => {
                        point(None, "Bia's screen");
                        wait(300).await;
                        point(None, "Picture in picture");
                        wait(900).await;
                    }
                    "away-exit" => point(None, "Exit picture in picture"),
                    "away-hint" | "away-other" | "away-crowd" | "away-mine" | "away-screen" => {
                        let over = inside.its_window().unwrap();
                        if name == "away-other" {
                            window.invoke_elsewhere(true);
                            wait(400).await;
                        }
                        let [x, y, across, down] = over.at();
                        let position = slint::LogicalPosition::new(x + across * 0.4, y + down * 0.6);
                        let shown = over.window.window();
                        shown.dispatch_event(WindowEvent::PointerMoved { position });
                        wait(500).await;
                        if name == "away-hint" {
                            point(Some(&over.window), "Exit picture in picture");
                            wait(900).await;
                        }
                    }
                    name if name.starts_with("over-") => {
                        window.invoke_elsewhere(true);
                        wait(400).await;
                        let over = inside.its_window().unwrap();
                        crate::Sharing::get(&over.window).set_can(true);
                        over.window.set_may_invite(true);
                        crate::Voice::get(&over.window).set_mic(crate::MicStand::On);
                        crate::Voice::get(&over.window).set_used("USB Audio".into());
                        let camera = crate::MyCamera::get(&over.window);
                        camera.set_used("Door camera".into());
                        camera.set_stand(if name.ends_with("live") {
                            crate::SharingStand::Live
                        } else {
                            crate::SharingStand::None
                        });
                        let shown = over.window.window();
                        shown.dispatch_event(WindowEvent::PointerExited);
                        if !name.ends_with("rest") {
                            let [x, y, across, down] = over.at();
                            let position = slint::LogicalPosition::new(x + across * 0.4, y + down * 0.4);
                            shown.dispatch_event(WindowEvent::PointerMoved { position });
                        }
                        wait(600).await;
                        let opens = match name {
                            _ if name.ends_with("menu") || name.ends_with("live") => Some("Options"),
                            "over-432-share" => Some("Share a screen or a camera"),
                            _ => None,
                        };
                        if let Some(opens) = opens {
                            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&over.window, opens)
                                .next()
                                .unwrap()
                                .invoke_accessible_default_action();
                            wait(600).await;
                        }
                    }
                    "person" => press(&window, "Davi"),
                    "me" => press(&window, "Hugo, your menu"),
                    name if name.starts_with("card") => {
                        let (who, then) = match name {
                            "card" => ("Leo, live", None),
                            "card-names" => ("Leo, live", Some("Leo's previous names")),
                            "card-hint" => ("Leo, live", Some("YouTube: Leo on track")),
                            "card-member" => ("Davi", None),
                            "card-roles" => ("Davi", Some("Add role to Davi")),
                            "card-bare" => ("Nina", None),
                            _ => ("Leo, live", Some("")),
                        };
                        let middle = |what: &str| {
                            let [x, y, across, down] = place(&window, what);
                            slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0)
                        };
                        // Those above them may be on their way still.
                        wait(700).await;
                        let position = middle(who);
                        crate::Cards::get(&window).invoke_close();
                        let shown = window.window();
                        shown.dispatch_event(WindowEvent::PointerMoved { position });
                        if then == Some("") {
                            let button = slint::platform::PointerEventButton::Right;
                            shown.dispatch_event(WindowEvent::PointerPressed { position, button });
                            shown.dispatch_event(WindowEvent::PointerReleased { position, button });
                        } else {
                            wait(1200).await;
                        }
                        println!(
                            "{name}: {:?} at {position:?}",
                            crate::Cards::get(&window).get_open()
                        );
                        if let Some(what) = then.filter(|what| !what.is_empty()) {
                            let position = middle(what);
                            shown.dispatch_event(WindowEvent::PointerMoved { position });
                            wait(200).await;
                            if !what.contains(": ") {
                                press(&window, what);
                            }
                        }
                    }
                    "sharing" => press(&window, "Your share, menu"),
                    "folded-me" | "out-folded" | "share-off" | "picker" | "picker-chosen"
                    | "picker-change" | "picker-title" | "picker-sharp" | "picker-loading" => {
                        if name.starts_with("picker") {
                            crate::Sharing::get(&window).invoke_choose();
                            if ["picker-chosen", "picker-change"].contains(&name) {
                                crate::Sharing::get(&window).set_chosen("Elden Ring".into());
                            } else {
                                crate::Sharing::get(&window).set_chosen("".into());
                            }
                            wait(900).await;
                        }
                        let what = match name {
                            "folded-me" => "Hugo, your menu",
                            "out-folded" => "Davi",
                            "share-off" => "Share my screen",
                            "picker-chosen" | "picker-change" => "Spotify",
                            "picker-title" => LONG_TITLE,
                            "picker-sharp" => "Sharp",
                            // Nothing is chosen, so it's off.
                            _ => "Share",
                        };
                        let [x, y, across, down] = place(&window, what);
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "sound" | "small" | "small-sound" | "small-menu" => {
                        // Its buttons are only there once the mouse is on it.
                        if name == "small-sound" {
                            let [x, y, across, down] = place(&window, "Watch Leo's camera");
                            let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                            window
                                .window()
                                .dispatch_event(WindowEvent::PointerMoved { position });
                            wait(300).await;
                        }
                        let what = match name {
                            "sound" => "Mute Bia",
                            "small-sound" => "Turn Leo's sound on",
                            _ => "Watch Leo's camera",
                        };
                        let [x, y, across, down] = place(&window, what);
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                        if name == "small-menu" {
                            let button = slint::platform::PointerEventButton::Right;
                            window
                                .window()
                                .dispatch_event(WindowEvent::PointerPressed { position, button });
                            window
                                .window()
                                .dispatch_event(WindowEvent::PointerReleased { position, button });
                        }
                    }
                    // On its way back to the row, not let go yet.
                    "back" | "lift" | "over" | "mine-back" | "ends-drop" => {
                        let what = if name == "ends-drop" {
                            "Theo's camera"
                        } else if name == "mine-back" {
                            "Nina's screen"
                        } else {
                            "Leo's camera"
                        };
                        let [x, y, across, down] = place(&window, what);
                        let mut position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        let button = slint::platform::PointerEventButton::Left;
                        let window = window.window();
                        window.dispatch_event(WindowEvent::PointerMoved { position });
                        window.dispatch_event(WindowEvent::PointerPressed { position, button });
                        let way = if name == "over" {
                            position.x -= across;
                            [position.y + 10.0, position.y + 20.0]
                        } else {
                            [tall * 0.75, tall - 90.0]
                        };
                        for to in way.into_iter().take(if name == "lift" { 1 } else { 2 }) {
                            position.y = to;
                            window.dispatch_event(WindowEvent::PointerMoved { position });
                        }
                    }
                    _ => {}
                }
                made.borrow_mut().clear();
                // Partway: so long after I join, or one is pressed, or the first one starts.
                if let Some((what, after)) = name.split_once('-')
                    && let Ok(after) = after.parse()
                {
                    match what {
                        "glide" => {
                            let more = self::now("BIA screen,LEO camera,RAFA screen", people);
                            inside.show(&window, &more, &Pictures::default());
                        }
                        "leaves" => crate::rooms::go_home(&window),
                        "goes" => crate::Pip::get(&window).invoke_go_out(),
                        "exits" => press(&window, "Exit picture in picture"),
                        "comes" => {
                            crate::rooms::open(&window, "SOFA", &now);
                        }
                        "invites" => RoomSettings::get(&window).set_page(SettingsPage::None),
                        "turns" => press(&window, "Swap with the camera"),
                        "gone" => inside.show(&window, &self::now("", people), &Pictures::default()),
                        "slide" => press(&window, "4 more streams"),
                        "shut" => notch(-1.0),
                        "more" => {
                            let more = self::now(&first(7), people);
                            inside.show(&window, &more, &Pictures::default());
                        }
                        "arrive" => inside.show(&window, &whole, &Pictures::default()),
                        "add" => watching.invoke_add("LEO camera".into()),
                        "alone" => press(&window, "Watch Rafa's screen"),
                        "back" => watching.invoke_take_out("LEO camera".into()),
                        "tall" => watching.invoke_pick("NINA screen".into()),
                        "face" => watching.invoke_pick("BIA camera".into()),
                        "grow" => watching.invoke_show_many(true),
                        "start" => {
                            let more = self::now("BIA screen,LEO camera,RAFA screen,GIL screen", people);
                            inside.show(&window, &more, &Pictures::default());
                        }
                        "end" => {
                            let fewer = self::now("BIA screen,RAFA screen", people);
                            inside.show(&window, &fewer, &Pictures::default());
                        }
                        "swap" => watching.invoke_pick("RAFA screen".into()),
                        _ => {
                            let nobody = self::now("", people);
                            inside.show(&window, &nobody, &Pictures::default());
                            wait(900).await;
                            inside.show(&window, &whole, &Pictures::default());
                        }
                    }
                    if let Some(over) = inside.its_window().filter(|over| away && over.is_shown()) {
                        // Nobody draws it but this: what fades in begins with its first picture.
                        over.window.window().take_snapshot().unwrap();
                    }
                    wait(after).await;
                } else {
                    wait(700).await;
                }
                if name == "voice-unavailable" {
                    // Why it can't be used shows under the mouse.
                    let [x, y, wide, tall] = place(&window, "Turn on microphone");
                    let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
                    window.window().dispatch_event(WindowEvent::PointerMoved { position });
                    wait(1200).await;
                }
                crate::rooms::drawn::say(&format!("{name} {size}"), &made.borrow());
                let picture = window.window().take_snapshot().unwrap();
                let mut picture =
                    image::RgbaImage::from_raw(picture.width(), picture.height(), picture.as_bytes().to_vec())
                        .unwrap();
                if away && let Some(over) = inside.its_window().filter(|over| over.is_shown()) {
                    let small = over.window.window().take_snapshot().unwrap();
                    // See-through: what's drawn has its part of the light in it already.
                    for (under, over) in picture.pixels_mut().zip(small.as_slice()) {
                        let rest = 255 - u32::from(over.a);
                        for (under, over) in under.0.iter_mut().zip([over.r, over.g, over.b]) {
                            *under = (u32::from(over) + u32::from(*under) * rest / 255).min(255) as u8;
                        }
                    }
                }
                picture
                    .save(folder.join(format!("room-{name}-{size}.png")))
                    .unwrap();
                if name.starts_with("picker") {
                    press(&window, "Close");
                }
                if away {
                    if let Some(over) = inside.its_window() {
                        over.window.window().dispatch_event(WindowEvent::PointerExited);
                    }
                    window.invoke_elsewhere(false);
                    crate::Pip::get(&window).invoke_exit();
                    crate::Sharing::get(&window).set_is_screen(false);
                    wait(900).await;
                }
                if name == "bar-other" {
                    window.set_open_room(window.get_mine());
                }
                RoomSettings::get(&window).set_page(SettingsPage::None);
                Toasts::get(&window).set_cards(ModelRc::default());
                if ["back", "lift", "over", "ends-drop"].contains(&name) {
                    window.window().dispatch_event(WindowEvent::PointerReleased {
                        position: slint::LogicalPosition::new(0.0, 0.0),
                        button: slint::platform::PointerEventButton::Left,
                    });
                }
                crate::Floating::get(&window)
                    .set_close_menu(crate::Floating::get(&window).get_close_menu() + 1);
                wait(300).await;
            }
        }
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}

fn live(api: &Api) -> (Core, impl Future<Output = ()> + use<>) {
    xove_core::live::start(api.clone())
}

/// What the API would tell of this room from outside, with the covers in the folder of the videos.
fn from_there(room: &xove_core::room::Room, videos: &std::path::Path, name: &str) -> String {
    let covers = room.streams.iter().enumerate().map(|(at, stream)| {
        let cover = std::fs::read_to_string(videos.join(format!("{}.cover.txt", at + 1))).ok();
        serde_json::json!({
            "kind": stream.kind.word(), "code": stream.code, "name": stream.name, "picture": null,
            "since": stream.since.to_string(), "cover": cover,
        })
    });
    let people = room.here.iter().filter(|person| person.code != "HUGO");
    let people: Vec<_> = people
        .map(|person| {
            serde_json::json!({
                "code": person.code, "name": person.name, "picture": null, "since": person.since.to_string(),
            })
        })
        .collect();
    let full = ["full", "waiting"].contains(&name);
    serde_json::json!({
        "total": 20, "taken": if full { 20 } else { people.len() }, "waiting": if full { 2 } else { 0 },
        "people": people, "streams": covers.collect::<Vec<_>>(),
    })
    .to_string()
}
