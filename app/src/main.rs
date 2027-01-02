//! Xovê for Windows. For now, its window says what the app knows, in plain text.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod admin;
mod asks;
mod awake;
mod banner;
mod browser;
mod card;
mod choose_file;
mod clock;
mod codes;
mod crash;
mod drawing;
#[cfg(test)]
mod e2e_design;
#[cfg(test)]
mod e2e_first;
#[cfg(test)]
mod e2e_home;
#[cfg(test)]
mod e2e_over;
#[cfg(test)]
mod e2e_over_mine;
#[cfg(test)]
mod e2e_people;
#[cfg(test)]
mod e2e_pip;
#[cfg(test)]
mod e2e_rooms;
#[cfg(test)]
mod e2e_row;
#[cfg(test)]
mod e2e_smooth;
#[cfg(test)]
mod e2e_stage;
#[cfg(test)]
mod e2e_watchers;
mod earlier;
mod emojis;
mod frame;
mod gate;
mod invites;
mod join;
mod link;
mod log;
#[cfg(test)]
mod made_up;
mod moderate;
mod one;
mod opening;
mod over;
mod person;
mod photo;
mod picture;
mod pictures;
mod place;
mod placing;
mod profile;
mod profile_page;
mod restricted;
mod room;
mod room_picture;
mod room_settings;
mod rooms;
mod rows;
mod saved;
mod settings;
mod sharing;
mod signing;
mod sleep;
mod stills;
mod streams;
mod trail;
mod tray;
mod update;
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
    time::{Duration, SystemTime},
};
use streams::{Feeds, Screen, Wanted};
use video::Pass;
use watch::Stage;
use window::Opens;
use xove_core::{
    addresses::{Addresses, link_of},
    api::Api,
    live::{self, Core},
    log::Entry as Logged,
    now::Now,
    room::Code,
    sign_in,
    status::{self, Video},
    talk::say_last,
    update::Updater,
    version::{self, Standing},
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
const LEAVING: Duration = Duration::from_secs(2);

fn setting(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?.trim().to_owned();
    (!value.is_empty()).then_some(value)
}

fn main() -> Result<(), Box<dyn Error>> {
    watch::end_with_any_error();
    // The one that records for a Xovê that shares does only that.
    xove_share::record_if_asked();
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
    // Or for someone who signed in to Windows, and so for nobody who asked for Xovê's window.
    let in_tray = tray::given();
    let given = linked.as_ref().map(|linked| &linked.api).or(in_tray.as_ref());
    let addresses = Addresses::from_settings(|name| match given {
        Some(api) if name == "XOVE_API_URL" => Some(api.clone()),
        _ => setting(name),
    })?;
    // Each server's Xovê is a program of its own: two of them can be open side by side.
    let host = addresses.api.host_str().unwrap_or("Xovê");
    let name = addresses
        .api
        .port()
        .map_or(host.to_owned(), |port| format!("{host}:{port}"));
    let folder = setting("LOCALAPPDATA").map(|local| place::folder(Path::new(&local), &name));
    if let Some(folder) = &folder {
        log::keep_in(folder);
    }
    if let Some(ended) = &ended {
        log::note(ended.crash.entry());
    }
    if let (Some(ended), Some(folder)) = (&ended, &folder)
        && let Err(error) = ended.crash.write(&folder.join(crash::FILE))
    {
        eprintln!("The crash wasn't saved: {error}");
    }
    // It's in the file, and that's all.
    if ended.as_ref().is_some_and(|ended| ended.was_closed) {
        log::written();
        return Ok(());
    }
    let only = match one::first(&name, in_tray.is_none()) {
        Ok(Some(only)) => Some(only),
        Ok(None) => {
            if let Some(linked) = &linked
                && let Err(error) = link::hand_over(&name, &linked.link)
            {
                eprintln!("The open Xovê didn't take the link: {error}");
            }
            println!("Xovê is already open.");
            return Ok(());
        }
        // Two windows are better than none.
        Err(error) => {
            eprintln!("Can't tell if Xovê is already open: {error}");
            None
        }
    };
    log::note(Logged::Opened {
        version: env!("CARGO_PKG_VERSION"),
        again: ended.is_some(),
    });
    log::describe_this_pc();
    let session = folder.as_ref().map(|folder| folder.join("session"));
    let place = folder.map(|folder| folder.join("window.json"));
    let how = match &ended {
        None if in_tray.is_some() => Opens::InTray,
        None => Opens::AsUsual,
        // A second crash in a row is always said in a window.
        Some(ended) if ended.was_in_tray && ended.again => Opens::Minimized,
        Some(ended) if ended.was_in_tray => Opens::InTray,
        Some(ended) if ended.was_minimized => Opens::Minimized,
        Some(ended) if ended.was_in_front => Opens::InFront,
        Some(_) => Opens::Behind,
    };
    let had_card = ended.as_ref().is_some_and(|ended| ended.had_card);
    let (restarted, again) = (ended.is_some(), ended.as_ref().is_some_and(|ended| ended.again));
    let (crash, back_to) = ended.map_or((None, None), |ended| (Some(ended.crash), ended.back_to));
    let back_to = back_to.or_else(watch::Back::given);
    if let Some(crash) = crash.filter(|_| again) {
        window::pick_drawing(how, had_card)?;
        return crash_screen(only, place, how, name, addresses.api.as_str(), back_to, crash);
    }
    // After a crash it opens again by itself. It only says that my share ended, if there was one: the rest is in the file.
    let api = Api::new(&addresses)?.knows_the_time(clock::ahead);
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
    watch::going_back(back_to.as_ref());
    watch::crash_on_purpose(if restarted { Stage::Restarted } else { Stage::First });
    // To the person it's a crash too: the window is gone. The screen's driver can cause it.
    let mine = signing::Mine {
        name,
        scheme,
        session,
        link: linked.map(|linked| linked.link),
    };
    window::pick_drawing(how, had_card)
        .map_err(Into::into)
        .and_then(|()| app(&addresses, api, only, place, how, mine, back_to))
        .or_else(|error| watch::failed(&*error))
}

/// After a second crash in a row: a window that says so and waits, and nothing else.
fn crash_screen(
    only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
    name: String,
    api: &str,
    back_to: Option<watch::Back>,
    crash: crash::Crash,
) -> Result<(), Box<dyn Error>> {
    let window = AppWindow::new()?;
    window.set_showing(Showing::Crashed);
    copies_the_crash(&window, place.as_deref().and_then(Path::parent), crash);
    let again = Rc::new(Cell::new(false));
    let asked = again.clone();
    window.on_reopen(move || {
        asked.set(true);
        let _ = slint::quit_event_loop();
    });
    // A link followed meanwhile waits for the Xovê that opens after this one.
    let work = tokio::runtime::Runtime::new()?;
    let (keep, kept) = tokio::sync::watch::channel(String::new());
    work.spawn(async move {
        let listened = link::listen(name, move |link| {
            keep.send_replace(link);
        });
        if let Err(error) = listened.await {
            eprintln!("Links aren't heard: {error}");
        }
    });
    watch::crash_on_purpose(Stage::CrashScreen);
    show(&window, only, place, how, None)?;
    work.shutdown_background();
    if again.get() {
        let link = kept.borrow().clone();
        // A link says where to go now, and the room is where I was.
        let given = if link.is_empty() {
            back_to.map(|back| back.handed())
        } else {
            Some(link::handed(api, &link))
        };
        watch::reopen(given.as_ref().map_or(&[], |given| given.as_slice()))?;
    }
    Ok(())
}

/// The crash and the log around it, for whoever presses "Copy the crash log". They're read away from the window.
fn copies_the_crash(window: &AppWindow, folder: Option<&Path>, crash: crash::Crash) {
    let (here, folder) = (window.as_weak(), folder.map(Path::to_owned));
    let crash = std::sync::Arc::new(crash);
    window.on_asks_for_crash_log(move || {
        let (here, folder, crash) = (here.clone(), folder.clone(), crash.clone());
        std::thread::spawn(move || {
            let words = crash.copied(folder.as_deref());
            let _ = here.upgrade_in_event_loop(move |window| {
                let turn = window.get_crash_log().turn.wrapping_add(1);
                window.set_crash_log(Copies {
                    turn,
                    words: words.into(),
                });
            });
        });
    });
}

/// "Crash logs" in Settings, once Xovê crashed on this PC. A crash ends it, so there's no new one while it's open.
fn has_crash_logs(window: &AppWindow, folder: Option<&Path>, opens: impl Fn(&Path) + 'static) {
    let Some((folder, crashed)) =
        folder.and_then(|folder| Some((folder.to_owned(), crash::last_was(folder)?)))
    else {
        return;
    };
    let page = ThisComputer::get(window);
    page.set_crashed(crashed.into());
    let (here, from) = (window.as_weak(), folder.clone());
    page.on_asks_for_crash_log(move || {
        let (here, folder) = (here.clone(), from.clone());
        std::thread::spawn(move || {
            let words = crash::copied(&folder);
            let _ = here.upgrade_in_event_loop(move |window| {
                let page = ThisComputer::get(&window);
                match words {
                    Some(words) => page.set_crash_log(Copies {
                        turn: page.get_crash_log().turn.wrapping_add(1),
                        words: words.into(),
                    }),
                    // Someone took the file away.
                    None => page.set_crashed("".into()),
                }
            });
        });
    });
    page.on_open_log_folder(move || opens(&folder));
}

/// The window, until it's closed. From then on, opening Xovê opens a new one.
fn show(
    window: &AppWindow,
    mut only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
    videos: Option<&Screen>,
) -> Result<(), Box<dyn Error>> {
    window::open(window, place, how, videos)?;
    let shown = window.as_weak();
    if let Some(only) = &mut only {
        only.listen(move || {
            let _ = shown.upgrade_in_event_loop(|window| window::come_forward(&window));
        });
    }
    // Closing the window doesn't end Xovê by itself: whoever closes it says when it does.
    Ok(slint::run_event_loop_until_quit()?)
}

fn app(
    addresses: &Addresses,
    api: Api,
    only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
    mine: signing::Mine,
    back_to: Option<watch::Back>,
) -> Result<(), Box<dyn Error>> {
    let folder = place.as_deref().and_then(Path::parent).map(Path::to_owned);
    let kept = tray::Kept::of(folder.as_deref());
    let (core, following) = live::start_after(api.clone(), kept.is_long_ago(SystemTime::now()));

    let window = AppWindow::new()?;
    let asks = core.clone();
    window.on_try_now(move || asks.try_now());
    has_crash_logs(&window, folder.as_deref(), browser::open_folder);

    let work = tokio::runtime::Runtime::new()?;
    work.spawn(following);
    let sleeps = core.clone();
    if let Err(error) = sleep::follow(move |does| {
        sleeps.slept();
        log::note(match does {
            sleep::Does::Sleeps => Logged::Sleeps,
            sleep::Does::Wakes => Logged::Wakes,
        });
    }) {
        eprintln!("Windows won't say when the PC sleeps: {error}");
    }
    work.spawn(show_now(core.now(), window.as_weak()));
    let (standing, asking) = version::start(api.clone(), core.now());
    work.spawn(asking);
    work.spawn(show_version(standing.clone()));
    // Nothing updates Xovê yet, so nothing in the window offers it.
    let updater = Updater::new(None);
    update::connect(&window, &updater);
    let shown = window.as_weak();
    let (desk, to_do, signing) = sign_in::start(api.clone(), core.clone(), mine.scheme.into());
    work.spawn(signing);
    codes::connect(&window);
    join::connect(&window, work.handle(), &api, &core);
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let (wants, wanted) = tokio::sync::watch::channel(Wanted::default());
    let inside = room::connect(&window, work.handle(), &api, &core, &screen, wants);
    inside.shows_who_speaks(&feeds);
    inside.keeps(
        place
            .as_ref()
            .map(|place| place.with_file_name("multi-view.json")),
    );
    // Drawn by the processor, a window as big as the screen would hold everything up, and isn't see-through.
    if xove_design::has_graphics_card() {
        inside.may_go_over(over::Desk::Windows);
    }
    let watching = video::Watching {
        wanted,
        feeds: feeds.clone(),
    };
    let stills = stills::connect(&window, work.handle(), &api, &core);
    rooms::connect(&window, work.handle(), &api, &core, &inside, stills);
    // With its window closed it doesn't go back into a room: nobody is there, and nothing of theirs goes out any more.
    let (back_to, lost) = match back_to {
        Some(back) if how == Opens::InTray => (None, back.shared),
        back_to => (back_to, false),
    };
    slint::spawn_local(rooms::stays_known(core.clone(), window.as_weak(), back_to))?;
    let toasts = signing::toasts(&window);
    room_settings::connect(&window, work.handle(), &api, &core, &toasts);
    let read = card::connect(&window, work.handle(), &api, core.now(), &toasts);
    asks::connect(&window, work.handle(), &api, &core, &toasts);
    earlier::connect(&window, work.handle(), &api, &core);
    invites::connect(&window, work.handle(), &api, &core, &toasts);
    admin::connect(&window, work.handle(), &api, &core, &toasts);
    gate::connect(&window, work.handle(), &api, &core, &toasts);
    moderate::connect(&window, work.handle(), &api, &core, &toasts, &feeds);
    let (lend, joined) = tokio::sync::watch::channel(None);
    let video = sharing::Video {
        joined,
        feeds,
        cameras: std::sync::Arc::new(xove_share::WindowsCameras),
        hears: std::sync::Arc::new(|| {
            let heard = xove_share::apps_heard();
            heard
                .inspect_err(|error| eprintln!("The apps that can be heard aren't known: {error:#}"))
                .ok()
        }),
    };
    let controls = sharing::connect(
        &window,
        work.handle(),
        &api,
        &core,
        video,
        &toasts,
        folder.clone(),
    );
    let (updates, updating) = xove_core::update::start(&updater, standing.clone(), controls.is_sharing());
    work.spawn(updating);
    let starts = watch::this_program()
        .ok()
        .map(|program| tray::Starts::new(tray::Registry, &program, &mine.name, addresses.api.as_str()));
    let ways = tray::Ways {
        icon: Box::new(tray::windows),
        kept,
        chosen: tray::Chosen::of(folder.as_deref()),
        allows: tray::Allows::windows(),
        starts,
        clock: SystemTime::now,
        see_through: xove_design::has_graphics_card(),
    };
    let reaches = tray::Reaches {
        work: work.handle(),
        api: &api,
        core: &core,
        inside: &inside,
    };
    let tray = tray::connect(&window, reaches, &controls, standing, ways)?;
    if lost {
        tray.says_it_was_lost();
    }
    inside.has_controls(controls);
    emojis::connect(&window);
    room::chat::connect(
        &window,
        work.handle(),
        &api,
        &core,
        room::chat::Hears::of(&core),
        &inside,
        &toasts,
    );
    let form = profile::Form::new(api.clone());
    profile::connect(&window, work.handle(), &form, &core);
    let desk_of_images = picture::connect(&window, work.handle(), &api, &core, &toasts);
    let banners = banner::connect(&window, &desk_of_images);
    let around = profile_page::Around {
        read,
        desk_of_images,
        banners,
        toasts: toasts.clone(),
        news: core.now(),
    };
    profile_page::connect(&window, work.handle(), &api, &core, around);
    let ready = signing::connect(&window, &work, &api, &core, &desk, to_do, mine, form, toasts);
    work.spawn(opening::follow(
        core.now(),
        desk.step(),
        ready,
        updates,
        move |showing, seconds, update| {
            let _ = shown.upgrade_in_event_loop(move |window| {
                window.set_seconds(seconds.map_or(-1, |seconds| seconds as i32));
                update::show(&window, showing, update);
            });
        },
    ));
    let (close, closing) = tokio::sync::watch::channel(false);
    let (leaving, last) = (core.clone(), api.clone());
    let video = match setting("XOVE_LIVEKIT_TOKEN") {
        Some(token) => {
            let address = addresses.livekit.to_string();
            let mut show = show_video(window.as_weak(), None);
            // Not mine as far as the API knows, so the core isn't told of it.
            let tell = move |video, _| show(video);
            work.spawn(async move {
                let pass = Pass::Test { address, token };
                video::stay_connected(pass, watching, &lend, closed(closing), tell).await;
            })
        }
        None => work.spawn(video_with_seat(
            api,
            core,
            watching,
            lend,
            closing,
            window.as_weak(),
        )),
    };

    awake::start();
    let shown = show(&window, only, place, how, Some(&screen));
    awake::ends();
    tray.goes();
    shown?;
    watch::closed();
    // The video server is told we left, instead of finding out by itself.
    let _ = close.send(true);
    // And the API of a sign out that was just asked, or for how long I talked since it last heard.
    let talk = leaving.talk();
    let left = async { tokio::join!(video, leaving.settled(), say_last(&last, &talk)) };
    let _ = work.block_on(async { tokio::time::timeout(LEAVING, left).await });
    work.shutdown_background();
    log::note(Logged::Closed);
    log::written();
    Ok(())
}

async fn closed(mut closing: tokio::sync::watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

async fn show_now(mut news: tokio::sync::watch::Receiver<Now>, window: Weak<AppWindow>) {
    let mut last: [String; 5] = Default::default();
    let mut link = None;
    loop {
        let now = news.borrow_and_update().clone();
        if link.replace(now.link) != Some(now.link) {
            log::note(Logged::Api(now.link));
        }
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
            let email = now.me.as_ref().map_or("", |me| me.email.as_str());
            join::for_whom(&w, email);
            w.set_email(email.into());
        });
        if news.changed().await.is_err() {
            return;
        }
    }
}

