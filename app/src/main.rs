//! Xovê for Windows. For now, its window says what the app knows, in plain text.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod browser;
mod choose_file;
mod crash;
mod frame;
mod join;
mod link;
mod one;
mod opening;
mod person;
mod photo;
mod picture;
mod place;
mod profile;
mod saved;
mod signing;
mod video;
mod watch;
mod window;

use one::First;
use slint::{ComponentHandle, Weak};
use std::{
    cell::Cell,
    error::Error,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};
use video::Pass;
use watch::Stage;
use window::Opens;
use xove_core::{
    addresses::{Addresses, link_of},
    api::Api,
    live::{self, Core},
    now::{Link, Now, Seat},
    sign_in,
    status::{self, Video},
};

slint::include_modules!();

/// Also in the terminal that opened it, each time it changes.
fn log(name: &str, line: &str, last: &mut String) {
    if last != line {
        println!("{name}: {}", line.replace('\n', "; "));
        *last = line.to_owned();
    }
}

/// How long closing the window may wait for the goodbye.
const LEAVING: Duration = Duration::from_secs(1);

fn setting(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?.trim().to_owned();
    (!value.is_empty()).then_some(value)
}

fn main() -> Result<(), Box<dyn Error>> {
    watch::end_with_any_error();
    // The hidden copy only goes on after a crash.
    let ended = match watch::whose() {
        Some(watched) => match watch::wait(watched) {
            Some(ended) => Some(ended),
            None => return Ok(()),
        },
        None => None,
    };
    // Windows started this one for a link. It's for the Xovê that registered it, whatever this one's settings say.
    let linked = link::opened();
    let addresses = Addresses::from_settings(|name| match &linked {
        Some(linked) if name == "XOVE_API_URL" => Some(linked.api.clone()),
        _ => setting(name),
    })?;
    // Each server's Xovê is a program of its own: two of them can be open side by side.
    let host = addresses.api.host_str().unwrap_or("Xovê");
    let name = addresses
        .api
        .port()
        .map_or(host.to_owned(), |port| format!("{host}:{port}"));
    let folder = setting("LOCALAPPDATA").map(|local| place::folder(Path::new(&local), &name));
    if let (Some(ended), Some(folder)) = (&ended, &folder)
        && let Err(error) = ended.crash.write(&folder.join("crash.txt"))
    {
        eprintln!("The crash wasn't saved: {error}");
    }
    // It's in the file, and that's all.
    if ended.as_ref().is_some_and(|ended| ended.was_closed) {
        return Ok(());
    }
    let only = match one::first(&name) {
        Ok(Some(only)) => Some(only),
        Ok(None) => {
            if let Some(linked) = &linked
                && let Err(error) = link::hand_over(&name, &linked.link)
            {
                eprintln!("The open Xovê didn't take the link: {error}");
            }
            println!("Xovê is already open: it's in front now.");
            return Ok(());
        }
        // Two windows are better than none.
        Err(error) => {
            eprintln!("Can't tell if Xovê is already open: {error}");
            None
        }
    };
    let session = folder.as_ref().map(|folder| folder.join("session"));
    let place = folder.map(|folder| folder.join("window.json"));
    let how = match &ended {
        None => Opens::AsUsual,
        Some(ended) if ended.was_minimized => Opens::Minimized,
        Some(ended) if ended.was_in_front => Opens::InFront,
        Some(_) => Opens::Behind,
    };
    if ended.as_ref().is_some_and(|ended| ended.again) {
        return crash_screen(only, place, how);
    }
    // After a crash it opens again by itself, and says nothing: it's in the file.
    let restarted = ended.is_some();
    let api = Api::new(&addresses)?;
    if let Some(session) = setting("XOVE_SESSION") {
        api.use_test_session(&session)?;
    }
    // A borrowed one is never kept, nor takes the place of the one that is.
    let session = session.filter(|_| setting("XOVE_SESSION").is_none());
    if let Some(kept) = session.as_deref().and_then(saved::read) {
        api.use_session(&kept);
    }
    let scheme = link_of(&addresses.api);
    if let Err(error) =
        watch::this_program().and_then(|program| link::register(scheme, &program, addresses.api.as_str()))
    {
        eprintln!("The browser can't open Xovê when a sign-in is over: {error}");
    }
    if let Err(error) = watch::start(restarted) {
        eprintln!("Nobody watches for a crash: {error}");
    }
    watch::crash_on_purpose(if restarted { Stage::Restarted } else { Stage::First });
    // To the person it's a crash too: the window is gone. The screen's driver can cause it.
    let mine = signing::Mine {
        name,
        scheme,
        session,
    };
    app(&addresses, api, only, place, how, mine).or_else(|error| watch::failed(&*error))
}

