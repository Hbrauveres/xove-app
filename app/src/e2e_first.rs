use crate::{
    Account, AppWindow, BannerColour, BannerEditor, BannerKind, BannerTab, Joining, MyProfile, Person,
    PictureEditor, Place, ProfileView, Scene, Showing, Toasts, banner, codes, join, made_up, person, picture,
    profile, settings, signing,
};
use i_slint_backend_testing::{
    ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, LogicalSize, Model,
    platform::{Key, WindowEvent},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::Duration,
};
use xove_core::profile::Kind;

fn someone() -> Person {
    Person {
        name: "Hugo Barros".into(),
        first_name: "Hugo".into(),
        initials: "HB".into(),
        tag: "CZ7Z-YB3S".into(),
        email: "hugo@example.com".into(),
        ..Person::default()
    }
}

fn settle() {
    (0..20).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
}

fn once_here() {
    thread_local!(static READY: Cell<bool> = const { Cell::new(false) });
    if !READY.replace(true) {
        i_slint_backend_testing::init_no_event_loop();
    }
}

fn opened(showing: Showing) -> AppWindow {
    once_here();
    set_motion_preference(MotionPreference::Reduced);
    let window = AppWindow::new().unwrap();
    codes::connect(&window);
    profile::answer(&window);
    Joining::get(&window).on_wrong(|message| join::said(xove_core::rules::message(&message)));
    window.set_person(someone());
    window.set_email("hugo@example.com".into());
    MyProfile::get(&window).set_name("Hugo Barros".into());
    window.show().unwrap();
    window.window().set_size(LogicalSize::new(1920.0, 1080.0));
    window
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    window.set_showing(showing);
    settle();
    window
}

fn all(window: &AppWindow, name: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_accessible_label(window, name).collect()
}

fn pieces(window: &AppWindow) -> Vec<ElementHandle> {
    let mut seen = std::collections::HashSet::new();
    let mut all = ElementQuery::from_root(window).match_descendants().find_all();
    all.retain(|piece| {
        let (at, size) = (piece.absolute_position(), piece.size());
        let place = [at.x, at.y, size.width, size.height].map(f32::to_bits);
        let label = piece.accessible_label();
        label.is_some_and(|label| seen.insert((label.to_string(), place)))
    });
    all
}

fn says(window: &AppWindow, words: &str) -> bool {
    !all(window, words).is_empty()
}

fn press(window: &AppWindow, name: &str) {
    let last = all(window, name).pop();
    last.expect(name).invoke_accessible_default_action();
    settle();
}

fn strike(window: &AppWindow, key: impl Into<slint::SharedString>) {
    let text = key.into();
    let window = window.window();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

fn counted() -> (Rc<Cell<u32>>, impl Fn() + Clone + 'static) {
    let times = Rc::new(Cell::new(0));
    let count = times.clone();
    (times, move || count.set(count.get() + 1))
}

fn three_colours(window: &AppWindow) {
    let editor = BannerEditor::get(window);
    editor.set_colours(slint::ModelRc::new(slint::VecModel::from(
        vec![BannerColour::default(); 3],
    )));
    editor.set_count_at(2);
}

fn views(window: &AppWindow, view: &str) {
    let mine = MyProfile::get(window);
    let photo = || slint::Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::new(4, 4));
    three_colours(window);
    mine.set_view(match view {
        "picture" => ProfileView::Picture,
        "account" => ProfileView::Account,
        "colours" | "image" => ProfileView::Banner,
        _ => ProfileView::Form,
    });
    if view == "image" {
        BannerEditor::get(window).set_tab(BannerTab::Image);
        PictureEditor::get(window).set_photo(photo());
    }
    settle();
}

const SCREENS: [(&str, Showing); 16] = [
    ("opening", Showing::Opening),
    ("no connection", Showing::NoConnection),
    ("too many", Showing::TooMany),
    ("crashed", Showing::Crashed),
    ("too old", Showing::TooOld),
    ("updating", Showing::Updating),
    ("update failed", Showing::UpdateFailed),
    ("sign in", Showing::SignIn),
    ("browser", Showing::Browser),
    ("is this you", Showing::IsThisYou),
    ("ask", Showing::Ask),
    ("pending", Showing::Pending),
    ("form", Showing::Profile),
    ("picture", Showing::Profile),
    ("account", Showing::Profile),
    ("colours", Showing::Profile),
];

