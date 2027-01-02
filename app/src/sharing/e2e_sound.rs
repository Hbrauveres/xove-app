//! Whose sound goes with what I share, as each person would try it. The apps are made up: Windows is never asked.
use super::{
    e2e_people::{There, edges, settle},
    *,
};
use crate::rooms::tests::press;
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time};
use slint::platform::{Key as Pressed, PointerEventButton, WindowEvent};
use xove_core::apps::{App, Apps, Key};
use xove_share::{AppHeard, Screen};

const WHO: &str = "Whose sound goes with your screen";

fn heard(apps: &[(&str, bool)]) -> Vec<AppHeard> {
    let one = |(name, plays): &(&str, bool)| AppHeard {
        app: App {
            key: Key::of(&format!("{name}.exe")),
            name: (*name).into(),
            plays: *plays,
        },
        icon: None,
    };
    apps.iter().map(one).collect()
}

fn many(count: usize) -> Vec<AppHeard> {
    let names: Vec<_> = (1..=count).map(|at| format!("App {at:02}")).collect();
    heard(
        &names
            .iter()
            .map(|name| (name.as_str(), false))
            .collect::<Vec<_>>(),
    )
}

const SOME: [(&str, bool); 5] = [
    ("Steam", false),
    ("Spotify", true),
    ("firefox", false),
    ("Discord", true),
    ("Blender", false),
];

impl There {
    /// The sound is offered, and who can be heard is only what the test says.
    fn sounds(mut self) -> Self {
        let sharing = Sharing::get(&self.window);
        sharing.set_has_sound(true);
        let (desk, here) = (self.desk.clone(), self.window.as_weak());
        sharing.on_apps_opened(move || desk.begins_apps(&here.unwrap()));
        while self.asked.try_recv().is_ok() {}
        self.size(1920.0, 1080.0);
        settle();
        self
    }

    fn hears(&self, apps: Vec<AppHeard>) {
        self.desk.hears_apps(&self.window, Some(apps));
        settle();
    }

    /// The picker, with two screens and so many windows.
    fn picks(&self, count: isize, part: &str) {
        press(&self.window, "Share my screen");
        settle();
        self.lists(count);
        let windows = self.desk.windows.iter().enumerate();
        let windows = windows.map(|(at, row)| xove_share::Window {
            id: WindowId(at as isize + 1),
            title: row.name.into(),
            program: String::new(),
        });
        let screens = [1, 2].map(|id| Screen {
            id: ScreenId(id),
            size: (1920, 1080),
        });
        self.desk
            .saw(&self.window, Seen::List(windows.collect(), screens.into()));
        press(&self.window, part);
        settle();
    }

    fn page(&self, apps: Vec<AppHeard>) {
        self.picks(3, "Screens");
        self.opens();
        self.hears(apps);
    }

    fn who(&self) -> ElementHandle {
        let mut all = ElementHandle::find_by_element_type_name(&self.window, "WhoGoes");
        all.find(|one| one.accessible_description().is_some_and(|says| says == WHO))
            .unwrap()
    }

    fn opens(&self) {
        self.who().invoke_accessible_default_action();
        settle();
    }

    /// The names of the cards, in their order.
    fn apps(&self) -> Vec<String> {
        let rows = Sharing::get(&self.window).get_apps();
        rows.iter().map(|row| row.name.into()).collect()
    }

    fn is_on(&self, name: &str) -> Option<bool> {
        self.find(name).unwrap().accessible_checked()
    }

    /// Where it is in the dialog, as the drawing has it at full HD.
    fn at(&self, name: &str) -> [f32; 4] {
        let [left, top, ..] = self.dialog();
        let all = ElementHandle::find_by_accessible_label(&self.window, name);
        let [x, y, right, foot] = edges(&all.last().unwrap_or_else(|| panic!("no {name}")));
        [x - left, y - top, right - x, foot - y]
    }

