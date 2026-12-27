//! Xovê for Windows. For now, its window says what the app knows, in plain text.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod browser;
mod crash;
mod frame;
mod join;
mod link;
mod one;
mod opening;
mod person;
mod place;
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
    let ready = signing::connect(&window, &work, &api, &core, &desk, to_do, mine);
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
        use slint::platform::{Key, WindowEvent};
        let text: slint::SharedString = Key::Return.into();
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
        // It's in the middle of what's under the bar. The banner starts this much over the face, in a window this small.
        let (banner, foot) = (
            edges("Hugo Barros").0 - 78.0 * 2.0 / 3.0,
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
        let squares = xove_design::banner_squares(&picture).unwrap();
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
                for (name, showing) in [
                    ("opening", Showing::Opening),
                    ("sign-in", Showing::SignIn),
                    ("browser", Showing::Browser),
                    ("is-this-you", Showing::IsThisYou),
                    ("ask", Showing::Ask),
                    ("pending", Showing::Pending),
                    ("failed", Showing::SignIn),
                    ("stopped", Showing::NoConnection),
                ] {
                    window.set_been_here(name == "failed");
                    if name == "failed" {
                        toasts.bad(signing::words_for(sign_in::Failed::NotCompleted));
                    }
                    window.set_showing(showing);
                    let _ = wait(if showing == Showing::Browser { 3800 } else { 1300 }).await;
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