#[test]
fn no_question_is_left_over_the_sign_in_screen() {
    let mut left = Vec::new();
    for (opens, question) in [
        ("signs out", "Sign out?"),
        ("makes a room", "Create a room"),
        ("removes", "Remove your picture?"),
    ] {
        let window = opened(Showing::App);
        window.set_me("Hugo".into());
        if opens == "signs out" {
            press(&window, "Hugo");
            press(&window, "Sign out");
        } else if opens == "makes a room" {
            window.invoke_ask_for_room();
        } else {
            window.set_showing(Showing::Profile);
            settle();
            PictureEditor::get(&window).set_asks_to_remove(1);
        }
        settle();
        assert!(says(&window, question), "{question}");
        window.set_showing(Showing::SignIn);
        settle();
        if says(&window, question) {
            left.push(question);
        }
    }
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn no_two_things_to_use_on_a_first_screen_have_one_name() {
    let mut twice = Vec::new();
    for (name, showing) in SCREENS.into_iter().chain([("image", Showing::Profile)]) {
        let window = opened(showing);
        views(&window, name);
        let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for piece in pieces(&window) {
            let (Some(role), Some(label)) = (piece.accessible_role(), piece.accessible_label()) else {
                continue;
            };
            let role = format!("{role:?}");
            if role != "Text" && role != "Image" && role != "None" && !label.is_empty() {
                names.entry(label.into()).or_default().push(role);
            }
        }
        twice.extend(
            names
                .into_iter()
                .filter(|(_, all)| all.len() > 1)
                .map(|one| (name, one)),
        );
    }
    assert!(twice.is_empty(), "{twice:#?}");
}

#[test]
fn every_first_screen_stays_inside_its_column_in_the_smallest_window_with_the_longest_words() {
    let mut out = Vec::new();
    for size in [(1280.0, 720.0), (1920.0, 1080.0)] {
        for (name, showing) in SCREENS.into_iter().chain([("image", Showing::Profile)]) {
            let window = opened(showing);
            let wide = "W".repeat(32);
            let email = format!("{}@{}.example", "w".repeat(64), "m".repeat(60));
            window.set_person(Person {
                name: wide.as_str().into(),
                first_name: wide.as_str().into(),
                email: email.as_str().into(),
                ..someone()
            });
            window.set_email(email.into());
            let mine = MyProfile::get(&window);
            mine.set_name(wide.as_str().into());
            mine.invoke_add(Account {
                network: 0,
                handle: "W".repeat(64).into(),
                url: "".into(),
            });
            window.window().set_size(LogicalSize::new(size.0, size.1));
            views(&window, name);
            let part = Scene::get(&window).get_part();
            let half = (440.0 / 2.0 + 24.0) * part + 1.0;
            for piece in pieces(&window) {
                let Some(label) = piece.accessible_label().filter(|label| !label.is_empty()) else {
                    continue;
                };
                let (at, long) = (piece.absolute_position(), piece.size());
                let inside = at.x >= size.0 / 2.0 - half && at.x + long.width <= size.0 / 2.0 + half;
                if at.y > 90.0 && !inside && long.width < size.0 {
                    out.push((size.0, name, label, at.x, long.width));
                }
            }
        }
    }
    assert!(out.is_empty(), "{out:#?}");
}

#[test]
fn many_steps_one_after_the_other_end_on_the_last_alone() {
    let window = opened(Showing::Opening);
    set_motion_preference(MotionPreference::NoPreference);
    for wait in [0, 10, 60, 131, 210] {
        for showing in [
            Showing::SignIn,
            Showing::Browser,
            Showing::Finishing,
            Showing::IsThisYou,
            Showing::Ask,
            Showing::Pending,
            Showing::NoConnection,
            Showing::SignIn,
        ] {
            window.set_showing(showing);
            mock_elapsed_time(Duration::from_millis(wait));
        }
        settle();
        assert!(says(&window, "Continue with Google"), "{wait}");
        for other in [
            "Continue in your browser",
            "Is this you?",
            "Ask to join",
            "Request pending",
            "Try again",
        ] {
            assert!(!says(&window, other), "{wait}: {other}");
        }
        assert_eq!(Scene::get(&window).get_place(), Place::SignIn);
    }
}

#[test]
fn a_press_while_a_step_leaves_does_nothing() {
    let window = opened(Showing::IsThisYou);
    set_motion_preference(MotionPreference::NoPreference);
    let (another, count) = counted();
    window.on_another_account(count.clone());
    window.on_its_me(count);
    window.set_showing(Showing::Pending);
    mock_elapsed_time(Duration::from_millis(30));
    for name in ["Use another account", "Continue as Hugo"] {
        if let Some(piece) = all(&window, name).first() {
            piece.invoke_accessible_default_action();
        }
    }
    assert_eq!(another.get(), 0);
    settle();
    press(&window, "Use another account");
    assert_eq!(another.get(), 1);
}

#[test]
fn the_cog_is_used_with_the_keyboard_alone() {
    let window = opened(Showing::SignIn);
    let chosen: Rc<RefCell<Vec<bool>>> = Rc::default();
    let note = chosen.clone();
    window.on_set_mouse_effect(move |on| note.borrow_mut().push(on));
    strike(&window, Key::Tab);
    strike(&window, " ");
    assert!(says(&window, "Mouse effect"));
    strike(&window, Key::DownArrow);
    if chosen.borrow().is_empty() {
        strike(&window, Key::Return);
    }
    assert_eq!(chosen.borrow().len(), 1);
    strike(&window, Key::Escape);
    assert!(!says(&window, "Mouse effect"));
    strike(&window, " ");
    assert!(says(&window, "Mouse effect"), "the keyboard is back on the cog");
}

#[test]
fn the_mouses_back_and_forward_do_nothing_before_the_app_or_behind_a_question() {
    let window = opened(Showing::SignIn);
    let (went, count) = counted();
    window.on_back(count.clone());
    window.on_forward(count);
    window.set_can_go_back(true);
    window.set_can_go_forward(true);
    let both = || [false, true].map(|forward| window.invoke_mouse_goes(forward));
    both();
    assert_eq!(went.get(), 0);
    window.set_showing(Showing::App);
    settle();
    both();
    assert_eq!(went.get(), 2);
    window.invoke_ask_for_code();
    settle();
    both();
    assert_eq!(went.get(), 2);
    assert!(says(&window, "Enter a room code"));
}

#[test]
fn placing_a_picture_gives_the_keyboard_back_to_what_opened_it() {
    let window = opened(Showing::Profile);
    let (opens, count) = counted();
    let shown = window.as_weak();
    MyProfile::get(&window).on_place_picture(move || {
        count();
        MyProfile::get(&shown.unwrap()).set_view(ProfileView::Picture);
    });
    let shown = window.as_weak();
    PictureEditor::get(&window)
        .on_cancel(move || MyProfile::get(&shown.unwrap()).set_view(ProfileView::Form));
    strike(&window, Key::Backtab);
    strike(&window, Key::Backtab);
    strike(&window, " ");
    assert_eq!(
        (opens.get(), MyProfile::get(&window).get_view()),
        (1, ProfileView::Picture)
    );
    strike(&window, Key::Escape);
    assert_eq!(MyProfile::get(&window).get_view(), ProfileView::Form);
    strike(&window, " ");
    assert_eq!(
        opens.get(),
        2,
        "the name is now {:?}",
        MyProfile::get(&window).get_name()
    );
}

#[test]
fn one_broken_setting_doesnt_forget_the_others() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings.json");
    std::fs::write(&file, r#"{"mouse_effect":true,"glow_level":300}"#).unwrap();
    let window = AppWindow::new().unwrap();
    settings::follow(&window, Some(file));
    assert!(Scene::get(&window).get_follows_mouse());
}

#[test]
fn a_name_that_is_taken_never_says_it_is_past_its_most() {
    let window = opened(Showing::Profile);
    let name = format!("{} ", "a".repeat(32));
    MyProfile::get(&window).set_name(name.into());
    settle();
    assert_eq!(all(&window, "Continue")[0].accessible_enabled(), Some(true));
    let said = all(&window, "Name")[0]
        .accessible_description()
        .unwrap_or_default();
    assert!(!said.contains("33/32"), "{said}");
}

#[test]
fn a_name_counts_an_emoji_as_one() {
    let window = opened(Showing::Profile);
    MyProfile::get(&window).set_name("👩‍💻".repeat(32).into());
    settle();
    assert_eq!(all(&window, "Continue")[0].accessible_enabled(), Some(true));
    let said = all(&window, "Name")[0]
        .accessible_description()
        .unwrap_or_default();
    assert!(said.contains("32/32"), "{said}");
}

#[test]
fn initials_keep_an_emoji_whole() {
    assert_eq!(person::initials("🇧🇷 Ana"), "🇧🇷A");
}

#[test]
fn nothing_of_a_request_can_change_while_its_sent() {
    let window = opened(Showing::Ask);
    let joining = Joining::get(&window);
    joining.set_sending(true);
    settle();
    let still_on: Vec<_> = ["Message", "Invite code", "Sending", "Use another account"]
        .into_iter()
        .filter(|name| all(&window, name)[0].accessible_enabled() != Some(false))
        .collect();
    assert!(still_on.is_empty(), "{still_on:?}");
}

#[test]
fn half_an_invite_says_why_it_cant_be_sent() {
    let window = opened(Showing::Ask);
    let words = || {
        let pieces = ElementQuery::from_root(&window).match_descendants().find_all();
        let words = pieces
            .iter()
            .flat_map(|piece| [piece.accessible_label(), piece.accessible_description()]);
        words.flatten().map(String::from).collect::<Vec<_>>()
    };
    let before = words();
    Joining::get(&window).set_invite("K7Q2".into());
    settle();
    assert_eq!(all(&window, "Ask to join")[0].accessible_enabled(), Some(false));
    assert_ne!(words(), before, "nothing says why");
}

#[test]
fn why_an_invite_wasnt_taken_goes_when_another_is_written() {
    let window = opened(Showing::Ask);
    let joining = Joining::get(&window);
    joining.set_invite("K7Q2PX9M".into());
    settle();
    joining.set_invite_failed("This invite was used.".into());
    settle();
    let about = |name: &str| all(&window, name)[0].accessible_description().unwrap();
    assert_eq!(
        (about("Message"), about("Invite code")),
        ("Optional".into(), "This invite was used.".into())
    );
    joining.set_invite("K7Q2PX9N".into());
    settle();
    assert_eq!(about("Invite code"), "Optional");
}

#[test]
fn a_lost_connection_is_said_while_someone_new_waits() {
    const LOST: &str = "Connection lost. Trying again";
    for (showing, line) in [
        (Showing::Ask, "An admin will review your request."),
        (Showing::Pending, "Your request is awaiting admin approval."),
        (Showing::Profile, "You can change it at any time."),
    ] {
        let window = opened(showing);
        assert!(says(&window, line) && !says(&window, LOST), "{line}");
        window.set_offline(LOST.into());
        settle();
        assert!(!says(&window, line) && says(&window, LOST), "{line}");
        window.set_offline("".into());
        settle();
        assert!(says(&window, line) && !says(&window, LOST), "{line}");
    }
}

#[test]
fn an_answer_that_takes_long_after_the_browser_is_waited_for_in_words() {
    let window = opened(Showing::Browser);
    window.set_showing(Showing::Finishing);
    mock_elapsed_time(Duration::from_millis(300));
    assert!(says(&window, "Continue in your browser"), "most come sooner");
    settle();
    assert!(says(&window, "Signing in") && !says(&window, "Continue in your browser"));
    // And the next one starts over.
    window.set_showing(Showing::SignIn);
    settle();
    window.set_showing(Showing::Browser);
    settle();
    window.set_showing(Showing::Finishing);
    mock_elapsed_time(Duration::from_millis(300));
    assert!(says(&window, "Continue in your browser") && !says(&window, "Signing in"));
}

#[test]
fn choosing_another_network_keeps_the_name_that_was_written() {
    let window = opened(Showing::Profile);
    press(&window, "Add an account");
    press(&window, "Steam");
    all(&window, "Your name on Steam")[0].set_accessible_value("hugob");
    press(&window, "Discord");
    strike(&window, Key::Return);
    let accounts: Vec<_> = MyProfile::get(&window).get_accounts().iter().collect();
    assert_eq!((accounts.len(), accounts[0].handle.as_str()), (1, "hugob"));
    assert!(says(&window, "Discord: hugob"));
}

#[test]
fn a_whole_profile_is_set_up_without_the_mouse() {
    let window = opened(Showing::Profile);
    let mine = MyProfile::get(&window);
    let (went, count) = counted();
    mine.on_go(count);
    strike(&window, Key::Tab);
    "Racing".chars().for_each(|letter| strike(&window, letter));
    strike(&window, Key::Tab);
    strike(&window, " ");
    assert_eq!(mine.get_view(), ProfileView::Account);
    strike(&window, Key::Tab);
    strike(&window, " ");
    "hugob".chars().for_each(|letter| strike(&window, letter));
    strike(&window, Key::Return);
    assert_eq!(
        (mine.get_view(), mine.get_accounts().row_count()),
        (ProfileView::Form, 1)
    );
    assert_eq!(mine.get_about(), "Racing");
    // The keyboard is back on what opened it, right before the button that ends it.
    strike(&window, Key::Tab);
    strike(&window, Key::Return);
    assert_eq!(went.get(), 1);
}

fn slow_removal(kind: Kind, works: bool, leaves: bool) -> Vec<String> {
    static WAITS: AtomicBool = AtomicBool::new(true);
    WAITS.store(true, SeqCst);
    let work = tokio::runtime::Runtime::new().unwrap();
    let _here = work.enter();
    let (api, changes) = made_up::api(move |what| match what {
        "GET /api/me" => made_up::Answer::ok(
            r#"{"code":"CZ7ZYB3S","name":"Hugo","picture":"/api/p","status":"MEMBER","setUp":true}"#,
        ),
        "GET /api/me/picture/recent" | "GET /api/me/banner/recent" => made_up::Answer::ok("[]"),
        "DELETE /api/me/picture" | "DELETE /api/me/banner" => {
            while WAITS.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            if works {
                made_up::Answer::ok(r#"{"profile":{"name":"Hugo"}}"#)
            } else {
                made_up::Answer::no(503)
            }
        }
        _ => made_up::Answer::no(404),
    });
    let (core, following) = xove_core::live::start(api.clone());
    work.spawn(following);
    let window = AppWindow::new().unwrap();
    let toasts = signing::toasts(&window);
    let desk = picture::connect(&window, work.handle(), &api, &core, &toasts);
    banner::connect(&window, &desk);
    let (now, wrong) = (core.now(), Rc::new(RefCell::new(Vec::new())));
    let (shown, found) = (window.as_weak(), wrong.clone());
    made_up::run(async move {
        let window = shown.unwrap();
        let (mine, images) = (MyProfile::get(&window), PictureEditor::get(&window));
        made_up::until("who I am", || now.borrow().me.is_some()).await;
        mine.set_has_photo(true);
        mine.set_banner_kind(BannerKind::Image);
        match kind {
            Kind::Picture => mine.invoke_place_picture(),
            Kind::Banner => mine.invoke_change_banner(),
        }
        made_up::until("the picture", || !images.get_busy()).await;
        images.invoke_remove();
        made_up::pause().await;
        if leaves {
            images.invoke_cancel();
        }
        WAITS.store(false, SeqCst);
        made_up::until("it was asked", || !changes.lock().unwrap().is_empty()).await;
        made_up::pause().await;
        made_up::pause().await;
        let there = match kind {
            Kind::Picture => mine.get_has_photo(),
            Kind::Banner => mine.get_banner_kind() == BannerKind::Image,
        };
        if there == works {
            found
                .borrow_mut()
                .push(format!("{kind:?}: the profile says it's there: {there}"));
        }
        let said = Toasts::get(&window).get_text();
        if (said == "Couldn't remove the picture. Try again.") != (leaves && !works) {
            found
                .borrow_mut()
                .push(format!("{kind:?}: the toast says {said:?}"));
        }
        if !works && images.get_failed().contains("save") {
            found.borrow_mut().push(images.get_failed().into());
        }
        let _ = slint::quit_event_loop();
    });
    work.shutdown_background();
    wrong.take()
}

#[test]
fn a_picture_removed_and_a_screen_left_at_once_is_gone_from_the_profile() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "a_picture_removed_and_a_screen_left_at_once_is_gone_from_the_profile",
        || {
            let wrong = slow_removal(Kind::Picture, true, true);
            assert!(wrong.is_empty(), "{wrong:?}");
        },
    );
}

