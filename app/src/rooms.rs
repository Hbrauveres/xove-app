//! The bar on the left and the page beside it: my rooms and who I am, with their pictures.
use crate::{
    AppWindow, NewRoom, RailRoom, SettingsPage, UnderLight,
    person::{initials, tag},
    photo::FACE,
    pictures::{Pictures, ROOM},
    rows::arrange,
};
use slint::{ComponentHandle, Global, Image, Model, ModelRc, VecModel, Weak};
use std::rc::Rc;
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    live::Core,
    now::{Link, Now, Opening, Seat},
    rooms::{Action, MyRoom, Role, in_order},
    status,
};
use xove_design::Picture;

/// Fills the bar and Home, and goes where they're pressed.
pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let model = Rc::new(VecModel::default());
    window.set_rooms(ModelRc::from(model.clone()));
    lights(window);
    let (asks, news, shown) = (core.clone(), core.now(), window.as_weak());
    window.on_choose_room(move |code| {
        let Some(window) = shown.upgrade() else {
            return;
        };
        let now = news.borrow().clone();
        // Choosing the one I'm in only shows its page.
        if open(&window, &code, &now) && now.wants.as_deref() != Some(code.as_str()) {
            asks.enter(code.into());
        }
    });
    let asks = core.clone();
    window.on_accept(move || asks.accept());
    let asks = core.clone();
    window.on_go_out(move || asks.go_out());
    let following = follow(core.now(), window.as_weak(), model, work.clone(), api.clone());
    slint::spawn_local(following).expect("the window's thread is this one");
}

/// The light on the card of the room I'm in.
fn lights(window: &AppWindow) {
    let lights = UnderLight::get(window);
    let from = |picture: Image, draw: fn(Option<&Picture>) -> Picture| {
        let picture = picture.to_rgba8_premultiplied();
        Image::from_rgba8_premultiplied(draw(picture.as_ref()))
    };
    lights.on_glow(move |picture| from(picture, xove_design::glow_under));
    lights.on_edge(move |picture| from(picture, xove_design::edge_under));
}

async fn follow(
    mut news: watch::Receiver<Now>,
    window: Weak<AppWindow>,
    model: Rc<VecModel<RailRoom>>,
    work: Handle,
    api: Api,
) {
    let (tell, mut read) = mpsc::unbounded_channel();
    let mut pictures = Pictures::default();
    let mut link = Link::Connecting;
    let mut setting_up = false;
    loop {
        let now = news.borrow_and_update().clone();
        if now.link == Link::Live && link != Link::Live {
            pictures.try_again();
        }
        link = now.link;
        let mine = now.me.as_ref().and_then(|me| me.picture.as_ref());
        let mine = mine.map(|path| (path, FACE[0]));
        let shown = now.rooms.iter().filter_map(|room| room.picture.as_ref());
        let shown = shown.map(|path| (path, ROOM));
        pictures.read(shown.chain(mine), &work, &api, &tell);
        let Some(window) = window.upgrade() else {
            return;
        };
        show(&window, &model, &now, &pictures);
        if let Some(room) = first_room(&mut setting_up, &now) {
            window.invoke_go(room.code.as_str().into(), SettingsPage::None);
        }
        drop(window);
        tokio::select! {
            changed = news.changed() => if changed.is_err() { return },
            Some(one) = read.recv() => pictures.came(one),
        }
    }
}

/// Shows the page of one of my rooms. False when it isn't mine any more.
pub fn open(window: &AppWindow, code: &str, now: &Now) -> bool {
    let room = window.get_rooms().iter().find(|room| room.code == code);
    let mine = room.is_some();
    if let Some(room) = room {
        window.set_open_room(room);
        window.set_open(code.into());
        show_place(window, now);
    }
    mine
}