    fn dialog(&self) -> [f32; 4] {
        let titles = [
            "Share my screen",
            "Change what you share",
            "Sound",
            "Stream sound",
        ];
        let panels = ElementHandle::find_by_element_type_name(&self.window, "Panel");
        let of = |panel: &ElementHandle| {
            let label = panel.accessible_label();
            label.is_some_and(|label| titles.contains(&label.as_str()))
        };
        edges(&panels.filter(of).last().expect("no dialog"))
    }

    fn turns_wheel(&self, over: &str, delta_y: f32) {
        let [x, y, ..] = edges(&self.find(over).unwrap());
        let position = slint::LogicalPosition::new(x + 10.0, y + 10.0);
        let wheel = WindowEvent::PointerScrolled {
            position,
            delta_x: 0.0,
            delta_y,
        };
        self.window.window().dispatch_event(wheel);
        settle();
    }
}

fn close_to(what: &str, is: [f32; 4], drawn: [f32; 4]) {
    for (side, (is, drawn)) in is.into_iter().zip(drawn).enumerate() {
        // The settings' words are a little larger than drawn, so what's after them is a little further.
        assert!(
            (is - drawn).abs() <= 6.0,
            "{what}, {side}: {is} and drawn {drawn}"
        );
    }
}

fn tall([_, top, _, foot]: [f32; 4]) -> f32 {
    foot - top
}

#[test]
fn the_window_to_share_is_as_drawn() {
    let there = There::new().sounds();
    there.picks(6, "Screens");
    let [left, _, right, _] = there.dialog();
    assert!((right - left - 816.0).abs() < 1.0);
    close_to("windows", there.at("Windows"), [34.0, 87.0, 101.0, 32.0]);
    close_to("quality", there.at("Quality"), [30.0, 481.0, 131.0, 40.0]);
    close_to("whose sound", there.at("Sound"), [498.0, 481.0, 186.0, 40.0]);
    close_to(
        "the speaker",
        there.at("Turn off the sound"),
        [502.5, 485.0, 36.0, 32.0],
    );
    close_to("who goes", there.at("All apps"), [538.5, 485.0, 142.0, 32.0]);
    close_to("the action", there.at("Share"), [704.0, 481.0, 82.0, 40.0]);
    let card = there.at("Screen 1, 1920 × 1080");
    close_to("a screen", card, [30.0, 145.0, 372.0, 247.4]);
    press(&there.window, "Windows");
    settle();
    close_to(
        "the sound of a window",
        there.at("Sound"),
        [498.0, 596.0, 139.0, 40.0],
    );
    close_to("a window", there.at("Window 5"), [286.0, 332.4, 244.0, 175.4]);
    assert!(there.find("App sound").is_some());
}

#[test]
fn the_page_of_the_apps_is_as_drawn_and_as_tall_as_the_screens() {
    let there = There::new().sounds();
    there.picks(3, "Screens");
    let (before, share) = (there.dialog(), there.at("Share"));
    there.opens();
    there.hears(many(14));
    assert_eq!(there.dialog(), before);
    let done = there.at("Done");
    assert!((done[1] - share[1]).abs() < 0.5 && (done[0] + done[2] - share[0] - share[2]).abs() < 0.5);
    close_to("Back", there.at("Back"), [18.0, 24.5, 40.8, 40.8]);
    close_to("the search", there.at("Search apps"), [30.0, 83.0, 366.0, 40.0]);
    close_to("all of them", there.at("All apps"), [662.0, 83.0, 124.0, 40.0]);
    close_to("the first", there.at("App 01"), [30.0, 145.0, 373.0, 55.8]);
    close_to(
        "the last in sight",
        there.at("App 08"),
        [413.0, 336.6, 373.0, 55.8],
    );
    there.key(Pressed::Escape);
    assert_eq!((there.dialog(), there.at("Share")), (before, share));
}