#[test]
fn a_banner_removed_and_a_screen_left_at_once_is_gone_from_the_profile() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "a_banner_removed_and_a_screen_left_at_once_is_gone_from_the_profile",
        || {
            let wrong = slow_removal(Kind::Banner, true, true);
            assert!(wrong.is_empty(), "{wrong:?}");
        },
    );
}

#[test]
fn a_picture_that_couldnt_be_removed_is_said_after_its_screen_was_left() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "a_picture_that_couldnt_be_removed_is_said_after_its_screen_was_left",
        || {
            let wrong = slow_removal(Kind::Picture, false, true);
            assert!(wrong.is_empty(), "{wrong:?}");
        },
    );
}

#[test]
fn a_banner_that_couldnt_be_removed_is_said_after_its_screen_was_left() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "a_banner_that_couldnt_be_removed_is_said_after_its_screen_was_left",
        || {
            let wrong = slow_removal(Kind::Banner, false, true);
            assert!(wrong.is_empty(), "{wrong:?}");
        },
    );
}

#[test]
fn a_picture_that_couldnt_be_removed_doesnt_speak_of_saving() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "a_picture_that_couldnt_be_removed_doesnt_speak_of_saving",
        || {
            let wrong = slow_removal(Kind::Picture, false, false);
            assert!(wrong.is_empty(), "{wrong:?}");
        },
    );
}

