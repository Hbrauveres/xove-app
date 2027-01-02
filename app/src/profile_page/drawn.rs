//! The page as it's really drawn, beside its design: each state, and each movement on its way. It needs a screen, so it
//! only runs by hand. `XOVE_PICTURES` is where they go, `XOVE_FACES` has the design's own pictures.
use super::{
    staged::{DAVI, LEO, ME, NINA, Stage, comments, every_one, mine, outside, seated},
    *,
};
use crate::{
    App, MarkMood, Place, Squares,
    made_up::{Answer, STAYS},
    rooms::{drawn::say, tests::press},
};
use i_slint_backend_testing::ElementHandle;
use i_slint_core::{
    animations::{CURRENT_ANIMATION_DRIVER, Instant as Moment},
    properties::ChangeTracker,
    timers::TimerList,
};
use serde_json::json;
use slint::{
    LogicalPosition, Model, PhysicalSize,
    platform::{PointerEventButton, WindowEvent},
    winit_030::{WinitWindowAccessor, winit},
};
use std::{path::PathBuf, time::Instant};
use winit::{platform::windows::EventLoopBuilderExtWindows, window::WindowLevel};

const SIZES: [(&str, [f32; 2]); 2] = [("", [1920.0, 1080.0]), ("-small", [1280.0, 720.0])];
/// All of it, in the window.
const ALL: [f32; 4] = [0.0, 0.0, 9999.0, 9999.0];

type Frames = Rc<RefCell<Vec<(Instant, Duration)>>>;

struct Drawn {
    stage: Stage,
    folder: PathBuf,
    frames: Frames,
}

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    slint::Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

async fn so(what: &str, is_so: impl Fn() -> bool) {
    let from = Instant::now();
    while !is_so() {
        assert!(from.elapsed() < Duration::from_secs(20), "never: {what}");
        wait(1).await;
    }
}

fn named(what: &str) -> bool {
    let only = crate::setting("XOVE_ONLY").unwrap_or_default();
    only.is_empty() || only.split(',').any(|one| one == what)
}

/// The time the window moves by goes on by this much, whatever a clock says.
fn goes_on(millis: u64) -> Moment {
    let now = CURRENT_ANIMATION_DRIVER.with(|driver| driver.current_tick());
    let to = Moment::from_nanos(now.as_nanos() + millis * 1_000_000);
    CURRENT_ANIMATION_DRIVER.with(|driver| driver.update_animations(to));
    ChangeTracker::run_change_handlers();
    TimerList::maybe_activate_timers(to);
    ChangeTracker::run_change_handlers();
    to
}

impl Drawn {
    fn new() -> Self {
        let mut events = winit::event_loop::EventLoop::with_user_event();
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
        let path = |name| PathBuf::from(crate::setting(name).expect(name));
        let (folder, faces) = (path("XOVE_PICTURES"), path("XOVE_FACES"));
        let window = AppWindow::new().unwrap();
        let background = xove_design::background_of!(&window);
        let frames = Frames::default();
        let told = frames.clone();
        background.on_frame(move |took| told.borrow_mut().push((Instant::now(), took)));
        let stage = Stage::new(window, Some(faces));
        stage.window.show().unwrap();
        // The real mouse is somewhere too.
        stage.window.window().with_winit_window(|window| {
            let _ = window.set_cursor_hittest(false);
        });
        Self {
            stage,
            folder,
            frames,
        }
    }

    fn size(&self, [wide, tall]: [f32; 2]) {
        let window = self.stage.window.window();
        let scale = window.scale_factor();
        window.set_size(PhysicalSize::new((wide * scale) as u32, (tall * scale) as u32));
    }

    fn save(&self, name: &str, [left, top, wide, tall]: [f32; 4]) {
        let window = self.stage.window.window();
        let picture = window.take_snapshot().unwrap();
        let scale = window.scale_factor();
        let whole =
            image::RgbaImage::from_raw(picture.width(), picture.height(), picture.as_bytes().to_vec())
                .unwrap();
        let [x, y] = [left, top].map(|side| (side.max(0.0) * scale) as u32);
        let wide = ((wide * scale) as u32).min(whole.width() - x);
        let tall = ((tall * scale) as u32).min(whole.height() - y);
        let cut = image::imageops::crop_imm(&whole, x, y, wide, tall).to_image();
        cut.save(self.folder.join(name.to_owned() + ".png")).unwrap();
    }