#[test]
fn its_as_tall_as_whats_in_it_and_its_top_never_moves() {
    let there = There::new().sounds();
    let of = |count, part| {
        there.picks(count, part);
        let seen = (there.dialog(), there.at("Windows")[1]);
        there.key(Pressed::Escape);
        seen
    };
    let (one_row, two, many) = (of(3, "Windows"), of(6, "Windows"), of(20, "Windows"));
    let screens = of(20, "Screens");
    for (one, drawn) in [(one_row, 476.4), (two, 663.8), (many, 663.8), (screens, 548.4)] {
        assert!(
            (tall(one.0) - drawn).abs() < 4.0,
            "{} and drawn {drawn}",
            tall(one.0)
        );
        assert!((one.0[1] - two.0[1]).abs() < 0.5 && (one.1 - two.1).abs() < 0.5);
    }
    assert!((tall(many.0) - tall(two.0)).abs() < 0.5, "then the list scrolls");
}

#[test]
fn it_glides_to_its_new_height() {
    let there = There::moving(MotionPreference::NoPreference).sounds();
    there.picks(6, "Windows");
    let from = tall(there.dialog());
    press(&there.window, "Screens");
    let mut seen = vec![from];
    for _ in 0..30 {
        mock_elapsed_time(Duration::from_millis(10));
        seen.push(tall(there.dialog()));
    }
    let to = *seen.last().unwrap();
    assert!(
        seen.windows(2)
            .all(|two| two[1] <= two[0] + 0.01 && two[0] - two[1] < 20.0),
        "{seen:?}"
    );
    let arrives = seen.iter().position(|one| (one - to).abs() < 0.5).unwrap();
    assert!((15..=26).contains(&arrives), "{arrives}");
    // In another window it's only there.
    there.size(1280.0, 720.0);
    mock_elapsed_time(Duration::from_millis(10));
    let at_once = tall(there.dialog());
    settle();
    assert!((tall(there.dialog()) - at_once).abs() < 0.5);
}

#[test]
fn an_app_i_turn_off_is_said_goes_with_the_press_and_is_there_the_next_time() {
    let mut there = There::new().sounds();
    there.page(heard(&SOME));
    assert_eq!(
        there.apps(),
        ["Discord", "Spotify", "Blender", "firefox", "Steam"]
    );
    there.click("Discord");
    settle();
    assert_eq!(
        (there.is_on("Discord"), there.is_on("Spotify")),
        (Some(false), Some(true))
    );
    press(&there.window, "Done");
    settle();
    assert_eq!(there.who().accessible_label().unwrap(), "All but Discord");
    assert!(there.asked.try_recv().is_err(), "nothing is shared by that");
    press(&there.window, "Screen 1, 1920 × 1080");
    press(&there.window, "Share");
    let Ok(Ask::Share(pressed, _)) = there.asked.try_recv() else {
        panic!("nothing was asked")
    };
    let Shown { source, sound } = pressed.what();
    let mut apps = Apps::default();
    apps.turn(&Key::of("discord.exe"), "Discord", false);
    assert_eq!(
        (source, sound),
        (&Source::Screen(ScreenId(1)), &Sound { on: true, apps })
    );
}

#[test]
fn all_of_them_is_a_tick_a_dash_or_nothing() {
    let there = There::new().sounds();
    there.page(heard(&SOME));
    let sharing = Sharing::get(&there.window);
    let all = || there.find("All apps").unwrap();
    let is = || {
        (
            all().accessible_checked(),
            sharing.get_apps_go(),
            sharing.get_sound_says(),
        )
    };
    assert_eq!(is(), (Some(true), crate::SoundApps::Every, "All apps".into()));
    there.click("Steam");
    settle();
    assert_eq!(
        is(),
        (Some(false), crate::SoundApps::Some, "All but Steam".into())
    );
    for (says, go) in [
        ("All apps", crate::SoundApps::Every),
        ("No apps", crate::SoundApps::None),
    ] {
        there.click("All apps");
        settle();
        assert_eq!(
            (sharing.get_sound_says().as_str(), sharing.get_apps_go()),
            (says, go)
        );
    }
    assert!(there.apps().iter().all(|name| there.is_on(name) == Some(false)));
    // From then on only what's turned on goes.
    there.click("Steam");
    settle();
    assert_eq!(sharing.get_sound_says(), "Steam");
    there.hears(heard(&[("New", true)]));
    assert_eq!(there.is_on("New"), Some(false));
}