/// Someone new, right after their profile, with a room already: it's the one their invite was for.
fn first_room<'a>(setting_up: &mut bool, now: &'a Now) -> Option<&'a MyRoom> {
    match now.opening() {
        Opening::SetUp => {
            *setting_up = true;
            None
        }
        // It waits for the connection, or going in would be lost.
        Opening::Done if *setting_up && now.link == Link::Live => {
            *setting_up = false;
            now.rooms.first()
        }
        Opening::Done => None,
        _ => {
            *setting_up = false;
            None
        }
    }
}

/// A room I just came into. What the window shows can still be behind the news: only what it lists can be opened.
pub fn open_once_listed(window: &AppWindow, room: &str) {
    if window.get_rooms().iter().any(|listed| listed.code == room) {
        window.invoke_go(room.into(), SettingsPage::None);
    } else {
        NewRoom::get(window).set_made(room.into());
    }
}

pub fn show(window: &AppWindow, model: &VecModel<RailRoom>, now: &Now, pictures: &Pictures) {
    let rows = in_order(&now.rooms)
        .into_iter()
        .map(|room| row(room, pictures))
        .collect();
    arrange(model, rows, |room| &room.code);
    window.set_rooms_of_mine(now.rooms.iter().filter(|room| room.role == Role::Owner).count() as i32);
    let page = window.get_open();
    if may(window) != allowed(&page, now) {
        // What's open about it is for who I was there.
        window.invoke_close_settings();
    }
    match model.iter().find(|room| room.code == page) {
        Some(room) => window.set_open_room(room),
        // It's gone, or I am.
        None => window.set_open("".into()),
    }
    let mine = now.wants.as_ref().map_or("", String::as_str);
    window.set_in_room(mine.into());
    window.set_seated(now.seat == Seat::In);
    show_place(window, now);
    // The one I just made, now that it's here.
    let made = NewRoom::get(window).get_made();
    if model.iter().any(|room| room.code == made) {
        NewRoom::get(window).set_made("".into());
        window.invoke_go(made, SettingsPage::None);
    }
    if let Some(me) = &now.me {
        window.set_me(me.name.as_str().into());
        window.set_my_initials(initials(&me.name).into());
        window.set_my_code(tag(&me.code).into());
        window.set_my_picture(pictures.get(me.picture.as_ref()));
        window.set_admin(me.admin);
    }
}

/// To invite, to change its settings, and to leave: what my role in a room allows. Nothing in one that isn't mine.
fn allowed(room: &str, now: &Now) -> [bool; 3] {
    let role = now
        .rooms
        .iter()
        .find(|mine| mine.code == room)
        .map(|mine| mine.role);
    [Action::Invite, Action::Settings, Action::Leave].map(|action| role.is_some_and(|role| role.may(action)))
}

fn may(window: &AppWindow) -> [bool; 3] {
    [
        window.get_may_invite(),
        window.get_may_settings(),
        window.get_may_leave(),
    ]
}

/// What the open page says of its room and of my place in it.
fn show_place(window: &AppWindow, now: &Now) {
    let page = window.get_open();
    let [invite, settings, leave] = allowed(&page, now);
    window.set_may_invite(invite);
    window.set_may_settings(settings);
    window.set_may_leave(leave);
    // Where I stand is said only on the page of the room it's about.
    window
        .set_can_accept(now.at.as_deref() == Some(page.as_str()) && matches!(now.seat, Seat::Offered { .. }));
    let about = now.at.as_deref() == Some(page.as_str()) || now.at.is_none();
    let unknown = Now {
        me: now.me.clone(),
        link: now.link,
        ..Now::default()
    };
    let here = if about { now } else { &unknown };
    window.set_seat(status::seat_line(here).into());
    window.set_people(status::people_line(here).into());
    window.set_streams(status::streams_line(here).into());
    let line = status::link_line(now.link);
    window.set_api_status(line.into());
    window.set_offline(if now.link == Link::Live {
        "".into()
    } else {
        line.into()
    });
}