#[test]
fn enter_after_a_whole_invite_sends_the_request() {
    let window = opened(Showing::Ask);
    let (sent, count) = counted();
    Joining::get(&window).on_send(move |_, _| count());
    strike(&window, Key::Tab);
    "K7Q2PX9M".chars().for_each(|letter| strike(&window, letter));
    assert_eq!(Joining::get(&window).get_invite(), "K7Q2PX9M");
    strike(&window, Key::Return);
    assert_eq!(sent.get(), 1);
}

/// What a no brings, with an invite, when this is where the API has me by then.
fn refused_with_an_invite(access: &'static str) -> (bool, String, String) {
    let work = tokio::runtime::Runtime::new().unwrap();
    // It isn't a member at first: what I am changes with the asking.
    static ASKED: AtomicBool = AtomicBool::new(false);
    let (api, _) = made_up::api(move |what| match what {
        "GET /api/me" => {
            let now = if ASKED.load(SeqCst) { access } else { "NONE" };
            made_up::Answer::ok(format!(
                r#"{{"code":"CZ7ZYB3S","name":"Hugo","picture":null,"status":"{now}"}}"#
            ))
        }
        "POST /api/access-requests" => {
            ASKED.store(true, SeqCst);
            made_up::Answer {
                status: 409,
                body: r#"{"detail":"The API's own words."}"#.into(),
            }
        }
        _ => made_up::Answer::no(404),
    });
    let (core, following) = xove_core::live::start(api.clone());
    work.spawn(following);
    let window = AppWindow::new().unwrap();
    join::connect(&window, work.handle(), &api, &core);
    let (now, shown) = (core.now(), window.as_weak());
    let said = Rc::new(RefCell::new(None));
    let tell = said.clone();
    made_up::run(async move {
        let window = shown.unwrap();
        let joining = Joining::get(&window);
        made_up::until("who I am", || now.borrow().me.is_some()).await;
        joining.set_invite("K7Q2PX9M".into());
        joining.invoke_send("Hi".into(), "K7Q2PX9M".into());
        made_up::until("the answer", || !joining.get_sending()).await;
        made_up::pause().await;
        let me = now.borrow().me.clone().unwrap();
        tell.replace(Some((
            me.access == xove_core::now::Access::Pending,
            joining.get_failed().to_string(),
            joining.get_invite_failed().to_string(),
        )));
        let _ = slint::quit_event_loop();
    });
    work.shutdown_background();
    said.take().unwrap()
}