#[test]
fn nothing_changes_its_place_while_the_page_is_open() {
    let there = There::new().sounds();
    let desk = &there.desk;
    let mut blocked = Apps::default();
    blocked.turn(&Key::of("teams.exe"), "Teams", false);
    desk.keep(Choice::default(), Sound::default());
    desk.has_sound(
        &there.window,
        &Sound {
            on: true,
            apps: blocked,
        },
    );
    there.page(heard(&SOME));
    let first = ["Discord", "Spotify", "Blender", "firefox", "Steam", "Teams"];
    assert_eq!(there.apps(), first, "one that's off is there while it's closed");
    let plays = |name: &str| there.find(name).unwrap().accessible_description().unwrap();
    assert_eq!(
        (plays("Spotify").as_str(), plays("Steam").as_str()),
        ("Playing", "")
    );
    // Spotify stopped, Steam plays, two came and Discord went.
    there.hears(heard(&[
        ("Steam", true),
        ("Spotify", false),
        ("Zoom", false),
        ("Arc", true),
    ]));
    assert_eq!(there.apps(), [&first[..], &["Arc", "Zoom"]].concat());
    assert_eq!(
        (plays("Spotify").as_str(), plays("Steam").as_str()),
        ("", "Playing")
    );
    // Windows doesn't answer once: nothing goes away.
    desk.hears_apps(&there.window, None);
    settle();
    assert_eq!(there.apps().len(), 8);
    assert_eq!(plays("Steam"), "Playing");
    // And the next time they're in order again.
    there.key(Pressed::Escape);
    there.opens();
    there.hears(heard(&SOME));
    assert_eq!(there.apps(), first);
}

#[test]
fn the_search_finds_an_app_and_says_how_many_there_are() {
    let there = There::new().sounds();
    there.page(many(14));
    let search = || there.find("Search apps").unwrap();
    assert_eq!(search().accessible_placeholder_text().unwrap(), "Search 14 apps");
    let before = there.dialog();
    there.turns_wheel("App 01", -1000.0);
    search().set_accessible_value(" APP 1");
    settle();
    assert_eq!(there.apps(), ["App 10", "App 11", "App 12", "App 13", "App 14"]);
    // From its top, and no shorter for it.
    assert!((there.at("App 10")[1] - 145.0).abs() < 4.0);
    assert_eq!(there.dialog(), before);
    // The one that's pressed is the one that's shown.
    there.click("App 12");
    settle();
    assert_eq!(Sharing::get(&there.window).get_sound_says(), "All but App 12");
    search().set_accessible_value("nothing");
    settle();
    assert!(there.says("No apps found") && there.apps().is_empty());
    there.key(Pressed::Escape);
    there.opens();
    there.hears(vec![]);
    assert_eq!(there.apps(), ["App 12"], "the search is over too");
}

#[test]
fn with_no_apps_it_says_so() {
    let there = There::new().sounds();
    there.picks(3, "Screens");
    there.opens();
    assert!(!there.says("No apps with sound"), "nobody knows yet");
    there.desk.hears_apps(&there.window, None);
    settle();
    assert!(there.says("No apps with sound") && there.says("All apps"));
}