/// After a second crash in a row: a window that says so and waits, and nothing else.
fn crash_screen(only: Option<First>, place: Option<PathBuf>, how: Opens) -> Result<(), Box<dyn Error>> {
    window::draw_with_direct3d(how)?;
    let window = AppWindow::new()?;
    window.set_showing(Showing::Crashed);
    let again = Rc::new(Cell::new(false));
    let asked = again.clone();
    window.on_reopen(move || {
        asked.set(true);
        let _ = slint::quit_event_loop();
    });
    watch::crash_on_purpose(Stage::CrashScreen);
    show(&window, only, place, how)?;
    if again.get() {
        watch::reopen()?;
    }
    Ok(())
}

/// The window, until it's closed. From then on, opening Xovê opens a new one.
fn show(
    window: &AppWindow,
    mut only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
) -> Result<(), Box<dyn Error>> {
    window::open(window, place, how)?;
    let shown = window.as_weak();
    if let Some(only) = &mut only {
        only.listen(move || {
            let _ = shown.upgrade_in_event_loop(|window| window::come_forward(&window));
        });
    }
    Ok(slint::run_event_loop()?)
}

fn app(
    addresses: &Addresses,
    api: Api,
    only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
    mine: signing::Mine,
) -> Result<(), Box<dyn Error>> {
    let (core, following) = live::start(api.clone());

    window::draw_with_direct3d(how)?;
    let window = AppWindow::new()?;
    window.set_api_address(addresses.api.as_str().into());
    window.set_video_status(status::video_line(&Video::NotInRoom).into());
    let asks = core.clone();
    window.on_enter(move || asks.enter());
    let asks = core.clone();
    window.on_accept(move || asks.accept());
    let asks = core.clone();
    window.on_turn_down(move || asks.turn_down());

    let asks = core.clone();
    window.on_try_now(move || asks.try_now());

    let work = tokio::runtime::Runtime::new()?;
    work.spawn(following);
    work.spawn(show_now(core.now(), window.as_weak()));
    let shown = window.as_weak();
    let (desk, to_do, signing) = sign_in::start(api.clone(), core.clone(), mine.scheme.into());
    work.spawn(signing);
    join::connect(&window, work.handle(), &api, &core);
    let form = profile::Form::new(api.clone());
    profile::connect(&window, work.handle(), &form, &core);
    picture::connect(&window, work.handle(), &api, &core);
    let ready = signing::connect(&window, &work, &api, &core, &desk, to_do, mine, form);
    work.spawn(opening::follow(
        core.now(),
        desk.step(),
        ready,
        move |showing, seconds| {
            let _ = shown.upgrade_in_event_loop(move |window| {
                window.set_seconds(seconds.map_or(-1, |seconds| seconds as i32));
                window.set_showing(showing);
            });
        },
    ));
    let (close, closing) = tokio::sync::watch::channel(false);
    let leaving = core.clone();
    let video = match setting("XOVE_LIVEKIT_TOKEN") {
        Some(token) => {
            window.set_video_address(addresses.livekit.as_str().into());
            let address = addresses.livekit.to_string();
            let mut show = show_video(window.as_weak());
            // Not mine as far as the API knows, so the core isn't told of it.
            let tell = move |video, _| show(video);
            work.spawn(video::stay_connected(
                Pass::Test { address, token },
                closed(closing),
                tell,
            ))
        }
        None => work.spawn(video_with_seat(api, core, closing, window.as_weak())),
    };

    show(&window, only, place, how)?;
    watch::closed();
    // The video server is told we left, instead of finding out by itself.
    let _ = close.send(true);
    // And the API of a sign out that was just asked.
    let left = async { tokio::join!(video, leaving.settled()) };
    let _ = work.block_on(async { tokio::time::timeout(LEAVING, left).await });
    work.shutdown_background();
    Ok(())
}