/// Only in the terminal. What a person whose version is too old sees is `update::show`'s.
async fn show_version(mut standing: tokio::sync::watch::Receiver<Standing>) {
    let mut last = String::new();
    loop {
        let line = status::version_line(*standing.borrow_and_update());
        log("Version", &line, &mut last);
        if standing.changed().await.is_err() {
            return;
        }
    }
}

/// In the video of the room I chose here, while I have a seat in it; out of it otherwise.
async fn video_with_seat(
    api: Api,
    core: Core,
    watching: video::Watching,
    lend: tokio::sync::watch::Sender<Option<sharing::Joined>>,
    closing: tokio::sync::watch::Receiver<bool>,
    window: Weak<AppWindow>,
) {
    let mut news = core.now();
    loop {
        let room = tokio::select! {
            seated = news.wait_for(|now| now.seated_in().is_some()) => match seated {
                Ok(now) => now.seated_in().cloned().unwrap_or_default(),
                Err(_) => return,
            },
            () = closed(closing.clone()) => return,
        };
        let mut show = show_video(window.clone(), Some(room.clone()));
        let there = |now: &Now| now.seated_in() == Some(&room);
        let mut until = news.clone();
        let left = async {
            tokio::select! {
                _ = until.wait_for(|now| !there(now)) => {}
                () = closed(closing.clone()) => {}
            }
        };
        let mut last = Video::Connecting;
        let tell = |video: Video, connection| {
            core.video(room.clone(), connection);
            last = video.clone();
            show(video);
        };
        video::stay_connected(
            Pass::Seat(api.clone(), core.clone(), room.clone()),
            watching.clone(),
            &lend,
            left,
            tell,
        )
        .await;
        if last != Video::TakenOver {
            core.video(room.clone(), None);
            show(Video::NotInRoom);
        }
        // It ended by itself: the core has been told why, and says when it's over.
        tokio::select! {
            gone = news.wait_for(|now| !there(now)) => if gone.is_err() { return },
            () = closed(closing.clone()) => return,
        }
    }
}