    /// Where something is, by how it's called.
    fn place(&self, name: &str) -> [f32; 4] {
        let found = ElementHandle::find_by_accessible_label(&self.stage.window, name);
        let found = found.into_iter().next().unwrap_or_else(|| panic!("{name}"));
        let (at, size) = (found.absolute_position(), found.size());
        [at.x, at.y, size.width, size.height]
    }

    /// The mouse goes to this part of it.
    fn points(&self, name: &str, [across, down]: [f32; 2]) -> LogicalPosition {
        let [x, y, wide, tall] = self.place(name);
        let position = LogicalPosition::new(x + wide * across, y + tall * down);
        self.stage
            .window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        position
    }

    fn button(&self, position: LogicalPosition, down: bool) {
        let button = PointerEventButton::Left;
        self.stage.window.window().dispatch_event(if down {
            WindowEvent::PointerPressed { position, button }
        } else {
            WindowEvent::PointerReleased { position, button }
        });
    }

    fn clicks(&self, name: &str) {
        let at = self.points(name, [0.5, 0.5]);
        self.button(at, true);
        self.button(at, false);
    }

    fn away(&self) {
        let position = LogicalPosition::new(700.0, 3.0);
        self.stage
            .window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
    }

    /// The window as it moves, at these moments after what `does`. Nothing else happens meanwhile.
    fn film(&self, line: &str, step: &str, moments: &[u64], around: [f32; 4], does: impl FnOnce()) {
        self.stage.window.window().take_snapshot().unwrap();
        goes_on(0);
        does();
        goes_on(0);
        let (mut now, mut last) = (0, 0);
        for moment in moments {
            while now < *moment {
                let by = (moment - now).min(20);
                now += by;
                goes_on(by);
                // What moves begins when it's first looked at.
                if now < *moment {
                    self.stage.window.window().take_snapshot().unwrap();
                }
            }
            last = last.max(now);
            self.save(&format!("move-{line}-{step}-{moment:04}"), around);
        }
    }

    /// Nothing is open, and nobody has changed anything.
    async fn again(&self) {
        let (window, page) = (&self.stage.window, self.stage.page());
        // A menu or a question that's still open.
        for _ in 0..2 {
            let text: SharedString = slint::platform::Key::Escape.into();
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.window().dispatch_event(WindowEvent::KeyReleased { text });
            wait(250).await;
        }
        while page.invoke_escape() {
            wait(50).await;
            if ElementHandle::find_by_accessible_label(window, "Discard")
                .next()
                .is_some()
            {
                press(window, "Discard");
            }
            wait(50).await;
        }
        self.away();
        self.stage.news(|now| {
            now.at = None;
            now.room = None;
            now.wants = None;
        });
        self.stage.as_it_began(true);
        window.invoke_go("".into(), SettingsPage::None);
        so("Home", || page.get_open().is_empty()).await;
    }

    async fn page(&self, code: &str) {
        let page = self.stage.page();
        self.stage.opens(code);
        so("all of it", || {
            page.get_stand() == PageStand::Here
                && page.get_whole()
                && page.get_comments_known()
                && page.get_rooms_known()
                && (page.get_does() || !page.get_may_do())
        })
        .await;
        // Its wave, the pictures in it, and what lights up in it.
        wait(4200).await;
    }

    async fn editing(&self) {
        self.page(ME).await;
        self.stage.page().invoke_edit();
        wait(500).await;
    }

    fn writes(&self, text: &str) {
        self.stage.page().set_text(text.into());
        self.stage.page().invoke_written();
    }

    fn about(&self, text: &str) {
        self.stage.page().set_new_about(text.into());
        self.stage.page().invoke_edited();
    }