async fn closed(mut closing: tokio::sync::watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

async fn show_now(mut news: tokio::sync::watch::Receiver<Now>, window: Weak<AppWindow>) {
    let mut last: [String; 5] = Default::default();
    loop {
        let now = news.borrow_and_update().clone();
        let lines = [
            ("API", status::link_line(now.link).to_owned()),
            ("Signed in", status::me_line(&now)),
            ("Seat", status::seat_line(&now)),
            ("Here", status::people_line(&now)),
            ("Live", status::streams_line(&now)),
        ];
        for ((name, line), last) in lines.iter().zip(&mut last) {
            log(name, line, last);
        }
        let _ = window.upgrade_in_event_loop(move |w| {
            let [api, me, seat, people, streams] = lines.map(|(_, line)| line.into());
            w.set_api_status(api);
            w.set_me(me);
            w.set_seat(seat);
            w.set_people(people);
            w.set_streams(streams);
            w.set_email(
                now.me
                    .as_ref()
                    .map(|me| me.email.as_str().into())
                    .unwrap_or_default(),
            );
            let offered = matches!(now.seat, Seat::Offered { .. });
            w.set_can_enter(now.link != Link::SignedOut && !now.entered);
            w.set_can_accept(offered);
            w.set_can_turn_down(offered || matches!(now.seat, Seat::Waiting { .. }));
        });
        if news.changed().await.is_err() {
            return;
        }
    }
}

/// In the video room while I have a seat I asked for here; out of it otherwise.
async fn video_with_seat(
    api: Api,
    core: Core,
    closing: tokio::sync::watch::Receiver<bool>,
    window: Weak<AppWindow>,
) {
    let seated = |now: &Now| now.entered && now.seat == Seat::In;
    let mut news = core.now();
    let mut show = show_video(window);
    loop {
        tokio::select! {
            seat = news.wait_for(seated) => if seat.is_err() { return },
            () = closed(closing.clone()) => return,
        }
        let mut until = news.clone();
        let left = async {
            tokio::select! {
                _ = until.wait_for(|now| !seated(now)) => {}
                () = closed(closing.clone()) => {}
            }
        };
        let mut last = Video::Connecting;
        let tell = |video: Video, connection| {
            core.video(connection);
            last = video.clone();
            show(video);
        };
        video::stay_connected(Pass::Seat(api.clone(), core.clone()), left, tell).await;
        if last != Video::TakenOver {
            core.video(None);
            show(Video::NotInRoom);
        }
        // It ended by itself: the core has been told why, and says when it's over.
        tokio::select! {
            gone = news.wait_for(|now| !seated(now)) => if gone.is_err() { return },
            () = closed(closing.clone()) => return,
        }
    }
}

fn show_video(window: Weak<AppWindow>) -> impl FnMut(Video) {
    let mut last = String::new();
    move |video| {
        let line = status::video_line(&video);
        log("Video server", &line, &mut last);
        let _ = window.upgrade_in_event_loop(move |w| w.set_video_status(line.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_backend_testing::{
        ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference,
    };

    fn says(window: &AppWindow, words: &str) -> bool {
        ElementHandle::find_by_accessible_label(window, words)
            .next()
            .is_some()
    }

    #[test]
    fn a_first_try_that_works_never_says_the_connection_was_lost() {
        i_slint_backend_testing::init_no_event_loop();
        // While one screen fades into the other is when it could be seen.
        set_motion_preference(MotionPreference::NoPreference);
        let window = AppWindow::new().unwrap();
        window.show().unwrap();
        mock_elapsed_time(Duration::from_millis(100));
        for words in ["Xovê", "Entering Xovê", "Loading"] {
            assert!(says(&window, words), "{words}");
        }
        assert!(!says(&window, "Connection lost"));
        window.set_showing(Showing::App);
        for _ in 0..20 {
            mock_elapsed_time(Duration::from_millis(20));
            assert!(!says(&window, "Connection lost") && !says(&window, "Retry now"));
        }
    }

    #[test]
    fn each_reason_has_its_own_words() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        window.show().unwrap();
        for (showing, seconds, words) in [
            (
                Showing::NoConnection,
                8,
                ["Connection lost", "Retrying in 8 s.", "Retry now"],
            ),
            (
                Showing::NoConnection,
                -1,
                ["Connection lost", "Connecting", "Retry now"],
            ),
            (
                Showing::TooMany,
                3,
                [
                    "Too many open",
                    "Close Xovê on another device. Retrying in 3 s.",
                    "Retry now",
                ],
            ),
            (
                Showing::Crashed,
                -1,
                ["Something went wrong", "Xovê closed unexpectedly.", "Reopen Xovê"],
            ),
        ] {
            window.set_seconds(seconds);
            window.set_showing(showing);
            (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
            for words in words {
                assert!(says(&window, words), "{showing:?}: {words}");
            }
        }
    }

    /// Everything on the way: what leaves, then what arrives.
    fn settle() {
        (0..20).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
    }

    fn press(window: &AppWindow, name: &str) {
        let found: Vec<_> = ElementHandle::find_by_accessible_label(window, name).collect();
        assert_eq!(found.len(), 1, "{name}");
        found[0].invoke_accessible_default_action();
    }

    fn hugo() -> Person {
        Person {
            name: "Hugo Barros".into(),
            first_name: "Hugo".into(),
            initials: "HB".into(),
            tag: "CZ7Z-YB3S".into(),
            email: "hugo@example.com".into(),
            ..Person::default()
        }
    }

    fn enter(window: &AppWindow) {
        strike(window, slint::platform::Key::Return);
    }

    fn strike(window: &AppWindow, key: slint::platform::Key) {
        use slint::platform::WindowEvent;
        let text: slint::SharedString = key.into();
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.window().dispatch_event(WindowEvent::KeyReleased { text });
        settle();
    }

    #[test]
    fn a_lost_connection_is_tried_again_by_the_keyboard_and_waits_during_a_try() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        window.show().unwrap();
        let tries = Rc::new(Cell::new(0));
        let count = tries.clone();
        window.on_try_now(move || count.set(count.get() + 1));
        let mood = || Scene::get(&window).get_mood();
        assert_eq!(mood(), MarkMood::Working, "opening");
        window.set_seconds(8);
        window.set_showing(Showing::NoConnection);
        settle();
        assert_eq!(mood(), MarkMood::Trying);
        enter(&window);
        assert_eq!(tries.get(), 1);
        window.set_seconds(-1);
        settle();
        assert_eq!(mood(), MarkMood::Working, "its light comes back");
        enter(&window);
        assert_eq!(tries.get(), 1, "already trying");
        window.set_seconds(15);
        settle();
        enter(&window);
        assert_eq!((tries.get(), mood()), (2, MarkMood::Trying));
        window.set_showing(Showing::Crashed);
        settle();
        assert_eq!(mood(), MarkMood::Out);
    }

    #[test]
    fn the_lines_follow_the_screen_and_stop_with_the_last_one() {
        let window = signing_in();
        let scene = Scene::get(&window);
        for (showing, place) in [
            (Showing::SignIn, Place::SignIn),
            (Showing::Browser, Place::Browser),
            (Showing::Finishing, Place::Browser),
            (Showing::IsThisYou, Place::Person),
            (Showing::Ask, Place::Ask),
            (Showing::Pending, Place::Pending),
            (Showing::TooMany, Place::Stopped),
        ] {
            window.set_showing(showing);
            settle();
            assert_eq!((scene.get_shown(), scene.get_place()), (true, place));
        }
        window.set_showing(Showing::App);
        settle();
        assert!(!scene.get_shown());
    }

    fn signing_in() -> AppWindow {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        window.set_person(hugo());
        window.show().unwrap();
        window.set_showing(Showing::SignIn);
        settle();
        window
    }

    #[test]
    fn each_step_of_signing_in_says_what_to_do_and_only_that() {
        let window = signing_in();
        let steps: [(Showing, &[&str]); 3] = [
            (
                Showing::SignIn,
                &[
                    "Start sharing on Xovê",
                    "Sign in to continue.",
                    "Continue with Google",
                ],
            ),
            (
                Showing::Browser,
                &[
                    "Continue in your browser",
                    "Complete sign-in to return to Xovê.",
                    "Cancel",
                ],
            ),
            (
                Showing::IsThisYou,
                &[
                    "Is this you?",
                    "Hugo Barros",
                    "CZ7Z-YB3S",
                    "hugo@example.com",
                    "Continue as Hugo",
                    "Use another account",
                ],
            ),
        ];
        for (showing, _) in steps {
            window.set_showing(showing);
            settle();
            for (other, words) in &steps {
                for words in *words {
                    assert_eq!(says(&window, words), *other == showing, "{showing:?}: {words}");
                }
            }
            assert!(!says(&window, "Connection lost"));
        }
        window.set_showing(Showing::App);
        settle();
        assert!(!says(&window, "Is this you?") && says(&window, "Sign out"));
        window.set_showing(Showing::NoConnection);
        settle();
        assert!(says(&window, "Connection lost") && !says(&window, "Is this you?"));
    }

    #[test]
    fn one_step_leaves_before_the_next_one_comes() {
        let window = signing_in();
        set_motion_preference(MotionPreference::NoPreference);
        window.set_showing(Showing::Browser);
        for _ in 0..40 {
            mock_elapsed_time(Duration::from_millis(10));
            let both = says(&window, "Continue with Google") && says(&window, "Cancel");
            assert!(!both);
        }
        assert!(says(&window, "Cancel"));
        // Changed its mind halfway: it's back to where it was.
        window.set_showing(Showing::SignIn);
        mock_elapsed_time(Duration::from_millis(30));
        window.set_showing(Showing::Browser);
        settle();
        assert!(says(&window, "Cancel") && !says(&window, "Continue with Google"));
    }

    #[test]
    fn nothing_scrolls_while_the_column_grows_to_its_next_step() {
        let window = signing_in();
        set_motion_preference(MotionPreference::NoPreference);
        window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
        settle();
        // The keyboard goes to the step's button when the column is still as small as the one before.
        window.set_showing(Showing::IsThisYou);
        // As often as a screen draws.
        (0..100).for_each(|_| mock_elapsed_time(Duration::from_millis(8)));
        let edges = |name| {
            let found = ElementHandle::find_by_accessible_label(&window, name)
                .next()
                .unwrap();
            let top = found.absolute_position().y;
            (top, top + found.size().height)
        };
        // It's in the middle of what's under the bar. The banner starts this much over the name, in a window this small.
        let (banner, foot) = (
            edges("Hugo Barros").0 - (130.0 + 104.0 / 2.0 + 12.0) * 2.0 / 3.0,
            edges("Use another account").1,
        );
        let middle = f32::midpoint(banner, foot);
        assert!((middle - f32::midpoint(36.0, 720.0)).abs() <= 1.0, "{middle}");
    }

    #[test]
    fn signed_out_the_step_from_before_never_comes_back() {
        let window = signing_in();
        set_motion_preference(MotionPreference::NoPreference);
        window.set_showing(Showing::Browser);
        settle();
        window.set_showing(Showing::App);
        settle();
        window.set_showing(Showing::SignIn);
        for _ in 0..60 {
            mock_elapsed_time(Duration::from_millis(8));
            assert!(!says(&window, "Continue in your browser"));
        }
        assert!(says(&window, "Continue with Google"));
    }

    #[test]
    fn whoever_was_here_before_is_welcomed_back() {
        let window = signing_in();
        window.set_been_here(true);
        settle();
        assert!(says(&window, "Welcome back to Xovê") && !says(&window, "Start sharing on Xovê"));
    }

    #[test]
    fn the_browser_is_opened_again_only_after_it_had_its_time() {
        let window = signing_in();
        let opened = Rc::new(Cell::new(0));
        let count = opened.clone();
        window.on_sign_in(move || count.set(count.get() + 1));
        window.set_showing(Showing::Browser);
        let again = |seconds: u32| {
            (0..seconds * 10).for_each(|_| mock_elapsed_time(Duration::from_millis(100)));
            assert_eq!(says(&window, "Browser didn't open?"), says(&window, "Open again"));
            says(&window, "Open again")
        };
        let cancel = || {
            let found = ElementHandle::find_by_accessible_label(&window, "Cancel").next();
            found.unwrap().absolute_position().y
        };
        assert!(!again(2));
        let before = cancel();
        assert!(again(2));
        assert_eq!(cancel(), before, "nothing jumps");
        press(&window, "Open again");
        assert_eq!(opened.get(), 1);
        assert!(!again(2), "it's opening once more");
        assert!(again(2));
    }

    #[test]
    fn a_double_click_on_google_doesnt_cancel_the_sign_in() {
        let window = signing_in();
        let cancelled = Rc::new(Cell::new(0));
        let count = cancelled.clone();
        window.on_cancel_sign_in(move || count.set(count.get() + 1));
        window.set_showing(Showing::Browser);
        (0..4).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
        press(&window, "Cancel");
        assert_eq!(cancelled.get(), 0);
        settle();
        press(&window, "Cancel");
        assert_eq!(cancelled.get(), 1);
    }

    #[test]
    fn each_button_asks_for_its_own_thing() {
        let window = signing_in();
        let asked: Rc<std::cell::RefCell<Vec<&str>>> = Rc::default();
        let note = |what: &'static str| {
            let asked = asked.clone();
            move || asked.borrow_mut().push(what)
        };
        window.on_sign_in(note("google"));
        window.on_another_account(note("another"));
        window.on_cancel_sign_in(note("cancel"));
        window.on_its_me(note("me"));
        window.on_sign_out(note("out"));
        press(&window, "Continue with Google");
        window.set_showing(Showing::Browser);
        settle();
        (0..4).for_each(|_| settle());
        press(&window, "Open again");
        press(&window, "Cancel");
        window.set_showing(Showing::Finishing);
        settle();
        press(&window, "Cancel");
        assert_eq!(
            *asked.borrow(),
            ["google", "google", "cancel"],
            "nothing to press on the way back"
        );
        window.set_showing(Showing::IsThisYou);
        settle();
        press(&window, "Use another account");
        press(&window, "Continue as Hugo");
        settle();
        press(&window, "Continue as Hugo");
        assert_eq!(asked.borrow()[3..], ["another", "me"], "once");
        window.set_showing(Showing::App);
        settle();
        press(&window, "Sign out");
        assert_eq!(asked.borrow()[5..], ["out"]);
    }

    fn write(window: &AppWindow, name: &str, words: &str) {
        let found = ElementHandle::find_by_accessible_label(window, name).next();
        found.expect(name).set_accessible_value(words);
        settle();
    }

    #[test]
    fn someone_new_asks_with_a_message_or_none_and_nothing_written_is_lost() {
        let window = signing_in();
        window.set_email("hugo@example.com".into());
        let joining = Joining::get(&window);
        joining.on_wrong(|message| join::said(xove_core::rules::message(&message)));
        let asked: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
        let note = asked.clone();
        joining.on_send(move |message| note.borrow_mut().push(message.into()));
        window.set_showing(Showing::Ask);
        settle();
        for words in [
            "Ask to join",
            "An admin will review your request.",
            "Signed in as hugo@example.com",
            "Use another account",
        ] {
            assert!(says(&window, words), "{words}");
        }
        press(&window, "Request access");
        write(&window, "Message", &"a".repeat(501));
        assert!(says(&window, xove_core::rules::MESSAGE_LONG));
        press(&window, "Request access");
        write(&window, "Message", "from the Friday group");
        assert!(!says(&window, xove_core::rules::MESSAGE_LONG));
        press(&window, "Request access");
        assert_eq!(*asked.borrow(), ["", "from the Friday group"]);

        joining.set_sending(true);
        settle();
        press(&window, "Request access");
        press(&window, "Use another account");
        assert_eq!(asked.borrow().len(), 2, "one at a time");
        joining.set_sending(false);
        joining.set_failed(join::NOT_SENT.into());
        settle();
        assert!(says(&window, join::NOT_SENT));
        assert_eq!(joining.get_message(), "from the Friday group");
        write(&window, "Message", "again");
        assert!(!says(&window, join::NOT_SENT), "it's about the last try");

        window.set_showing(Showing::Pending);
        settle();
        for words in [
            "Request pending",
            "Your request is awaiting admin approval.",
            "Signed in as hugo@example.com",
        ] {
            assert!(says(&window, words), "{words}");
        }
        assert!(!says(&window, "Request access"));
        window.set_showing(Showing::Declined);
        settle();
        assert!(says(&window, "Your request was declined") && says(&window, "Request access"));
    }

    /// Someone just let in, with their profile to set up.
    fn setting_up() -> AppWindow {
        let window = signing_in();
        // All of it has to be in sight: what's scrolled away isn't found.
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        profile::answer(&window);
        let screen = MyProfile::get(&window);
        screen.set_name("Hugo Barros".into());
        window.set_showing(Showing::Profile);
        settle();
        window
    }

    #[test]
    fn only_a_name_is_needed_and_whats_wrong_is_said_beside_it() {
        let window = setting_up();
        let screen = MyProfile::get(&window);
        let went = Rc::new(Cell::new(0));
        let count = went.clone();
        screen.on_go(move || count.set(count.get() + 1));
        for words in [
            "Set up your profile",
            "You can change it at any time.",
            "CZ7Z-YB3S",
        ] {
            assert!(says(&window, words), "{words}");
        }
        assert_eq!(Scene::get(&window).get_place(), Place::Profile);
        press(&window, "Continue");
        assert_eq!(went.get(), 1);
        write(&window, "Name", "H");
        assert!(says(&window, xove_core::rules::NAME_LENGTH));
        press(&window, "Continue");
        write(&window, "Name", "Hugo");
        write(&window, "About", &"a".repeat(161));
        assert!(says(&window, xove_core::rules::ABOUT_LONG));
        press(&window, "Continue");
        assert_eq!(went.get(), 1);
        write(&window, "About", "Mostly racing games.");
        press(&window, "Continue");
        assert_eq!(went.get(), 2);

        // The API says no, and nothing written is lost.
        screen.set_name_failed("Not that name.".into());
        screen.set_failed(profile::NOT_SAVED.into());
        settle();
        assert!(says(&window, "Not that name.") && says(&window, profile::NOT_SAVED));
        write(&window, "Name", "Hugo B");
        assert!(!says(&window, "Not that name."));
        assert_eq!(screen.get_about(), "Mostly racing games.");
        screen.set_saving(true);
        settle();
        press(&window, "Saving");
        assert_eq!(went.get(), 2);
    }

    #[test]
    fn an_account_is_added_and_taken_away() {
        let window = setting_up();
        let screen = MyProfile::get(&window);
        press(&window, "Add an account");
        settle();
        assert!(!says(&window, "Set up your profile"));
        press(&window, "Steam");
        settle();
        press(&window, "Add");
        settle();
        assert!(
            says(&window, xove_core::rules::HANDLE_NEEDED),
            "nothing written yet"
        );
        write(&window, "Your name on Steam", " hugob ");
        write(&window, "Link", "http://steam.example");
        assert!(says(&window, xove_core::rules::LINK_HTTPS));
        press(&window, "Add");
        settle();
        assert!(says(&window, "Link"), "still here");
        write(&window, "Link", "");
        press(&window, "Add");
        settle();
        assert!(says(&window, "Set up your profile") && says(&window, "Steam: hugob"));

        // One of each network.
        press(&window, "Add an account");
        settle();
        let steam = ElementHandle::find_by_accessible_label(&window, "Steam").next();
        assert_eq!(steam.unwrap().accessible_enabled(), Some(false));
        press(&window, "Cancel");
        settle();
        press(&window, "Remove Steam");
        settle();
        assert!(!says(&window, "Steam: hugob"));
        assert_eq!(slint::Model::row_count(&screen.get_accounts()), 0);
    }

    #[test]
    fn the_keyboard_writes_after_the_name_goes_on_and_comes_back() {
        use slint::platform::{Key, WindowEvent};
        let window = setting_up();
        let screen = MyProfile::get(&window);
        let went = Rc::new(Cell::new(0));
        let count = went.clone();
        screen.on_go(move || count.set(count.get() + 1));
        let text: slint::SharedString = "x".into();
        window.window().dispatch_event(WindowEvent::KeyPressed { text });
        assert_eq!(screen.get_name(), "Hugo Barrosx");
        enter(&window);
        assert_eq!(went.get(), 1);
        screen.set_name("H".into());
        enter(&window);
        assert_eq!(went.get(), 1, "not a name");
        let view = window.as_weak();
        PictureEditor::get(&window)
            .on_cancel(move || MyProfile::get(&view.unwrap()).set_view(ProfileView::Form));
        for aside in [ProfileView::Picture, ProfileView::Account] {
            screen.set_view(aside);
            settle();
            strike(&window, Key::Escape);
            settle();
            assert_eq!(screen.get_view(), ProfileView::Form);
        }
    }

    #[test]
    fn eight_accounts_are_as_many_as_there_can_be() {
        let window = setting_up();
        let screen = MyProfile::get(&window);
        for network in 0..8 {
            assert!(says(&window, "Add an account"));
            screen.invoke_add(Account {
                network,
                handle: "hugo".into(),
                url: "".into(),
            });
            settle();
        }
        assert!(!says(&window, "Add an account"));
        // They go on in the next row, inside the column.
        let edges = |name: &str| {
            let found = ElementHandle::find_by_accessible_label(&window, name)
                .next()
                .unwrap();
            (found.absolute_position(), found.size())
        };
        let (first, _) = edges("X: hugo");
        let (last, size) = edges("Steam: hugo");
        assert!(last.y > first.y);
        let (field, width) = edges("Name");
        assert!(last.x + size.width <= field.x + width.width);
    }

    #[test]
    fn the_picture_is_placed_over_a_whole_banner_and_removed_only_when_sure() {
        let window = setting_up();
        let (screen, scene) = (PictureEditor::get(&window), Scene::get(&window));
        let asked: Rc<std::cell::RefCell<Vec<&str>>> = Rc::default();
        let note = |what: &'static str| {
            let asked = asked.clone();
            move || asked.borrow_mut().push(what)
        };
        screen.on_choose(note("choose"));
        screen.on_save(note("save"));
        screen.on_remove(note("remove"));
        let view = window.as_weak();
        screen.on_cancel(move || MyProfile::get(&view.unwrap()).set_view(ProfileView::Form));
        assert_eq!((scene.get_squares(), scene.get_face()), (1.0, 104.0));
        MyProfile::get(&window).set_view(ProfileView::Picture);
        settle();
        assert_eq!((scene.get_squares(), scene.get_face()), (0.0, 150.0));
        // No photo yet: there's one to choose, and nothing to save or remove.
        press(&window, "Choose a picture");
        press(&window, "Save");
        press(&window, "Remove your picture");
        settle();
        assert_eq!(*asked.borrow(), ["choose"]);

        screen.set_photo(slint::Image::from_rgba8_premultiplied(
            slint::SharedPixelBuffer::new(4, 4),
        ));
        screen.set_changed_it(true);
        screen.set_in_use(true);
        screen.set_failed(photo::TOO_BIG.into());
        settle();
        assert!(says(&window, photo::TOO_BIG) && says(&window, "Click and drag to adjust"));
        press(&window, "Save");
        press(&window, "Remove your picture");
        settle();
        assert_eq!(*asked.borrow(), ["choose", "save"], "it asks first");
        press(&window, "Remove");
        settle();
        assert_eq!(*asked.borrow(), ["choose", "save", "remove"]);
        press(&window, "Cancel");
        settle();
        assert!(says(&window, "Set up your profile"));
        assert_eq!((scene.get_squares(), scene.get_face()), (1.0, 104.0));
    }

    #[test]
    fn the_marks_are_in_the_order_of_the_networks() {
        use slint::Model;
        use xove_core::networks::Network;
        let window = signing_in();
        let titles: Vec<_> = Brands::get(&window)
            .get_all()
            .iter()
            .map(|brand| brand.title)
            .collect();
        assert_eq!(titles, Network::ALL.map(Network::title));
    }

    #[test]
    fn enter_presses_what_each_step_is_for() {
        let window = signing_in();
        let asked = Rc::new(Cell::new(0));
        let (google, me) = (asked.clone(), asked.clone());
        window.on_sign_in(move || google.set(google.get() + 1));
        window.on_its_me(move || me.set(me.get() + 10));
        enter(&window);
        assert_eq!(asked.get(), 1);
        window.set_showing(Showing::IsThisYou);
        settle();
        enter(&window);
        assert_eq!(asked.get(), 11);
    }

    /// Each step as it's really drawn, to look at. `XOVE_PICTURES` is a folder that exists.
    #[test]
    #[ignore = "needs a graphics card and a screen, and a folder for the pictures"]
    fn pictures_of_signing_in() {
        use slint::winit_030::winit::platform::windows::EventLoopBuilderExtWindows;
        let Some(folder) = setting("XOVE_PICTURES").map(PathBuf::from) else {
            panic!("XOVE_PICTURES isn't set");
        };
        let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
        events.with_any_thread(true);
        slint::BackendSelector::new()
            .require_d3d()
            .with_winit_event_loop_builder(events)
            .select()
            .unwrap();
        let window = AppWindow::new().unwrap();
        let mut person = hugo();
        let picture = xove_design::drawn(&xove_design::from_code("CZ7ZYB3S")).unwrap();
        let squares = xove_design::whole_banner(&picture).unwrap();
        person.banner = slint::Image::from_rgba8_premultiplied(squares);
        window.set_person(person);
        window.set_email("hugo@example.com".into());
        Joining::get(&window).set_message("Hugo, from the Friday game group.".into());
        let toasts = signing::toasts(&window);
        window.set_seconds(8);
        window.set_in_use(true);
        let _background = xove_design::background_of!(&window);
        let shown = window.as_weak();
        slint::spawn_local(async move {
            let window = shown.unwrap();
            // Some of them by name, instead of all: "profile picture".
            let only = setting("XOVE_PICTURES_ONLY").unwrap_or_default();
            let mine = MyProfile::get(&window);
            profile::answer(&window);
            mine.set_name("Hugo Barros".into());
            // A made up photo, wider than it's tall.
            let made = image::RgbaImage::from_fn(900, 600, |x, y| {
                let far = (f64::from(x) - 420.0).hypot(f64::from(y) - 300.0);
                image::Rgba(if far < 150.0 {
                    [236, 178, 92, 255]
                } else {
                    [(x / 6) as u8, 70 + (y / 8) as u8, 120, 255]
                })
            });
            let photo = photo::points(made.into());
            let size = xove_core::crop::Photo {
                width: 900,
                height: 600,
            };
            let crop = xove_core::crop::Crop {
                x: 160,
                y: 40,
                w: 520,
                h: 520,
            };
            let face = photo::cut(&photo, size, crop).unwrap();
            let [face, photo] = [face, photo].map(slint::Image::from_rgba8_premultiplied);
            let editor = PictureEditor::get(&window);
            let view = size.view(crop);
            let [width, height] = size.drawn(view.zoom).map(|side| side as f32);
            let part = |at: f64| (at / xove_core::crop::FRAME) as f32;
            editor.set_placed(Placed {
                width,
                height,
                x: part(view.x),
                y: part(view.y),
            });
            editor.set_zoom(view.zoom as f32);
            editor.set_most(size.most() as f32);
            editor.set_recent(slint::ModelRc::new(slint::VecModel::from(vec![
                RecentPhoto {
                    picture: face.clone(),
                    chosen: true,
                },
                RecentPhoto {
                    picture: photo.clone(),
                    chosen: false,
                },
            ])));
            let wait = |millis| {
                let (tell, told) = tokio::sync::oneshot::channel();
                slint::Timer::single_shot(Duration::from_millis(millis), move || {
                    let _ = tell.send(());
                });
                told
            };
            for (size, [wide, tall]) in [
                ("full-hd", [1920.0, 1080.0]),
                ("smallest", [1280.0, 720.0]),
                ("large", [2560.0, 1360.0]),
            ] {
                let scale = window.window().scale_factor();
                window.window().set_size(slint::PhysicalSize::new(
                    (wide * scale) as u32,
                    (tall * scale) as u32,
                ));
                for (name, showing, view) in [
                    ("opening", Showing::Opening, ProfileView::Form),
                    ("sign-in", Showing::SignIn, ProfileView::Form),
                    ("browser", Showing::Browser, ProfileView::Form),
                    ("is-this-you", Showing::IsThisYou, ProfileView::Form),
                    ("ask", Showing::Ask, ProfileView::Form),
                    ("pending", Showing::Pending, ProfileView::Form),
                    ("failed", Showing::SignIn, ProfileView::Form),
                    ("stopped", Showing::NoConnection, ProfileView::Form),
                    ("profile", Showing::Profile, ProfileView::Form),
                    ("picture-none", Showing::Profile, ProfileView::Picture),
                    ("picture", Showing::Profile, ProfileView::Picture),
                    ("account", Showing::Profile, ProfileView::Account),
                    ("profile-filled", Showing::Profile, ProfileView::Form),
                    ("melting", Showing::Profile, ProfileView::Picture),
                ] {
                    if !only.is_empty() && !only.split(' ').any(|wanted| wanted == name) {
                        continue;
                    }
                    // The profile as it starts, or with everything in it.
                    let mut person = window.get_person();
                    let filled = matches!(name, "picture" | "account" | "profile-filled" | "melting");
                    person.picture = if filled {
                        face.clone()
                    } else {
                        slint::Image::default()
                    };
                    window.set_person(person);
                    mine.set_has_photo(filled);
                    mine.set_view(view);
                    let editor = PictureEditor::get(&window);
                    editor.set_photo(if filled {
                        photo.clone()
                    } else {
                        slint::Image::default()
                    });
                    editor.set_changed_it(filled);
                    editor.set_in_use(filled);
                    mine.set_accounts(slint::ModelRc::default());
                    if name == "profile-filled" {
                        mine.set_about("Mostly racing games, sometimes a film.".into());
                        for (network, handle) in [(10, "hugo.b"), (5, "hugob"), (6, "Hugo B")] {
                            mine.invoke_add(Account {
                                network,
                                handle: handle.into(),
                                url: "".into(),
                            });
                        }
                    }
                    window.set_been_here(name == "failed");
                    if name == "failed" {
                        toasts.bad(signing::words_for(sign_in::Failed::NotCompleted));
                    }
                    window.set_showing(showing);
                    let _ = wait(match name {
                        "browser" => 3800,
                        // Halfway from squares to the whole banner.
                        "melting" => 380,
                        _ => 1300,
                    })
                    .await;
                    let picture = window.window().take_snapshot().unwrap();
                    image::save_buffer(
                        folder.join(format!("{name}-{size}.png")),
                        picture.as_bytes(),
                        picture.width(),
                        picture.height(),
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                    toasts.dismiss();
                }
            }
            let _ = slint::quit_event_loop();
        })
        .unwrap();
        window.show().unwrap();
        slint::run_event_loop().unwrap();
    }
}