#[test]
fn a_request_thats_already_there_is_waiting_and_no_fault_of_the_invite() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "a_request_thats_already_there_is_waiting_and_no_fault_of_the_invite",
        || {
            let none = String::new;
            assert_eq!(refused_with_an_invite("PENDING"), (true, none(), none()));
        },
    );
}

#[test]
fn being_a_member_already_is_no_fault_of_the_invite() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "being_a_member_already_is_no_fault_of_the_invite",
        || {
            let words = "The API's own words.".to_owned();
            assert_eq!(refused_with_an_invite("MEMBER"), (false, words, String::new()));
        },
    );
}

#[test]
fn an_invite_that_wasnt_taken_still_says_so_under_it() {
    crate::e2e_rooms::alone_in(
        "e2e_first",
        "an_invite_that_wasnt_taken_still_says_so_under_it",
        || {
            let words = "The API's own words.".to_owned();
            assert_eq!(refused_with_an_invite("NONE"), (false, String::new(), words));
        },
    );
}

#[test]
fn a_platform_already_added_says_so() {
    let window = opened(Showing::Profile);
    let mine = MyProfile::get(&window);
    let count = mine.get_taken().row_count();
    let taken: Vec<_> = (0..count.max(1)).map(|at| at == 0).collect();
    mine.set_taken(slint::ModelRc::new(slint::VecModel::from(taken)));
    mine.set_view(ProfileView::Account);
    settle();
    let added = pieces(&window)
        .into_iter()
        .filter(|piece| {
            piece
                .accessible_description()
                .is_some_and(|why| why == "Already added")
        })
        .count();
    assert_eq!(added, 1);
}