/// Without a room, it's the one of a test token.
fn show_video(window: Weak<AppWindow>, room: Option<Code>) -> impl FnMut(Video) {
    let mut last = String::new();
    move |video| {
        let line = status::video_line(&video);
        if line != last {
            log::note(Logged::Video((&video).into()));
        }
        log("Video server", &line, &mut last);
        let room = room.clone();
        let _ = window.upgrade_in_event_loop(move |window| room::say_video(&window, room.as_deref(), &video));
    }
}

#[cfg(test)]
pub mod tests {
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
            assert!(!says(&window, "Connection lost") && !says(&window, "Try again"));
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
                ["Connection lost", "Retrying in 8 s.", "Try again"],
            ),
            (
                Showing::NoConnection,
                -1,
                ["Connection lost", "Connecting", "Try again"],
            ),
            (
                Showing::TooMany,
                3,
                [
                    "Too many open",
                    "Close Xovê on another device. Retrying in 3 s.",
                    "Try again",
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
        codes::connect(&window);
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
        assert!(!says(&window, "Is this you?") && says(&window, "Home"));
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
        // Before it's long enough for other words to come.
        (0..6).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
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
        window.set_me("Hugo".into());
        press(&window, "Hugo");
        settle();
        press(&window, "Sign out");
        settle();
        assert_eq!(asked.borrow().len(), 5, "it asks first");
        press(&window, "Sign out");
        settle();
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
        joining.on_send(move |message, invite| note.borrow_mut().push(format!("{message}{invite}")));
        window.set_showing(Showing::Ask);
        settle();
        for words in [
            "Ask to join Xovê",
            "An admin will review your request.",
            "Signed in as hugo@example.com",
            "Use another account",
        ] {
            assert!(says(&window, words), "{words}");
        }
        press(&window, "Ask to join");
        write(&window, "Message", &"a".repeat(501));
        assert!(says(&window, xove_core::rules::MESSAGE_LONG));
        press(&window, "Ask to join");
        write(&window, "Message", "from the Friday group");
        assert!(!says(&window, xove_core::rules::MESSAGE_LONG));
        press(&window, "Ask to join");
        assert_eq!(*asked.borrow(), ["", "from the Friday group"]);

        // Half an invite is a mistake, and a pasted link is a whole one.
        write(&window, "Invite code", "K7Q2");
        press(&window, "Ask to join");
        assert_eq!(asked.borrow().len(), 2);
        write(&window, "Invite code", "https://xove.app/i/K7Q2-PX9M");
        press(&window, "Ask to join");
        assert_eq!(asked.borrow_mut().pop().unwrap(), "from the Friday groupK7Q2PX9M");

        joining.set_sending(true);
        settle();
        press(&window, "Sending");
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
        assert!(!says(&window, "Ask to join"));
        window.set_showing(Showing::Declined);
        settle();
        assert!(says(&window, "Your request was declined") && says(&window, "Ask to join"));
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

    fn png(colour: [u8; 4]) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(600, 300, image::Rgba(colour))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    /// Run by `made_up`, with the window alive.
    pub fn my_banner_and_my_picture_are_changed_saved_and_removed() {
        use made_up::{Answer, until};
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        let work = tokio::runtime::Runtime::new().unwrap();
        let _here = work.enter();
        // The look isn't taken while this is so.
        static REFUSES: AtomicBool = AtomicBool::new(false);
        const COLOURS: &str = r##""bannerColours":{"type":"spots","colours":[{"colour":"#102030","x":10,"y":20,"strength":30}]}"##;
        static BANNER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        *BANNER.lock().unwrap() = format!(r#""banner":"/api/b","bannerShows":"image",{COLOURS}"#);
        let (api, changes) = made_up::api(|what| match what {
            "GET /api/me" => Answer::ok(format!(
                r#"{{"code":"CZ7ZYB3S","name":"Hugo","picture":"/api/p","status":"MEMBER","setUp":true,{}}}"#,
                BANNER.lock().unwrap()
            )),
            "GET /api/me/picture/recent" | "GET /api/me/banner/recent" => Answer::ok(
                r#"[{"code":"R1","width":600,"height":300,"crop":{"x":0,"y":0,"w":300,"h":100},"inUse":true,
                    "original":"/api/o1","cut":"/api/c1"},
                    {"code":"R2","width":600,"height":300,"crop":{"x":30,"y":30,"w":300,"h":100},"inUse":false,
                    "original":"/api/o1","cut":"/api/broken"}]"#,
            ),
            "GET /api/o1" | "GET /api/c1" => Answer::ok(png([200, 0, 0, 255])),
            "PUT /api/me/banner-look" if REFUSES.load(SeqCst) => Answer::no(503),
            what if !what.starts_with("GET") => {
                let mut banner = BANNER.lock().unwrap();
                match what {
                    "PUT /api/me/banner/crop" => {
                        *banner = format!(r#""banner":"/api/b2","bannerShows":"image",{COLOURS}"#)
                    }
                    "PUT /api/me/banner-look" => {
                        *banner = format!(
                            r#""banner":"/api/b2","bannerShows":"colours","bannerPixels":true,{}"#,
                            COLOURS.replace("#102030", "#ff0000")
                        );
                    }
                    _ => {}
                }
                Answer::ok(format!(r#"{{"profile":{{"name":"Hugo",{banner}}}}}"#))
            }
            _ => Answer::no(404),
        });
        let (core, following) = live::start(api.clone());
        work.spawn(following);
        let window = AppWindow::new().unwrap();
        let desk = picture::connect(&window, work.handle(), &api, &core, &signing::toasts(&window));
        banner::connect(&window, &desk);
        let shown = window.as_weak();
        let now = core.now();
        let test = async move {
            let window = shown.unwrap();
            let (mine, images, editor) = (
                MyProfile::get(&window),
                PictureEditor::get(&window),
                BannerEditor::get(&window),
            );
            let sent = || -> Vec<(String, String)> {
                changes
                    .lock()
                    .unwrap()
                    .drain(..)
                    .map(|one| (one.what, one.body))
                    .collect()
            };
            let ready = |images: &PictureEditor| !images.get_busy();
            until("who I am", || now.borrow().me.is_some()).await;

            // It opens on the image in use, where it was left, and another that can't be seen is still there.
            mine.invoke_change_banner();
            assert_eq!(mine.get_view(), ProfileView::Banner);
            until("the image", || ready(&images)).await;
            assert_eq!(editor.get_tab(), BannerTab::Image);
            assert_eq!(slint::Model::row_count(&images.get_recent()), 2);
            assert!(images.get_photo().size().width > 0 && !editor.get_can_save());
            assert_eq!(images.get_failed(), "");

            // Moved, and then the colours instead: the image goes first, and the look can fail.
            images.invoke_moved(-0.1, 0.0);
            assert!(editor.get_can_save());
            editor.invoke_show_tab(BannerTab::Colours);
            editor.invoke_typed(0, "#FF0000".into());
            editor.set_pixels(true);
            editor.invoke_pixels_changed();
            REFUSES.store(true, SeqCst);
            editor.invoke_save();
            until("the no", || !images.get_failed().is_empty()).await;
            assert!(ready(&images));
            assert_eq!(mine.get_view(), ProfileView::Banner);
            let first = sent();
            let asked: Vec<_> = first.iter().map(|(what, _)| what.as_str()).collect();
            assert_eq!(asked, ["PUT /api/me/banner/crop", "PUT /api/me/banner-look"]);
            // What the API took already shows, whatever comes next.
            assert_eq!(mine.get_banner_kind(), BannerKind::Image);
            let kept = || now.borrow().me.as_ref().unwrap().banner.clone();
            until("it's told", || kept().picture.as_deref() == Some("/api/b2")).await;
            // The next try sends only what's missing.
            REFUSES.store(false, SeqCst);
            editor.invoke_save();
            until("it's saved", || mine.get_view() == ProfileView::Form).await;
            let second = sent();
            assert_eq!(second.len(), 1);
            assert_eq!(second[0], first[1]);
            for part in [
                r#""shows":"colours""#,
                r##""colour":"#ff0000""##,
                r#""pixels":true"#,
            ] {
                assert!(second[0].1.contains(part), "{part}");
            }
            assert_eq!(mine.get_banner_kind(), BannerKind::Colours);
            assert_eq!(window.get_person().banner, editor.get_shown());

            until("it's told again", || kept().pixels).await;

            // Opened again, it's as it was saved. Left, nothing of it stays.
            mine.invoke_change_banner();
            until("the images", || ready(&images)).await;
            assert!(editor.get_tab() == BannerTab::Colours && editor.get_pixels() && !editor.get_can_save());
            editor.invoke_roll();
            assert!(editor.get_can_save());
            images.invoke_cancel();
            assert_ne!(window.get_person().banner, editor.get_shown());
            assert!(sent().is_empty());

            // My picture: once it's removed, the same one can be chosen again.
            mine.set_has_photo(true);
            mine.invoke_place_picture();
            until("the picture", || ready(&images)).await;
            assert!(!images.get_changed_it() && !images.get_for_banner());
            images.invoke_remove();
            until("it's gone", || !mine.get_has_photo() && ready(&images)).await;
            assert!(!images.get_in_use());
            images.invoke_pick(1);
            until("the other one", || ready(&images)).await;
            assert!(images.get_changed_it());
            // Left while it saves: what comes later changes nothing.
            images.invoke_save();
            images.invoke_cancel();
            mine.invoke_place_picture();
            until("the picture again", || ready(&images)).await;
            assert!(!mine.get_has_photo());
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
        work.shutdown_background();
    }

    #[test]
    fn the_banner_is_changed_on_itself_and_shows_its_pixels_only_when_theyre_on() {
        let window = setting_up();
        let (editor, scene) = (BannerEditor::get(&window), Scene::get(&window));
        assert!(says(&window, "Keep the pixel effect by turning it on in Banner."));
        let went = Rc::new(Cell::new(0));
        let count = went.clone();
        MyProfile::get(&window).on_change_banner(move || count.set(count.get() + 1));
        press(&window, "Banner");
        assert_eq!(went.get(), 1);
        editor.set_colours(slint::ModelRc::new(slint::VecModel::from(vec![
            BannerColour::default();
            3
        ])));
        editor.set_count_at(1);
        MyProfile::get(&window).set_view(ProfileView::Banner);
        settle();
        assert_eq!((scene.get_squares(), scene.get_face()), (0.0, 64.0));
        // Only what's on the banner is there to change.
        assert!(says(&window, "Keep colour 2") && !says(&window, "Keep colour 3"));
        assert!(says(&window, "Colour 2's place") && !says(&window, "Colour 3's place"));
        press(&window, "Pixel effect");
        settle();
        assert_eq!(scene.get_squares(), 1.0);
        editor.set_tab(BannerTab::Image);
        settle();
        assert!(says(&window, "No picture yet") && says(&window, "Choose"));
        assert!(!says(&window, "Keep colour 2") && !says(&window, "Colour 2's place"));
        PictureEditor::get(&window).set_in_use(true);
        PictureEditor::get(&window).set_for_banner(true);
        press(&window, "Remove your banner");
        settle();
        assert!(says(&window, "Remove your banner?"));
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
        codes::connect(&window);
        Joining::get(&window).set_invite("K7Q2PX9M".into());
        let toasts = signing::toasts(&window);
        window.set_seconds(8);
        window.set_in_use(true);
        let _background = xove_design::background_of!(&window);
        // My banner's own screen is the real one, over a made-up API.
        let work = tokio::runtime::Runtime::new().unwrap();
        let _here = work.enter();
        let hills = image::RgbImage::from_fn(1500, 900, |x, y| {
            let (x, y) = (f64::from(x), f64::from(y));
            let line =
                |at: f64, tall: f64, wide: f64| at + tall * (x / wide).sin() + tall * (x / wide / 2.7).cos();
            let sun = (x - 1050.0).hypot(y - 330.0) < 60.0;
            image::Rgb(if y > line(640.0, 45.0, 90.0) {
                [24, 26, 60]
            } else if y > line(520.0, 50.0, 130.0) {
                [74, 58, 122]
            } else if sun {
                [255, 226, 170]
            } else {
                [230 - (y / 9.0) as u8, 90 + (y / 6.0) as u8, 130]
            })
        });
        let mut photo = std::io::Cursor::new(Vec::new());
        hills.write_to(&mut photo, image::ImageFormat::Jpeg).unwrap();
        let photo = photo.into_inner();
        let (api, _) = made_up::api(move |what| match what {
            "GET /api/me" => made_up::Answer::ok(
                r#"{"code":"CZ7ZYB3S","name":"Hugo","picture":null,"status":"MEMBER","setUp":true,"banner":"/api/b"}"#,
            ),
            "GET /api/me/banner/recent" => made_up::Answer::ok(
                r#"[{"code":"R1","width":1500,"height":900,"crop":{"x":150,"y":200,"w":1200,"h":400},"inUse":true,
                    "original":"/api/o1","cut":"/api/o1"}]"#,
            ),
            "GET /api/o1" => made_up::Answer::ok(photo.clone()),
            _ => made_up::Answer::no(404),
        });
        let (core, following) = live::start(api.clone());
        work.spawn(following);
        banner::connect(
            &window,
            &picture::connect(&window, work.handle(), &api, &core, &signing::toasts(&window)),
        );
        let shown = window.as_weak();
        slint::spawn_local(async move {
            let window = shown.unwrap();
            // Some of them by name or size, instead of all: "profile picture full-hd".
            const SIZES: [&str; 3] = ["full-hd", "smallest", "large"];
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
            let size = xove_core::crop::Framed {
                photo: xove_core::crop::Photo {
                    width: 900,
                    height: 600,
                },
                shape: xove_core::crop::Shape::Square,
            };
            let crop = xove_core::crop::Crop {
                x: 160,
                y: 40,
                w: 520,
                h: 520,
            };
            let face = photo::cut(&photo, size.photo, crop, photo::FACE).unwrap();
            let [face, photo] = [face, photo].map(slint::Image::from_rgba8_premultiplied);
            let editor = PictureEditor::get(&window);
            let own_recent = editor.get_recent();
            let view = size.view(crop);
            let [width, height] = size.drawn(view.zoom).map(|side| side as f32);
            let part = |at: f64| (at / size.shape.width()) as f32;
            let zoom = view.zoom as f32;
            let placed = Placed {
                width,
                height,
                x: part(view.x),
                y: part(view.y),
            };
            let used_before = slint::ModelRc::new(slint::VecModel::from(vec![
                RecentPhoto {
                    picture: face.clone(),
                    chosen: true,
                },
                RecentPhoto {
                    picture: photo.clone(),
                    chosen: false,
                },
            ]));
            let wait = |millis| {
                let (tell, told) = tokio::sync::oneshot::channel();
                slint::Timer::single_shot(Duration::from_millis(millis), move || {
                    let _ = tell.send(());
                });
                told
            };
            for (window_size, [wide, tall]) in [
                ("full-hd", [1920.0, 1080.0]),
                ("smallest", [1280.0, 720.0]),
                ("large", [2560.0, 1360.0]),
            ] {
                if SIZES.iter().any(|one| only.contains(one)) && !only.contains(window_size) {
                    continue;
                }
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
                    ("banner-colours", Showing::Profile, ProfileView::Form),
                    ("banner-picker", Showing::Profile, ProfileView::Form),
                    ("banner-pixels", Showing::Profile, ProfileView::Form),
                    ("banner-image", Showing::Profile, ProfileView::Form),
                    ("banner-none", Showing::Profile, ProfileView::Form),
                    ("settings", Showing::SignIn, ProfileView::Form),
                ] {
                    if !only.is_empty() && !only.split(' ').any(|wanted| wanted == name) {
                        continue;
                    }
                    // The profile as it starts, or with everything in it.
                    let mut person = window.get_person();
                    let is_banner = name.starts_with("banner");
                    let filled =
                        is_banner || matches!(name, "picture" | "account" | "profile-filled" | "melting");
                    person.picture = if filled {
                        face.clone()
                    } else {
                        slint::Image::default()
                    };
                    window.set_person(person);
                    mine.set_has_photo(filled);
                    mine.set_banner_kind(if filled {
                        BannerKind::Colours
                    } else {
                        BannerKind::Code
                    });
                    mine.set_view(view);
                    let editor = PictureEditor::get(&window);
                    editor.set_photo(if filled {
                        photo.clone()
                    } else {
                        slint::Image::default()
                    });
                    editor.set_recent(if is_banner {
                        own_recent.clone()
                    } else {
                        used_before.clone()
                    });
                    editor.set_placed(placed.clone());
                    editor.set_zoom(zoom);
                    editor.set_most(size.most() as f32);
                    editor.set_changed_it(filled);
                    editor.set_in_use(filled);
                    mine.set_accounts(slint::ModelRc::default());
                    if name == "account" {
                        mine.invoke_add(Account {
                            network: 10,
                            handle: "hugo.b".into(),
                            url: "".into(),
                        });
                    }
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
                    if is_banner {
                        let banner = BannerEditor::get(&window);
                        let _ = wait(500).await;
                        mine.invoke_change_banner();
                        let _ = wait(900).await;
                        if name == "banner-image" {
                            editor.invoke_zoom_to(1.4);
                        } else if name == "banner-none" {
                            editor.set_recent(slint::ModelRc::default());
                            editor.set_photo(slint::Image::default());
                        } else {
                            banner.invoke_show_tab(BannerTab::Colours);
                            banner.set_count_at(2);
                            banner.invoke_counted();
                            banner.invoke_keep_colour(0);
                        }
                        if name == "banner-pixels" {
                            banner.set_pixels(true);
                            banner.invoke_pixels_changed();
                        }
                        let _ = wait(600).await;
                        if name == "banner-picker" {
                            press(&window, "Colour 2");
                        }
                    }
                    if name == "settings" {
                        let _ = wait(900).await;
                        press(&window, "Settings");
                    }
                    if name == "account" {
                        let _ = wait(600).await;
                        let all = i_slint_backend_testing::ElementQuery::from_root(&window)
                            .match_descendants()
                            .find_all();
                        let added = |one: &i_slint_backend_testing::ElementHandle| {
                            one.accessible_description()
                                .is_some_and(|why| why == "Already added")
                        };
                        let one = all.into_iter().find(added).unwrap();
                        let (at, side) = (one.absolute_position(), one.size());
                        let position =
                            slint::LogicalPosition::new(at.x + side.width / 2.0, at.y + side.height / 2.0);
                        window
                            .window()
                            .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
                    }
                    let _ = wait(match name {
                        "browser" => 3800,
                        // Halfway from squares to the whole banner.
                        "melting" => 380,
                        _ => 1300,
                    })
                    .await;
                    let picture = window.window().take_snapshot().unwrap();
                    image::save_buffer(
                        folder.join(format!("{name}-{window_size}.png")),
                        picture.as_bytes(),
                        picture.width(),
                        picture.height(),
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                    toasts.dismiss();
                    window.invoke_bar_was_pressed();
                }
            }
            let _ = slint::quit_event_loop();
        })
        .unwrap();
        window.show().unwrap();
        slint::run_event_loop().unwrap();
    }
}