    async fn shows(&self, state: &str) {
        let (stage, window, page) = (&self.stage, &self.stage.window, self.stage.page());
        self.again().await;
        let banner = crate::BannerEditor::get(window);
        match state {
            "mine" => self.page(ME).await,
            "leo" => self.page(LEO).await,
            "nina" => self.page(NINA).await,
            "blank" => {
                stage.tells(
                    "GET /api/me/profile",
                    mine(true, |mine| {
                        for (what, is) in [
                            ("about", json!(null)),
                            ("accounts", json!([])),
                            ("previousNames", json!([])),
                        ] {
                            mine[what] = is;
                        }
                        mine["bannerShows"] = json!("colours");
                        mine["bannerColours"]["colours"] = json!([
                            { "colour": "#2fc1c9", "x": 18, "y": 60, "strength": 50 },
                            { "colour": "#3f9f6a", "x": 78, "y": 40, "strength": 50 },
                        ]);
                    }),
                );
                stage.tells(
                    &format!("GET /api/people/{ME}/comments"),
                    Answer::ok(comments(true, &[], true, true)),
                );
                stage.news(|now| {
                    now.profile_news += 1;
                    now.comments_news += 1;
                });
                wait(300).await;
                self.page(ME).await;
                so("it's empty", || {
                    page.get_accounts().row_count() == 0 && page.get_count() == 0
                })
                .await;
            }
            // Everything there is, earned.
            "all" => {
                stage.tells(&format!("GET /api/people/{LEO}/statistics"), every_one());
                self.page(LEO).await;
            }
            // With nothing of it to show.
            "none" => {
                stage.tells(&format!("GET /api/people/{LEO}/statistics"), Answer::no(204));
                self.page(LEO).await;
            }
            // What's said of one that's earned, one on its way and one that either happens or not.
            "tip" | "tipway" | "tipno" => {
                self.page(ME).await;
                let what = match state {
                    "tip" => "Night owl, 2 November 2026",
                    "tipway" => "Well wisher, not yet: Comment on ten profiles",
                    _ => "Trusted, not yet: Become a moderator",
                };
                self.points(what, [0.5, 0.5]);
            }
            "room" => {
                stage.news(|now| *now = seated(now));
                window.set_in_room("SOFA".into());
                self.page(ME).await;
            }
            // With LIVE's own card.
            "live" => {
                stage.tells("GET /api/rooms/SOFA/outside", Answer::ok(outside(LEO, 72)));
                self.page(LEO).await;
                self.points(LIVE, [0.5, 0.5]);
                wait(600).await;
            }
            "write" | "emoji" | "shut" => {
                self.page(LEO).await;
                page.invoke_write();
                self.writes(if state == "emoji" {
                    "Great race 🏆"
                } else {
                    "Good luck on Friday. Save me a seat."
                });
                wait(400).await;
                if state == "emoji" {
                    self.clicks("Emojis");
                }
                if state == "shut" {
                    let no = Answer {
                        status: 409,
                        body: r#"{"message":"Comments are off."}"#.into(),
                    };
                    stage.tells(&format!("POST /api/people/{LEO}/comments"), no);
                    stage.tells(
                        &format!("GET /api/people/{LEO}/comments"),
                        Answer::ok(comments(false, &[], false, false)),
                    );
                    page.invoke_post();
                    so("it's said", || !page.get_wrong().is_empty()).await;
                }
            }
            "reply" => {
                self.page(ME).await;
                page.invoke_answer("C0".into(), "Nina".into());
                self.writes("Thirty-eight.");
            }
            "menu" => {
                self.page(ME).await;
                self.clicks("Comment options");
            }
            "del" => {
                self.page(ME).await;
                page.set_asks_about("C2".into());
                page.set_asks_answers(2);
                page.set_asks_to_delete(page.get_asks_to_delete() + 1);
            }
            "offmine" | "offtheirs" => {
                let who = if state == "offmine" { ME } else { LEO };
                let off = Answer::ok(comments(false, &[], who == ME, true));
                stage.tells(&format!("GET /api/people/{who}/comments"), off);
                stage.news(|now| now.comments_news += 1);
                self.page(who).await;
                so("they're off", || !page.get_takes_comments()).await;
            }
            "edit" => self.editing().await,
            "changed" => {
                self.editing().await;
                page.set_new_name("Hugo Rocha".into());
                page.invoke_edited();
                page.invoke_change_banner();
                banner.invoke_show_tab(crate::BannerTab::Colours);
                wait(300).await;
                page.invoke_tool_done();
            }
            "name" => {
                self.editing().await;
                page.set_new_name("Hugo Rocha".into());
                page.invoke_edited();
                let next = Timestamp::from_second(Timestamp::now().as_second() + 600).unwrap();
                let no = json!({ "field": "name", "message": "No.", "retryAt": next.to_string() });
                stage.tells(
                    "PATCH /api/me/profile",
                    Answer {
                        status: 429,
                        body: no.to_string().into(),
                    },
                );
                page.invoke_save();
                so("it's said", || !page.get_name_wrong().is_empty()).await;
            }
            "pic" => {
                self.editing().await;
                page.invoke_change_picture();
                wait(1200).await;
            }
            "ban" | "banpic" => {
                self.editing().await;
                page.invoke_change_banner();
                if state == "ban" {
                    banner.invoke_show_tab(crate::BannerTab::Colours);
                }
                wait(1200).await;
            }
            "accedit" => {
                self.editing().await;
                self.clicks("Change Steam");
            }
            "add" => {
                self.editing().await;
                self.clicks("Add an account");
                wait(400).await;
                self.clicks("Twitch");
                wait(400).await;
                for letter in "hugoplays".chars() {
                    window
                        .window()
                        .dispatch_event(WindowEvent::KeyPressed { text: letter.into() });
                }
            }
            "names" => {
                self.editing().await;
                self.clicks("Your previous names");
            }
            "leave" => {
                self.editing().await;
                self.about("Platformers and old films.");
                window.invoke_go("".into(), SettingsPage::None);
            }
            "failed" => {
                self.editing().await;
                self.about("Platformers and old films.");
                stage.tells("PATCH /api/me/profile", Answer::no(500));
                page.invoke_save();
                so("it's said", || !stage.toast().is_empty()).await;
            }
            "memenu" => {
                self.page(LEO).await;
                self.clicks("Hugo");
            }
            "load" => {
                stage.tells(&format!("GET /api/people/{LEO}"), Answer::ok(STAYS));
                stage.tells(&format!("GET /api/people/{LEO}/comments"), Answer::ok(STAYS));
                stage.opens(LEO);
                so("it's slow", || page.get_slow()).await;
                wait(1000).await;
            }
            "nonet" => {
                stage.tells(&format!("GET /api/people/{}", LEO), Answer::no(500));
                stage.opens(LEO);
                so("it failed", || page.get_stand() == PageStand::Failed).await;
            }
            "nocom" => {
                stage.tells(&format!("GET /api/people/{LEO}/comments"), Answer::no(500));
                stage.opens(LEO);
                so("they failed", || page.get_comments_failed()).await;
                wait(1400).await;
            }
            "gone" => {
                stage.opens(DAVI);
                so("him", || page.get_whole()).await;
                stage.tells(&format!("GET /api/people/{}", DAVI), Answer::no(404));
                page.invoke_try_again();
                so("nobody", || page.get_stand() == PageStand::Gone).await;
                wait(4200).await;
            }
            _ => unreachable!("{state}"),
        }
        wait(900).await;
    }
}