#[test]
fn the_list_stops_only_at_whole_rows_and_its_bar_can_be_dragged() {
    let there = There::new().sounds();
    there.page(many(30));
    let top = |name: &str| there.at(name)[1];
    let first = top("App 01");
    let bar = || {
        let all = ElementHandle::find_by_element_type_name(&there.window, "SlimBar");
        all.filter(|bar| bar.computed_opacity() > 0.0).last().unwrap()
    };
    // In the margin, in line with the cards.
    let [left, ..] = there.dialog();
    let [x, y, right, foot] = edges(&bar());
    close_to(
        "the bar",
        [x - left, y - there.dialog()[1], right - x, foot - y],
        [798.0, 145.0, 6.0, 247.4],
    );
    for (turns, now) in [
        (-60.0, "App 03"),
        (-60.0, "App 05"),
        (60.0, "App 03"),
        (-9000.0, "App 23"),
    ] {
        there.turns_wheel(if now == "App 05" { "App 03" } else { "App 05" }, turns);
        assert!((top(now) - first).abs() < 0.5, "{now} at {}", top(now));
    }
    // A touchpad's little steps add up.
    (0..10).for_each(|_| there.turns_wheel("App 27", 6.5));
    assert!((top("App 21") - first).abs() < 0.5);
    let at = |y| slint::LogicalPosition::new((x + right) / 2.0, y);
    let (button, window) = (PointerEventButton::Left, there.window.window());
    let thumb = (foot - y) * 4.0 / 15.0;
    let from = at(foot - thumb / 2.0 - (foot - y - thumb) / 11.0);
    window.dispatch_event(WindowEvent::PointerMoved { position: from });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button,
    });
    window.dispatch_event(WindowEvent::PointerMoved {
        position: at(y - 50.0),
    });
    settle();
    assert!((top("App 01") - first).abs() < 0.5);
    let halfway = at((y + foot) / 2.0);
    window.dispatch_event(WindowEvent::PointerMoved { position: halfway });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: halfway,
        button,
    });
    settle();
    assert!((top("App 11") - first).abs() < 64.5, "{}", top("App 11"));
    let off = (top("App 11") - first) / (top("App 13") - top("App 11"));
    assert!((off - off.round()).abs() < 0.02, "a whole row: {off}");
}

#[test]
fn the_windows_have_the_same_bar_and_only_when_there_are_more() {
    let there = There::new().sounds();
    there.picks(6, "Windows");
    let bars = || {
        let all = ElementHandle::find_by_element_type_name(&there.window, "SlimBar");
        all.filter(|bar| bar.computed_opacity() > 0.0).count()
    };
    assert_eq!(bars(), 0);
    let size = there.at("Window 1")[2];
    there.lists(7);
    assert_eq!(bars(), 1);
    assert_eq!(there.at("Window 1")[2], size, "the cards keep their size");
}

#[test]
fn off_the_apps_cant_be_opened_and_what_goes_is_still_said() {
    let mut there = There::new().sounds();
    there.picks(3, "Screens");
    press(&there.window, "Turn off the sound");
    settle();
    assert_eq!(there.who().accessible_enabled(), Some(false));
    assert_eq!(there.who().accessible_label().unwrap(), "All apps");
    there.opens();
    assert!(!there.says("Search apps"));
    press(&there.window, "Screen 1, 1920 × 1080");
    press(&there.window, "Share");
    assert!(matches!(there.asked.try_recv(), Ok(Ask::Share(pressed, _)) if !pressed.what().sound.on));
}

#[test]
fn the_words_of_a_windows_sound_are_not_a_button() {
    let there = There::new().sounds();
    there.picks(3, "Windows");
    there.click("App sound");
    settle();
    let sharing = Sharing::get(&there.window);
    assert!(sharing.get_sound() && there.says("What to share"));
    there.click("Turn off the sound");
    settle();
    assert!(!sharing.get_sound() && there.says("Turn on the sound"));
}