fn row(room: &MyRoom, pictures: &Pictures) -> RailRoom {
    RailRoom {
        code: room.code.as_str().into(),
        name: room.name.as_str().into(),
        letters: room.letters().into(),
        picture: pictures.get(room.picture.as_ref()),
        favorite: room.favorite,
        mine: room.role == Role::Owner,
        live: room.live,
        people: room.people as i32,
        asking: room.asking,
        asks: room.asks as i32,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{Member, RoomSettings, Showing};
    use i_slint_backend_testing::{
        ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference,
    };
    use std::time::Duration;

    pub fn room(code: &str) -> MyRoom {
        MyRoom {
            code: code.into(),
            name: code.into(),
            picture: None,
            role: Role::Member,
            favorite: false,
            asking: false,
            people: 0,
            live: false,
            asks: 0,
        }
    }

    fn codes(model: &VecModel<RailRoom>) -> Vec<String> {
        model.iter().map(|room| room.code.into()).collect()
    }

    pub fn window() -> AppWindow {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(MotionPreference::Reduced);
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.show().unwrap();
        window
    }

    #[test]
    fn someone_new_goes_to_the_room_of_their_invite_after_their_profile() {
        let at = |set_up, link| Now {
            link,
            me: serde_json::from_value(serde_json::json!({
                "code": "HUGO", "name": "Hugo", "picture": null, "status": "MEMBER", "setUp": set_up,
            }))
            .unwrap(),
            loaded: true,
            rooms: vec![room("SOFA")],
            ..Now::default()
        };
        let opens = |steps: &[(bool, Link)]| {
            let mut setting_up = false;
            let mut opened = vec![];
            for (set_up, link) in steps {
                let now = at(*set_up, *link);
                opened.extend(first_room(&mut setting_up, &now).map(|room| room.code.clone()));
            }
            opened
        };
        assert_eq!(
            opens(&[(true, Link::Live), (false, Link::Live), (false, Link::Live)]),
            ["SOFA"]
        );
        let cut = [(true, Link::Live), (false, Link::Cut), (false, Link::Live)];
        assert_eq!(opens(&cut), ["SOFA"], "it waits for the connection");
        assert!(opens(&[(false, Link::Live)]).is_empty(), "not new here");
    }

    #[test]
    fn the_list_follows_what_changes_in_the_bars_order() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: ["ONE", "TWO", "THREE"].map(room).into(),
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        assert_eq!(codes(&model), ["ONE", "TWO", "THREE"]);
        now.rooms[1].role = Role::Owner;
        now.rooms[2].favorite = true;
        now.rooms[0].live = true;
        show(&window, &model, &now, &none);
        assert_eq!(codes(&model), ["THREE", "TWO", "ONE"]);
        assert!(model.iter().any(|room| room.code == "ONE" && room.live));
        now.rooms.remove(1);
        show(&window, &model, &now, &none);
        assert_eq!(codes(&model), ["THREE", "ONE"]);
    }

    #[test]
    fn a_room_that_is_gone_takes_its_page_with_it() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![room("ONE")],
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        assert!(open(&window, "ONE", &now) && !open(&window, "NOT MINE", &now));
        assert_eq!(
            (window.get_open(), window.get_open_room().name),
            ("ONE".into(), "ONE".into())
        );
        now.rooms[0].name = "Uno".into();
        show(&window, &model, &now, &none);
        assert_eq!(
            window.get_open_room().name,
            "Uno",
            "the title bar follows its name"
        );
        now.rooms.clear();
        show(&window, &model, &now, &none);
        assert_eq!(window.get_open(), "");
    }

    #[test]
    fn the_rooms_menu_offers_what_my_role_allows() {
        for (role, there, not) in [
            (
                Role::Owner,
                vec!["Invite people", "Room settings", "Add to favorites"],
                vec!["Leave room…"],
            ),
            (
                Role::Moderator,
                vec![
                    "Invite people",
                    "Room settings",
                    "Add to favorites",
                    "Leave room…",
                ],
                vec![],
            ),
            (
                Role::Member,
                vec!["Add to favorites", "Leave room…"],
                vec!["Invite people", "Room settings"],
            ),
        ] {
            let role_name = role.name();
            std::thread::spawn(move || {
                let window = window();
                window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
                let model = Rc::new(VecModel::default());
                window.set_rooms(ModelRc::from(model.clone()));
                let now = Now {
                    rooms: vec![MyRoom { role, ..room("ONE") }],
                    ..Now::default()
                };
                show(&window, &model, &now, &Pictures::default());
                open(&window, "ONE", &now);
                let settle = || (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
                settle();
                press(&window, "ONE, room menu");
                settle();
                let says = |name: &str| {
                    ElementHandle::find_by_accessible_label(&window, name)
                        .next()
                        .is_some()
                };
                for name in there {
                    assert!(says(name), "{role_name}: {name}");
                }
                for name in not {
                    assert!(!says(name), "{role_name}: {name}");
                }
            })
            .join()
            .unwrap();
        }
    }

    #[test]
    fn making_a_room_keeps_its_dialog_until_the_answer() {
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        let new = NewRoom::get(&window);
        let asked = Rc::new(std::cell::Cell::new(0));
        let count = asked.clone();
        new.on_create(move || count.set(count.get() + 1));
        let settle = || (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
        let escape = || {
            let text = slint::platform::Key::Escape.into();
            window
                .window()
                .dispatch_event(slint::platform::WindowEvent::KeyPressed { text });
            settle();
        };
        const OPEN: &str = "You are its owner. Only the people you invite can enter.";
        let there = || {
            ElementHandle::find_by_accessible_label(&window, OPEN)
                .next()
                .is_some()
        };
        window.invoke_ask_for_room();
        settle();
        assert!(there());
        press(&window, "Create");
        assert_eq!(asked.get(), 0, "it has no name yet");
        new.set_name("Movies".into());
        settle();
        press(&window, "Create");
        new.set_busy(true);
        settle();
        press(&window, "Create");
        escape();
        assert!(there(), "it waits for the answer");
        assert_eq!(asked.get(), 1);
        new.set_busy(false);
        window.invoke_close_create();
        settle();
        assert!(!there());
        window.invoke_ask_for_room();
        settle();
        assert_eq!(new.get_name(), "", "nothing of the last one");
        escape();
        assert!(!there());
    }

    #[test]
    fn coming_back_to_a_room_shows_what_happened_meanwhile() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![room("ONE")],
            wants: Some("ONE".into()),
            at: Some("ONE".into()),
            seat: Seat::Waiting { place: 1 },
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        now.seat = Seat::Offered { seconds: 60 };
        show(&window, &model, &now, &none);
        assert!(!window.get_can_accept(), "Home has no such button");
        assert!(!window.get_seated(), "a seat that's offered isn't mine yet");
        open(&window, "ONE", &now);
        assert!(window.get_can_accept());
        assert_eq!(window.get_seat(), status::seat_line(&now));
        now.seat = Seat::In;
        show(&window, &model, &now, &none);
        assert!(window.get_seated());
    }

    fn press(window: &AppWindow, name: &str) {
        let mut found = ElementHandle::find_by_accessible_label(window, name);
        found.next().expect(name).invoke_accessible_default_action();
    }

    /// Home and a room's page, as they're really drawn. `XOVE_PICTURES` is a folder that exists.
    #[test]
    #[ignore = "needs a graphics card and a screen, and a folder for the pictures"]
    fn pictures_of_rooms() {
        use slint::{
            Image, platform::WindowEvent, winit_030::winit::platform::windows::EventLoopBuilderExtWindows,
        };
        let folder = std::path::PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
        let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
        events.with_any_thread(true);
        slint::BackendSelector::new()
            .require_d3d()
            .with_winit_event_loop_builder(events)
            .select()
            .unwrap();
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.set_me("Hugo".into());
        window.set_my_initials("HU".into());
        window.set_my_code("#CZ7ZYB3S".into());
        window.set_admin(true);
        window.set_seated(true);
        lights(&window);
        let painted = |code: &str| {
            let picture = xove_design::drawn(&xove_design::from_code(code)).unwrap();
            Image::from_rgba8_premultiplied(xove_design::whole_banner(&picture).unwrap())
        };
        let named = |name: &str, letters: &str, favorite, mine, live, people| RailRoom {
            code: name.into(),
            name: name.into(),
            letters: letters.into(),
            favorite,
            mine,
            live,
            people,
            ..Default::default()
        };
        let mut rooms = vec![
            named("Sofá", "So", true, true, true, 6),
            named("Friday games", "Fr", true, false, false, 2),
            named("Movies", "Mo", false, true, false, 0),
            named("Racing", "Ra", false, false, true, 3),
            named("Design", "De", false, false, false, 1),
        ];
        rooms[0].picture = painted("CZ7ZYB3S");
        rooms[3].picture = painted("RACING01");
        window.show().unwrap();
        let shown = window.as_weak();
        slint::spawn_local(async move {
            const NAMES: [&str; 26] = [
                "none",
                "home",
                "letters",
                "room",
                "many",
                "between",
                "end",
                "hint",
                "menu",
                "title",
                "create",
                "general",
                "changed",
                "members",
                "delete",
                "hand-over",
                "invite",
                "invites",
                "invites-moderator",
                "add",
                "enter",
                "gate-invite",
                "gate-door",
                "gate-wrong",
                "gate-waiting",
                "gate-later",
            ];
            let window = shown.unwrap();
            let wait = |millis| {
                let (tell, told) = tokio::sync::oneshot::channel();
                slint::Timer::single_shot(Duration::from_millis(millis), move || {
                    let _ = tell.send(());
                });
                told
            };
            for (size, wide, tall) in [
                ("smallest", 1280.0, 720.0),
                ("full-hd", 1920.0, 1080.0),
                ("large", 2560.0, 1360.0),
            ] {
                let scale = window.window().scale_factor();
                let pixels = |side: f32| (side * scale) as u32;
                window
                    .window()
                    .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
                for name in NAMES {
                    // Some of them by name or size, instead of all: "members full-hd".
                    let only = crate::setting("XOVE_PICTURES_ONLY").unwrap_or_default();
                    let asked = |all: &[&str], one| {
                        let mut some = only
                            .split_whitespace()
                            .filter(|word| all.contains(word))
                            .peekable();
                        some.peek().is_none() || some.any(|word| word == one)
                    };
                    if !asked(&NAMES, name) || !asked(&["smallest", "full-hd", "large"], size) {
                        continue;
                    }
                    let mut shown = if name == "none" { vec![] } else { rooms.clone() };
                    if ["many", "between", "end"].contains(&name) {
                        shown
                            .extend((1..20).map(|number| {
                                named(&format!("Room {number}"), "Ro", false, false, false, 0)
                            }));
                    }
                    window.set_rooms(ModelRc::new(VecModel::from(shown)));
                    window.set_open_room(rooms[0].clone());
                    let home = [
                        "none", "home", "letters", "many", "between", "end", "hint", "menu", "create", "add",
                        "enter",
                    ]
                    .contains(&name)
                        || name.starts_with("gate");
                    window.set_open(if home { "".into() } else { "Sofá".into() });
                    let gate = crate::Gate::get(&window);
                    gate.set_name("Friday movies".into());
                    gate.set_letters("FM".into());
                    gate.set_by("Júlia Prado".into());
                    gate.set_again("23 hours".into());
                    gate.set_why("Someone already used this invite.".into());
                    gate.set_step(match name {
                        "gate-invite" => crate::GateStep::Invite,
                        "gate-door" => crate::GateStep::Door,
                        "gate-wrong" => crate::GateStep::Wrong,
                        "gate-waiting" => crate::GateStep::Waiting,
                        "gate-later" => crate::GateStep::Later,
                        _ => crate::GateStep::None,
                    });
                    crate::invites::tests::sample(&window, name == "invites");
                    let settings = RoomSettings::get(&window);
                    settings.set_page(match name {
                        "invites" | "invites-moderator" => SettingsPage::Invites,
                        "general" | "changed" | "delete" => SettingsPage::General,
                        "members" | "hand-over" => SettingsPage::Members,
                        _ => SettingsPage::None,
                    });
                    settings.set_saved_name("Sofá".into());
                    settings.set_name(if name == "changed" {
                        "Sofá da sala".into()
                    } else {
                        "Sofá".into()
                    });
                    let person = |name: &str, letters: &str, tag: &str, joined: &str| Member {
                        code: tag.into(),
                        name: name.into(),
                        initials: letters.into(),
                        tag: tag.into(),
                        joined: joined.into(),
                        ..Default::default()
                    };
                    let mut people = vec![
                        person("Hugo Barros", "HB", "CZ7Z-YB3S", "11 months ago"),
                        person("Rafa", "R", "RAFA-0001", "3 weeks ago"),
                        person("Júlia Prado", "JP", "K2M4-PQ7T", "2 days ago"),
                        person("Caio", "C", "9XWT-H3NB", "Yesterday"),
                    ];
                    (people[0].owner, people[1].moderator) = (true, true);
                    settings.set_members(ModelRc::new(VecModel::from(people)));
                    window.set_may_invite(true);
                    window.set_may_settings(name != "invites-moderator");
                    window.set_in_room(match name {
                        "none" => "".into(),
                        "letters" => "Friday games".into(),
                        _ => "Sofá".into(),
                    });
                    let _ = wait(300).await;
                    // The bar's rooms and Home's, from the top.
                    let down = match name {
                        "between" => -160.0,
                        "end" => -9000.0,
                        _ => 0.0,
                    };
                    for x in [40.0, 600.0] {
                        for delta_y in [9000.0, down] {
                            window.window().dispatch_event(WindowEvent::PointerScrolled {
                                position: slint::LogicalPosition::new(x, 330.0),
                                delta_x: 0.0,
                                delta_y,
                            });
                        }
                    }
                    let _ = wait(300).await;
                    // The middle of Settings, and of my face under it.
                    let part = if size == "smallest" { 1.0 } else { 1.2 };
                    let up = if name == "hint" { 81.0 } else { 39.0 };
                    let position = slint::LogicalPosition::new(38.0 * part, tall - up * part);
                    let button = slint::platform::PointerEventButton::Left;
                    let mouse = match name {
                        "hint" => vec![WindowEvent::PointerMoved { position }],
                        "menu" => vec![
                            WindowEvent::PointerMoved { position },
                            WindowEvent::PointerPressed { position, button },
                            WindowEvent::PointerReleased { position, button },
                        ],
                        _ => vec![WindowEvent::PointerExited],
                    };
                    mouse
                        .into_iter()
                        .for_each(|event| window.window().dispatch_event(event));
                    match name {
                        "title" => press(&window, "Sofá, room menu"),
                        "create" => window.invoke_ask_for_room(),
                        "delete" => press(&window, "Delete the room…"),
                        "add" => press(&window, "Add a room"),
                        "enter" => window.invoke_ask_for_code(),
                        "invite" => {
                            press(&window, "Sofá, room menu");
                            let _ = wait(300).await;
                            press(&window, "Invite people");
                        }
                        "hand-over" => press(&window, "Rafa's role: Moderator"),
                        _ => {}
                    }
                    let _ = wait(900).await;
                    let picture = window.window().take_snapshot().unwrap();
                    image::RgbaImage::from_raw(
                        picture.width(),
                        picture.height(),
                        picture.as_bytes().to_vec(),
                    )
                    .unwrap()
                    .save(folder.join(format!("rooms-{name}-{size}.png")))
                    .unwrap();
                    if [
                        "menu",
                        "title",
                        "create",
                        "delete",
                        "hand-over",
                        "invite",
                        "add",
                        "enter",
                    ]
                    .contains(&name)
                    {
                        let text = slint::platform::Key::Escape.into();
                        window.window().dispatch_event(WindowEvent::KeyPressed { text });
                        let _ = wait(400).await;
                    }
                }
            }
            slint::quit_event_loop().unwrap();
        })
        .unwrap();
        slint::run_event_loop().unwrap();
    }
}