/// Runs this with the window on the screen.
fn on_the_screen(test: impl AsyncFnOnce(Drawn) + 'static) {
    let drawn = Drawn::new();
    slint::spawn_local(async move {
        wait(1500).await;
        test(drawn).await;
        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}

/// The sign, once the room was looked at from outside.
const LIVE: &str = "Live in Sofá, for 1 h 12 min. Go there";

/// Those who nobody has read yet are first.
const STATES: [&str; 34] = [
    "load",
    "nonet",
    "nocom",
    "mine",
    "leo",
    "live",
    "nina",
    "blank",
    "all",
    "none",
    "tip",
    "tipway",
    "tipno",
    "room",
    "write",
    "emoji",
    "reply",
    "menu",
    "del",
    "offmine",
    "offtheirs",
    "shut",
    "edit",
    "changed",
    "name",
    "pic",
    "ban",
    "banpic",
    "accedit",
    "add",
    "names",
    "leave",
    "failed",
    "memenu",
];

#[test]
#[ignore = "draws on the screen"]
fn pictures_of_each_state() {
    on_the_screen(async |drawn| {
        for (size, sides) in SIZES {
            // What was read stays known: each size has a program of its own.
            if crate::setting("XOVE_SIZE").as_deref() != Some(if size.is_empty() { "full" } else { "small" })
            {
                continue;
            }
            drawn.size(sides);
            wait(500).await;
            for state in STATES.into_iter().chain(["gone"]) {
                if !named(state) {
                    continue;
                }
                drawn.shows(state).await;
                drawn.save(&format!("{state}{size}"), ALL);
                println!("{state}{size}");
            }
        }
        say("all", &drawn.frames.borrow());
    });
}

/// Where the page's pieces are at 1920 × 1080.
const HEAD: [f32; 4] = [90.0, 30.0, 1100.0, 320.0];
const LEFT: [f32; 4] = [90.0, 330.0, 380.0, 740.0];
const TALK: [f32; 4] = [1420.0, 330.0, 490.0, 740.0];
const DID: [f32; 4] = [440.0, 330.0, 1000.0, 745.0];
/// Start, a third, two thirds and the end of something that takes so long, and a little after.
fn thirds(takes: u64) -> [u64; 5] {
    [0, takes / 3, takes * 2 / 3, takes, takes + 80]
}

#[test]
#[ignore = "draws on the screen"]
fn pictures_of_each_movement() {
    on_the_screen(async |drawn| {
        let (stage, window, page) = (&drawn.stage, &drawn.stage.window, drawn.stage.page());
        drawn.size(SIZES[0].1);
        wait(500).await;
        // From the press of a name or a place in the bar: its colours are whose page it goes to.
        if named("M1") {
            // Whose banner was seen before.
            for who in [LEO, NINA, ME] {
                drawn.page(who).await;
            }
            let to_room = || window.invoke_go("SOFA".into(), SettingsPage::None);
            let home = || window.invoke_go("".into(), SettingsPage::None);
            type Step<'a> = (&'a str, [f32; 2], &'a dyn Fn());
            let steps: [Step; 4] = [
                ("1-person", [1000.0, 560.0], &|| stage.opens(LEO)),
                ("2-another", [1000.0, 420.0], &|| stage.opens(NINA)),
                ("3-room", [45.0, 152.0], &to_room),
                ("4-home", [45.0, 70.0], &home),
            ];
            for (step, [x, y], does) in steps {
                let pressed = crate::Pressed::get(window);
                pressed.set_x(x);
                pressed.set_y(y);
                let from = Instant::now();
                does();
                for after in [60, 350, 600, 850, 1400] {
                    wait(u64::saturating_sub(after, from.elapsed().as_millis() as u64)).await;
                    let now = from.elapsed().as_millis();
                    drawn.save(&format!("move-M1-{step}-{now:04}"), ALL);
                }
            }
        }
        if named("M4") {
            drawn.again().await;
            wait(1500).await;
            drawn.film("M4", "1", &thirds(260), ALL, || {
                page.set_open(LEO.into());
                page.invoke_comes(LEO.into());
            });
        }
        // The whole of it, from when it comes: off, then the lights one by one, then what's on its way.
        if named("M7") {
            for (who, step) in [(ME, "1-mine"), (LEO, "2-theirs")] {
                drawn.again().await;
                stage.opens(who);
                so("all of it", || page.get_whole() && page.get_does()).await;
                let from = Instant::now();
                for after in [0, 150, 330, 520, 700, 900, 1100, 1350, 1600, 1900, 2300, 3200] {
                    wait(u64::saturating_sub(after, from.elapsed().as_millis() as u64)).await;
                    let now = from.elapsed().as_millis();
                    drawn.save(&format!("move-M7-{step}-{now:04}"), DID);
                }
            }
        }
        // One light on its way, by a held clock: the third.
        if named("M7b") {
            drawn.again().await;
            stage.opens(ME);
            so("all of it", || page.get_whole() && page.get_does()).await;
            let moments = [0, 560, 720, 760, 800, 870, 930, 980, 1100, 1300];
            drawn.film("M7b", "1", &moments, [450.0, 500.0, 560.0, 190.0], || {});
        }
        if named("M8") {
            drawn.again().await;
            drawn.page(ME).await;
            let around = [450.0, 330.0, 620.0, 360.0];
            drawn.film("M8", "1-points", &[0, 47, 93, 140, 200], around, || {
                drawn.points("Night owl, 2 November 2026", [0.5, 0.5]);
            });
            drawn.film("M8", "2-leaves", &[0, 47, 93, 140, 200], around, || drawn.away());
        }
        // The last room in common ends while I look: the comments come beside the accounts.
        if named("M9") {
            drawn.again().await;
            drawn.page(LEO).await;
            stage.tells(&format!("GET /api/people/{LEO}/statistics"), Answer::no(204));
            // Held from the moment it's known.
            let gone = || {
                page.set_does(false);
                page.set_may_do(false);
            };
            drawn.film("M9", "1", &thirds(200), ALL, gone);
        }
        if named("M6") {
            stage.opens(DAVI);
            so("him", || page.get_whole()).await;
            wait(1500).await;
            stage.tells(&format!("GET /api/people/{DAVI}"), Answer::no(404));
            page.invoke_try_again();
            so("nobody", || page.get_stand() == PageStand::Gone).await;
            let middle = [906.0, 367.0, 180.0, 180.0];
            drawn.film(
                "M6",
                "1",
                &[0, 500, 700, 1200, 1430, 1850, 2280, 2950, 3300, 3700],
                middle,
                || {},
            );
            drawn.save("gone-still", ALL);
        }
        if ["L1", "L2", "L3", "L4"].iter().any(|line| named(line)) {
            drawn.again().await;
            stage.tells("GET /api/rooms/SOFA/outside", Answer::ok(outside(LEO, 72)));
            drawn.page(LEO).await;
            let around = [250.0, 150.0, 480.0, 420.0];
            let sign = LIVE;
            drawn.film("L1", "1", &[0, 47, 93, 140], around, || {
                drawn.points(sign, [0.5, 0.5]);
            });
            drawn.film("L2", "1", &[20, 50, 80, 110, 160, 240], around, || {});
            wait(700).await;
            drawn.film("L4", "1", &[0, 60, 120, 180], around, || {
                window.window().dispatch_event(WindowEvent::PointerMoved {
                    position: LogicalPosition::new(460.0, 330.0),
                });
            });
            drawn.film("L3", "1", &[0, 200, 240, 280, 320, 360], around, || drawn.away());
        }
        if named("C1") {
            drawn.again().await;
            drawn.page(ME).await;
            drawn.film("C1", "1", &thirds(140), TALK, || {
                drawn.points(
                    "Gil, Yesterday: Thank you for the help with the second boss.",
                    [0.5, 0.7],
                );
            });
            drawn.film("C1", "2-goes", &thirds(140), TALK, || drawn.away());
        }
        if named("C2") {
            drawn.again().await;
            drawn.page(LEO).await;
            drawn.film("C2", "1-opens", &thirds(260), TALK, || page.invoke_write());
            drawn.writes("Good luck on Friday. Save me a seat.");
            drawn.film("C2", "2-closes", &thirds(240), TALK, || page.invoke_shut());
            drawn.film("C2", "3-answer", &thirds(260), TALK, || {
                page.invoke_answer("C2".into(), "Gil".into());
            });
        }
        if named("C3") {
            drawn.again().await;
            drawn.page(LEO).await;
            page.invoke_write();
            wait(500).await;
            for lines in [1, 2, 3, 6, 9] {
                let text: Vec<_> = (1..=lines).map(|line| format!("Line {line}")).collect();
                drawn.writes(&text.join("\n"));
                wait(400).await;
                drawn.save(&format!("move-C3-1-{lines:04}"), TALK);
            }
            drawn.writes(&"x ".repeat(230));
            wait(400).await;
            drawn.save("move-C3-2-0460", TALK);
        }
        if named("C4") {
            drawn.again().await;
            drawn.page(LEO).await;
            page.invoke_write();
            drawn.writes("Good luck on Friday. Save me a seat.");
            wait(500).await;
            let mut all = super::staged::on_leos();
            all.insert(0, (ME, 0, "Good luck on Friday. Save me a seat.", vec![]));
            let path = format!("/api/people/{LEO}/comments");
            for how in ["GET", "POST"] {
                stage.tells(
                    &format!("{how} {path}"),
                    Answer::ok(comments(true, &all, false, true)),
                );
            }
            page.invoke_post();
            so("it's there", || page.get_count() == 7).await;
            drawn.film("C4", "1", &thirds(300), TALK, || {});
        }
        if named("C5") {
            drawn.again().await;
            drawn.page(ME).await;
            let mut all = super::staged::on_mine();
            all.remove(1);
            stage.tells(
                "DELETE /api/comments/C1",
                Answer {
                    status: 204,
                    body: vec![],
                },
            );
            let left = Answer::ok(comments(true, &all, true, true));
            stage.tells(&format!("GET /api/people/{ME}/comments"), left);
            page.invoke_delete("C1".into());
            let leaving = || page.get_comments().iter().any(|one| one.leaves);
            so("it goes", leaving).await;
            drawn.film("C5", "1", &[0, 70, 140, 200, 240, 300, 400, 500], TALK, || {});
        }
        if named("C6") {
            drawn.again().await;
            drawn.page(LEO).await;
            page.invoke_write();
            wait(500).await;
            drawn.film("C6", "1-opens", &thirds(200), TALK, || drawn.clicks("Emojis"));
            wait(300).await;
            drawn.film("C6", "2-closes", &thirds(130), TALK, || drawn.clicks("Emojis"));
        }
        if named("C7") {
            drawn.again().await;
            drawn.page(ME).await;
            let off = Answer::ok(comments(false, &[], true, true));
            stage.tells("PUT /api/me/comments", off);
            page.invoke_take_comments(false);
            so("they're off", || !page.get_takes_comments()).await;
            drawn.film("C7", "1-off", &thirds(300), TALK, || {});
        }
        if ["E1", "E4"].iter().any(|line| named(line)) {
            drawn.again().await;
            drawn.page(ME).await;
            drawn.film("E1", "1-in", &[0, 65, 130, 195, 260, 340], ALL, || {
                page.invoke_edit()
            });
            wait(500).await;
            drawn.film("E1", "2-out", &[0, 65, 130, 195, 260, 340], ALL, || {
                page.invoke_stop()
            });
        }
        if named("E5") {
            drawn.again().await;
            drawn.editing().await;
            drawn.film("E5", "1-picture", &thirds(200), HEAD, || {
                page.invoke_change_picture()
            });
            wait(900).await;
            drawn.film("E5", "2-goes", &thirds(200), HEAD, || page.invoke_tool_cancel());
            wait(500).await;
            let top = [90.0, 30.0, 1820.0, 640.0];
            drawn.film("E6", "1-banner", &[0, 70, 140, 200, 250, 330], top, || {
                page.invoke_change_banner()
            });
            wait(900).await;
            drawn.film("E6", "2-goes", &[0, 70, 140, 200, 250, 330], top, || {
                page.invoke_tool_cancel()
            });
        }
        if named("E7") {
            drawn.again().await;
            drawn.editing().await;
            drawn.film("E7", "1-opens", &thirds(260), LEFT, || {
                drawn.clicks("Change Discord")
            });
            wait(300).await;
            drawn.film("E7", "2-closes", &thirds(260), LEFT, || page.set_account(-1));
            wait(300).await;
            drawn.film("E7", "3-adds", &thirds(260), LEFT, || page.set_account(-2));
        }
        if named("E8") {
            drawn.again().await;
            drawn.editing().await;
            let at = drawn.points("Move Steam, 1 of 4", [0.5, 0.5]);
            drawn.film("E8", "1-lifts", &[0, 60, 120, 180], LEFT, || {
                drawn.button(at, true);
                let position = LogicalPosition::new(at.x, at.y + 14.0);
                window
                    .window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
            });
            let to = LogicalPosition::new(at.x, at.y + 125.0);
            drawn.film("E8", "2-makes-room", &[0, 70, 140, 200], LEFT, || {
                window
                    .window()
                    .dispatch_event(WindowEvent::PointerMoved { position: to });
            });
            drawn.film("E8", "3-lands", &[0, 70, 140, 200, 280], LEFT, || {
                drawn.button(to, false)
            });
        }
        if named("E9") {
            drawn.again().await;
            drawn.editing().await;
            drawn.film("E9", "1", &[0, 45, 90, 130, 200], LEFT, || {
                drawn.clicks("Remove Discord")
            });
        }
        if named("E10") {
            drawn.again().await;
            drawn.editing().await;
            drawn.film("E10", "1", &thirds(200), HEAD, || {
                page.set_new_name("H".into());
                page.invoke_edited();
            });
        }
        if named("E11") {
            drawn.again().await;
            drawn.editing().await;
            drawn.about("Platformers and old films.");
            wait(300).await;
            let top = [90.0, 30.0, 1820.0, 320.0];
            stage.tells("PATCH /api/me/profile", Answer::ok(STAYS));
            drawn.film("E11", "1-saving", &[0, 100, 300], top, || page.invoke_save());
            page.invoke_stop();
            drawn.again().await;
            drawn.editing().await;
            drawn.about("Platformers and old films.");
            let saved = mine(true, |mine| mine["about"] = json!("Platformers and old films."));
            stage.tells("PATCH /api/me/profile", saved);
            page.invoke_save();
            so("it's saved", || !page.get_edits()).await;
            drawn.film("E11", "2-saved", &[0, 90, 180, 260, 340], ALL, || {});
        }
        if ["R1", "R2"].iter().any(|line| named(line)) {
            drawn.again().await;
            drawn.page(LEO).await;
            drawn.film("R2", "1", &[0, 50, 100, 160, 240], LEFT, || {
                drawn.points("Twitch: leoplays", [0.5, 0.5]);
            });
            drawn.film("R1", "1-room", &[0, 47, 93, 140], LEFT, || {
                drawn.points("Sofá, Moderator", [0.5, 0.5]);
            });
            let head = [800.0, 340.0, 440.0, 80.0];
            let at = drawn.points("Leave a comment", [0.5, 0.5]);
            drawn.film("R1", "2-button", &[0, 47, 93, 140], head, || {});
            drawn.film("R1", "3-pressed", &[0, 70, 140, 200], head, || {
                drawn.button(at, true)
            });
            drawn.button(LogicalPosition::new(700.0, 3.0), false);
        }
        if named("R3") {
            drawn.again().await;
            drawn.page(LEO).await;
            drawn.film("R3", "1-opens", &thirds(200), HEAD, || {
                drawn.clicks("Leo's previous names")
            });
            wait(300).await;
            drawn.film("R3", "2-closes", &thirds(200), HEAD, || {
                drawn.clicks("Leo's previous names")
            });
        }
        if named("R4") {
            drawn.again().await;
            drawn.page(LEO).await;
            let corner = [0.0, 760.0, 400.0, 320.0];
            drawn.film("R4", "1-opens", &thirds(200), corner, || drawn.clicks("Hugo"));
        }
        if named("R5") {
            drawn.again().await;
            drawn.page(ME).await;
            let asks = || {
                page.set_asks_about("C2".into());
                page.set_asks_answers(2);
                page.set_asks_to_delete(page.get_asks_to_delete() + 1);
            };
            drawn.film("R5", "1-asks", &thirds(200), ALL, asks);
            wait(400).await;
            drawn.film("R5", "2-goes", &thirds(200), ALL, || press(window, "Cancel"));
        }
        if named("R6") {
            drawn.again().await;
            drawn.page(ME).await;
            let around = [1400.0, 200.0, 520.0, 200.0];
            drawn.film("R6", "1-tip", &[0, 300, 380, 440, 500, 560, 700], around, || {
                drawn.points("Edit profile", [0.5, 0.5]);
            });
            let foot = [600.0, 860.0, 720.0, 220.0];
            drawn.film("R7", "1-copied", &[0, 70, 140, 200, 300], foot, || {
                drawn.clicks("Copy your code HUG0-5R2W");
            });
        }
    });
}

/// How evenly each of them moves, and how still the page is at rest.
#[test]
#[ignore = "draws on the screen"]
fn how_evenly_it_moves() {
    on_the_screen(async |drawn| {
        let (stage, window, page) = (&drawn.stage, &drawn.stage.window, drawn.stage.page());
        let sizes = SIZES.iter().filter(|(size, _)| size.is_empty());
        for (_, sides) in sizes {
            drawn.size(*sides);
            wait(800).await;
            let counted = async |what: &str, millis: u64| {
                drawn.frames.borrow_mut().clear();
                wait(millis).await;
                say(what, &drawn.frames.borrow());
            };
            counted("Home, at rest", 3000).await;
            drawn.page(ME).await;
            drawn.again().await;
            wait(1500).await;
            stage.opens(ME);
            counted("opens mine", 1300).await;
            counted("mine, at rest", 3000).await;
            stage.opens(LEO);
            counted("opens another", 1300).await;
            stage.opens(ME);
            counted("mine lights up", 3500).await;
            counted("it's all lit, at rest", 2000).await;
            stage.tells(&format!("GET /api/people/{LEO}/statistics"), every_one());
            stage.opens(LEO);
            counted("all 24 light up", 3500).await;
            counted("all 24 lit, at rest", 2000).await;
            drawn.points("Night owl, 2 January 2027", [0.5, 0.5]);
            counted("one is pointed at", 400).await;
            drawn.away();
            page.invoke_write();
            counted("the box opens", 400).await;
            page.invoke_shut();
            counted("the box closes", 400).await;
            stage.opens(ME);
            wait(1500).await;
            page.invoke_edit();
            counted("starts to change it", 500).await;
            page.set_account(-2);
            counted("an account opens", 400).await;
            page.set_account(-1);
            counted("an account closes", 400).await;
            page.invoke_change_banner();
            counted("the banner's tools", 500).await;
            counted("their pictures come", 1500).await;
            counted("the banner's tools, at rest", 1500).await;
            page.invoke_tool_cancel();
            counted("the tools go", 500).await;
            page.invoke_stop();
            counted("stops changing it", 500).await;
            // As many comments as there can be a whole evening of.
            let many: Vec<_> = (0..500)
                .map(|at| {
                    (
                        if at % 3 == 0 { NINA } else { LEO },
                        at,
                        "Great race last night. Same track on Tuesday?",
                        vec![],
                    )
                })
                .collect();
            stage.tells(
                &format!("GET /api/people/{LEO}/comments"),
                Answer::ok(comments(true, &many, false, true)),
            );
            stage.news(|now| now.comments_news += 1);
            drawn.page(LEO).await;
            so("all of them", || page.get_count() == 500).await;
            drawn.points("Leave a comment", [0.5, 6.0]);
            drawn.frames.borrow_mut().clear();
            let position = LogicalPosition::new(800.0, 700.0);
            for _ in 0..120 {
                window.window().dispatch_event(WindowEvent::PointerScrolled {
                    position,
                    delta_x: 0.0,
                    delta_y: -120.0,
                });
                wait(16).await;
            }
            say("500 comments scrolled", &drawn.frames.borrow());
            println!("{} are there by now", page.get_comments().row_count());
        }
    });
}