#[test]
fn the_keyboard_goes_into_the_page_and_back_to_its_button() {
    let there = There::new().sounds();
    there.picks(3, "Screens");
    let says = || Sharing::get(&there.window).get_sound_says();
    // From what to share: Home's preview, the cards, quality, frame rate, mode, the speaker, and who goes.
    (0..7).for_each(|_| there.key(Pressed::Tab));
    there.key(Pressed::Space);
    there.hears(many(20));
    assert!(there.says("Search apps"), "its button opened it");
    // It starts in the search, and after that are all of them and then each.
    there.key(Pressed::Tab);
    there.key(Pressed::Space);
    assert_eq!(says(), "No apps");
    there.key(Pressed::Space);
    there.key(Pressed::Tab);
    there.key(Pressed::Space);
    assert_eq!(says(), "All but App 01");
    // One further down comes into sight, and the list is at a whole row.
    let first = there.at("App 01")[1];
    (0..10).for_each(|_| there.key(Pressed::Tab));
    there.key(Pressed::Space);
    settle();
    assert_eq!(says(), "2 apps blocked");
    assert_eq!(there.is_on("App 11"), Some(false));
    assert!(
        (there.at("App 05")[1] - first).abs() < 0.5,
        "{}",
        there.at("App 05")[1]
    );
    there.key(Pressed::Escape);
    assert!(there.says("What to share") && !there.says("Search apps"));
    there.key(Pressed::Space);
    assert!(there.says("Search apps"), "the keyboard was on it again");
    there.key(Pressed::Escape);
    there.key(Pressed::Escape);
    assert!(!there.says("What to share"));
}

#[test]
fn a_long_name_stays_in_its_place() {
    let there = There::new().sounds();
    let long = "A name that goes on and on ".repeat(6);
    there.page(heard(&[(&long, false), ("Zoom", false)]));
    let (one, other) = (there.at(&long), there.at("Zoom"));
    assert!(
        (1..4).all(|side| (one[side] - other[side]).abs() < 0.1),
        "{one:?} {other:?}"
    );
    there.click(&long);
    press(&there.window, "Done");
    settle();
    close_to(
        "who goes",
        there.at(&format!("All but {long}")),
        [538.5, 485.0, 142.0, 32.0],
    );
}

#[test]
fn in_a_small_window_the_page_fits_and_still_has_whole_rows() {
    let there = There::new().sounds();
    for (width, height) in [(1280.0, 720.0), (960.0, 492.0), (720.0, 1232.0)] {
        there.size(width, height);
        settle();
        there.page(many(30));
        let [left, top, right, foot] = there.dialog();
        assert!(left >= 24.0 && top >= 24.0 && right <= width - 24.0 && foot <= height - 24.0);
        let done = there.at("Done");
        assert!(done[1] + done[3] < foot - top, "{width}");
        let (one, next) = (there.at("App 01"), there.at("App 03"));
        let rows = ((done[1] - one[1]) / (next[1] - one[1])).floor() as usize;
        assert!(rows >= 1 && one[1] + one[3] < done[1], "{width}");
        there.key(Pressed::Escape);
        there.key(Pressed::Escape);
    }
}

#[test]
fn what_i_chose_is_kept_and_a_file_of_before_still_reads() {
    let there = There::new();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sharing.json");
    let (asks, _asked) = mpsc::unbounded_channel();
    let desk = Desk::new(
        Rc::new(Gate::of_a_test()),
        watch::channel(Now::default()).1,
        asks,
        Some(file.clone()),
        Arc::new(|| None),
    );
    let mut sound = Sound::default();
    sound.apps.turn(&Key::of("discord.exe"), "Discord", false);
    desk.keep(Choice::default(), sound.clone());
    assert_eq!(desk.kept().sound, sound);
    desk.has_sound(&there.window, &desk.kept().sound);
    assert_eq!(Sharing::get(&there.window).get_sound_says(), "All but Discord");
    fs::write(&file, r#"{"sound":{"on":false}}"#).unwrap();
    assert_eq!(desk.kept().sound, Sound::off());
}

/// Run by `made_up`, with the window alive: nobody is asked who can be heard but while the page is open, and then again
/// and again.
pub fn who_can_be_heard_is_asked_only_while_the_page_is_open() {
    use crate::made_up::{self, until};
    let window = AppWindow::new().unwrap();
    let (asks, _asked) = mpsc::unbounded_channel();
    let times = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = times.clone();
    let here = std::thread::current().id();
    let desk = Rc::new(Desk::new(
        Rc::new(Gate::of_a_test()),
        watch::channel(Now::default()).1,
        asks,
        None,
        Arc::new(move || {
            assert_ne!(
                std::thread::current().id(),
                here,
                "the window would wait for Windows"
            );
            let time = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(heard(&[("Discord", time > 0)]))
        }),
    ));
    desk.listen(&window);
    made_up::run(async move {
        let asked = || times.load(std::sync::atomic::Ordering::SeqCst);
        let sharing = Sharing::get(&window);
        made_up::pause().await;
        assert_eq!(asked(), 0);
        sharing.invoke_apps_opened();
        until("the first answer", || sharing.get_apps().row_count() == 1).await;
        let plays = || sharing.get_apps().row_data(0).unwrap().plays;
        assert!(!plays());
        until("it's asked again", plays).await;
        sharing.invoke_apps_closed();
        let then = asked();
        let began = std::time::Instant::now();
        until("more than a second", || {
            began.elapsed() > Duration::from_millis(1300)
        })
        .await;
        assert!(asked() <= then + 1, "only what was on its way");
    });
}

#[test]
fn a_click_on_who_goes_opens_their_page() {
    let there = There::new().sounds();
    there.picks(3, "Screens");
    there.click("All apps");
    settle();
    there.hears(many(3));
    assert!(there.says("Search apps"));
    // The title bar has a Back of its own.
    let [x, y, width, height] = there.at("Back");
    let [left, top, ..] = there.dialog();
    let position = slint::LogicalPosition::new(left + x + width / 2.0, top + y + height / 2.0);
    let (button, window) = (PointerEventButton::Left, there.window.window());
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
    assert!(!there.says("Search apps") && there.says("What to share"));
}

impl There {
    /// It's shared, and its menu's sound is asked for.
    fn sound_settings(&self, source: Source, sound: &Sound) {
        let live = Stand::Live(source, Choice::default(), sound.clone());
        self.desk.shows(&self.window, &live);
        settle();
        self.asks_menu("Sound settings");
    }

    fn asks_menu(&self, row: &str) {
        press(&self.window, "Your share, menu");
        settle();
        press(&self.window, row);
        settle();
    }

    /// The sounds asked for since the last time, which are of this source.
    fn asked_sounds(&mut self, source: Source) -> Vec<Sound> {
        let mut all = vec![];
        while let Ok(ask) = self.asked.try_recv() {
            let Ask::Sound(pressed) = ask else {
                panic!("only its sound is asked for here")
            };
            assert_eq!(pressed.what().source, source);
            all.push(pressed.what().sound.clone());
        }
        all
    }
}

const MINE: Source = Source::Screen(ScreenId(1));

#[test]
fn while_i_share_what_i_press_counts_at_once() {
    let mut there = There::new().sounds();
    there.sound_settings(MINE, &Sound::default());
    there.hears(heard(&SOME));
    assert!(there.says("Screen sound") && there.says("Search apps"));
    there.click("Discord");
    there.click("All apps");
    there.click("Turn off the sound");
    settle();
    let mut first = Apps::default();
    first.turn(&Key::of("discord.exe"), "Discord", false);
    let all = Apps::default();
    let asked = there.asked_sounds(MINE);
    assert_eq!(
        asked,
        [
            Sound {
                on: true,
                apps: first
            },
            Sound {
                on: true,
                apps: all.clone()
            },
            Sound { on: false, apps: all },
        ]
    );
    // An answer to the first of them doesn't bring it back.
    let late = Stand::Live(MINE, Choice::default(), asked[0].clone());
    there.desk.shows(&there.window, &late);
    settle();
    assert!(!Sharing::get(&there.window).get_sound());
    press(&there.window, "Done");
    settle();
    assert!(!there.says("Screen sound"));
    assert!(there.asked.try_recv().is_err(), "Done is only done");
}

#[test]
fn while_i_share_off_greys_the_apps() {
    let mut there = There::new().sounds();
    there.sound_settings(MINE, &Sound::off());
    there.hears(heard(&SOME));
    for name in ["Discord", "Steam", "All apps"] {
        assert_eq!(
            there.find(name).unwrap().accessible_enabled(),
            Some(false),
            "{name}"
        );
        there.click(name);
    }
    settle();
    assert_eq!(there.asked_sounds(MINE), []);
    // The keyboard is on what can be pressed.
    there.key(Pressed::Space);
    assert_eq!(there.asked_sounds(MINE), [Sound::default()]);
    assert_eq!(there.find("Discord").unwrap().accessible_enabled(), Some(true));
}

#[test]
fn a_windows_sound_while_i_share_it_is_only_on_or_off() {
    let mut there = There::new().sounds();
    let window = Source::Window(WindowId(7));
    there.sound_settings(window, &Sound::default());
    assert!(there.says("App sound") && there.says("Done") && !there.says("Search apps"));
    there.key(Pressed::Space);
    assert_eq!(there.asked_sounds(window), [Sound::off()]);
    there.key(Pressed::Escape);
    assert!(!there.says("App sound"));
}

#[test]
fn the_page_while_i_share_is_as_drawn() {
    let there = There::new().sounds();
    there.sound_settings(MINE, &Sound::default());
    there.hears(many(14));
    assert!((tall(there.dialog()) - 548.4).abs() < 4.0);
    close_to("the search", there.at("Search apps"), [30.0, 83.0, 366.0, 40.0]);
    close_to("the first", there.at("App 01"), [30.0, 145.0, 373.0, 55.8]);
    close_to("the sound", there.at("Sound"), [30.0, 481.0, 160.0, 40.0]);
    close_to("Done", there.at("Done"), [708.0, 481.0, 78.0, 40.0]);
}

#[test]
fn its_page_goes_with_the_share_and_never_comes_without_one() {
    let there = There::new().sounds();
    let sharing = Sharing::get(&there.window);
    sharing.invoke_open_sound();
    settle();
    assert!(!there.says("Screen sound") && sharing.get_sound_page() == 0);
    there.sound_settings(MINE, &Sound::default());
    assert!(there.says("Screen sound"));
    there.desk.shows(&there.window, &Stand::Not);
    settle();
    assert!(!there.says("Screen sound") && !there.desk.sounds.is_for_now());
    // What's chosen in the window to share waits for its button again.
    there.picks(3, "Screens");
    press(&there.window, "Turn off the sound");
    settle();
    let mut there = there;
    assert!(there.asked.try_recv().is_err());
}

#[test]
fn the_speaker_of_the_menu_is_crossed_while_its_off() {
    let there = There::new().sounds();
    let sharing = Sharing::get(&there.window);
    let row = |sound| {
        let live = Stand::Live(MINE, Choice::default(), sound);
        there.desk.shows(&there.window, &live);
        settle();
        sharing.get_of_sound()
    };
    let (on, off) = (row(Sound::default()), row(Sound::off()));
    assert_eq!((on.text.as_str(), &on.text), ("Sound settings", &off.text));
    assert!(on.icon != off.icon);
    sharing.set_has_sound(false);
    press(&there.window, "Your share, menu");
    settle();
    assert!(there.says("Change source") && !there.says("Sound settings"));
}

/// What asks for a sound while I share is under a press, in the window's own files. Nothing that opens, moves or runs by
/// the clock does it.
#[test]
fn only_a_press_changes_the_sound_of_what_i_share() {
    let files = [
        include_str!("../../ui/sharing.slint"),
        include_str!("../../ui/room/send.slint"),
        include_str!("../../ui/room/over-box.slint"),
    ];
    let mut seen = 0;
    for code in files {
        for what in [
            "Sharing.turn-app(",
            "Sharing.turn-apps(",
            "Sharing.turned-sound(",
            "Sharing.open-sound(",
        ] {
            for (at, _) in code.match_indices(what) {
                seen += 1;
                let handler = code[..at].rsplit_once("=>").unwrap().0;
                let handler = handler.rsplit(['\n', ';', '{', '}']).next().unwrap().trim();
                assert!(
                    ["done", "turned", "chosen(id)"].contains(&handler),
                    "{what} in {handler}"
                );
            }
        }
    }
    assert_eq!(seen, 7);
}
