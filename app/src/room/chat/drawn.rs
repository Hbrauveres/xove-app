//! The chat as it's really drawn, with made-up people, and how even its frames are. It needs a screen, so it only runs by
//! hand. The window stays under every other one.
use super::{tests::*, *};
use crate::{
    App, MarkMood, Place, Scene, Showing, Squares, made_up,
    room::tests::{now, place},
    rooms::{drawn::say, tests::press},
    streams::{Feeds, Screen, feed::tests::coloured},
};
use serde_json::json;
use slint::{
    LogicalPosition,
    platform::{PointerEventButton, WindowEvent},
    winit_030::{
        WinitWindowAccessor,
        winit::{platform::windows::EventLoopBuilderExtWindows, window::WindowLevel},
    },
};
use std::{path::PathBuf, time::Instant};
use xove_core::chat::News;

const SIX: &[&str] = &["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
/// As in the drawing: who, when and what.
const TALK: [(&str, &str, &str); 11] = [
    ("GIL", "21:04", "that boss fight 😅"),
    ("NINA", "21:05", "try the left door"),
    (
        "NINA",
        "21:05",
        "there's a key behind the statue, I missed it twice",
    ),
    ("DAVI", "21:06", "going right then"),
    ("GIL", "21:06", "😂"),
    (
        "LEO",
        "21:08",
        "this is the map I was talking about: https://maps.example.com/sofa",
    ),
    ("RAFA", "21:09", "I'll be back in 5, don't start without me"),
    ("NINA", "21:10", "ok"),
    (
        "DAVI",
        "21:11",
        "who's up for co-op after this one? we need four people and I already have the keys",
    ),
    ("GIL", "21:11", "me"),
    ("BIA", "21:12", "me too"),
];

pub async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

/// The same hour on the clock of whoever looks, wherever that is.
fn at(hour: &str) -> String {
    let (hours, minutes) = hour.split_once(':').unwrap();
    let number = |of: &str| of.parse::<i64>().unwrap();
    let minutes = (number(hours) * 60 + number(minutes) - clock::ahead() / 60).rem_euclid(24 * 60);
    format!("2027-01-01T{:02}:{:02}:00Z", minutes / 60, minutes % 60)
}

fn says(number: usize, who: &str, hour: &str, text: &str, answers: Option<usize>) -> News {
    let face = (who != "BIA").then(|| format!("/api/made-up/{who}"));
    let quoted = answers.map(|to| {
        let (who, _, text) = TALK[to];
        json!({ "message": format!("B{to}"), "code": who, "name": name(who), "text": text })
    });
    let all = json!({ "at": at(hour), "picture": face, "answers": quoted });
    sent(&format!("B{number}"), who, text, all)
}

pub fn talks() -> Vec<News> {
    let mut all: Vec<_> = TALK
        .iter()
        .enumerate()
        .map(|(number, (who, hour, text))| {
            let answers = [(3, 1), (9, 8)].into_iter().find(|one| one.0 == number);
            says(number, who, hour, text, answers.map(|one| one.1))
        })
        .collect();
    all.push(reacts(4, &[("😂", &["NINA", "BIA"])]));
    all.push(reacts(8, &[("🔥", &["GIL", "HUGO"]), ("👍", &["NINA"])]));
    all
}

fn reacts(number: usize, all: &[(&str, &[&str])]) -> News {
    let people = |codes: &[&str]| {
        let all = codes
            .iter()
            .map(|code| json!({ "code": code, "name": name(code) }));
        all.collect::<Vec<_>>()
    };
    let all = all
        .iter()
        .map(|(emoji, codes)| json!({ "emoji": emoji, "people": people(codes) }));
    let all: Vec<_> = all.collect();
    let now = json!({ "room": "SOFA", "message": format!("B{number}"), "reactions": all });
    News::Reacted(serde_json::from_value(now).unwrap())
}

fn types(who: &str, on: bool) -> News {
    let types = json!({ "room": "SOFA", "code": who, "name": name(who), "on": on });
    News::Types(serde_json::from_value(types).unwrap())
}

/// Five hundred of them, with faces, emojis, links and reactions.
fn many() -> Vec<News> {
    let words = (0..500).map(|number| {
        let (who, _, text) = TALK[number % TALK.len()];
        let hour = format!("{:02}:{:02}", 12 + number / 60, number % 60);
        says(number, who, &hour, text, None)
    });
    let reactions = (0..500).step_by(4).map(|number| {
        let some: Vec<(&str, &[&str])> = MANY[..3 + number % 7]
            .iter()
            .map(|one| (*one, &["GIL"][..]))
            .collect();
        reacts(number, &some)
    });
    words.chain(reactions).collect()
}

pub struct Stage {
    pub window: AppWindow,
    desk: Desk,
    pub inside: crate::room::Inside,
    pub work: Handle,
    pub api: Api,
    pub now: watch::Sender<Now>,
    pub toasts: ToastLine,
    chat: watch::Sender<Chat>,
    made: Rc<RefCell<Vec<(Instant, Duration)>>>,
    folder: PathBuf,
}

impl Stage {
    fn hears(&self, all: impl IntoIterator<Item = News>) {
        self.chat.send_modify(|chat| {
            for one in all {
                chat.hears(one);
            }
        });
    }

    pub fn begins(&self, all: Vec<News>) {
        for room in [None, Some("SOFA".into())] {
            self.chat.send_modify(|chat| {
                chat.is_in(room.as_ref());
            });
            self.desk.draw();
        }
        self.hears(all);
        self.desk.draw();
        Shown::get(&self.window).invoke_comes();
    }

    /// What the API says of the room from outside, and of who belongs to it, is heard from here on.
    pub fn answers(&self) {
        let (mut answers, hears) = (self.inside.answers().unwrap(), self.inside.clone());
        slint::spawn_local(async move {
            while let Some(answer) = answers.recv().await {
                hears.answered(answer);
                hears.follow();
            }
        })
        .unwrap();
    }

    pub fn point(&self, what: &str) {
        let [x, y, wide, tall] = place(&self.window, what);
        let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
        let window = self.window.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
    }

    pub fn save(&self, name: &str) {
        let picture = self.window.window().take_snapshot().unwrap();
        image::RgbaImage::from_raw(picture.width(), picture.height(), picture.as_bytes().to_vec())
            .unwrap()
            .save(self.folder.join(format!("{name}.png")))
            .unwrap();
    }

    /// What's done, and how even the frames were for as long as it moves. After that only the cloth does, and slower.
    async fn measures(&self, what: &str, millis: u64, done: impl FnOnce()) {
        wait(700).await;
        self.made.borrow_mut().clear();
        let began = Instant::now();
        done();
        wait(millis + 100).await;
        let all = self.made.borrow();
        let moved = all
            .iter()
            .take_while(|one| one.0 - began <= Duration::from_millis(millis));
        say(what, &moved.copied().collect::<Vec<_>>());
    }
}

/// A window with the chat, and streams on its stage.
pub fn stage(made_by: impl AsyncFnOnce(Stage) + 'static) {
    let folder = PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
    let faces = PathBuf::from(crate::setting("XOVE_FACES").expect("XOVE_FACES"));
    let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
    events.with_any_thread(true);
    let level = if edge() {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::AlwaysOnBottom
    };
    crate::window::drawn_by(xove_design::has_graphics_card())
        .with_winit_event_loop_builder(events)
        .with_winit_window_attributes_hook(move |window| window.with_active(false).with_window_level(level))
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
    let room = crate::RailRoom {
        code: "SOFA".into(),
        name: "Sofá".into(),
        letters: "So".into(),
        people: 7,
        live: true,
        ..Default::default()
    };
    window.set_open_room(room.clone());
    window.set_rooms(ModelRc::new(VecModel::from(vec![room])));
    window.set_open("SOFA".into());
    window.set_in_room("SOFA".into());
    crate::Sharing::get(&window).set_can(true);
    crate::rooms::lights(&window);
    crate::rooms::names(&window);
    let work = tokio::runtime::Runtime::new().unwrap();
    let (api, _) = made_up::api(move |what| {
        if let Some(known) = crate::moderate::drawn::known(what) {
            return made_up::Answer::ok(known);
        }
        let face = what.strip_prefix("GET /api/made-up/").map(str::to_lowercase);
        let face = face.and_then(|who| std::fs::read(faces.join(format!("face-{who}.webp"))).ok());
        face.map_or_else(|| made_up::Answer::no(404), made_up::Answer::ok)
    });
    let (core, _following) = xove_core::live::start(api.clone());
    let (wants, _wanted) = watch::channel(Default::default());
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let inside = crate::room::connect(&window, work.handle(), &api, &core, &screen, wants);
    let mut known = now("", &[]);
    known.rooms[0].role = Role::Owner;
    let (tells_now, hears_now) = watch::channel(known);
    let (chat, hears_chat) = watch::channel(Chat::default());
    let hears = Hears {
        now: hears_now,
        chat: hears_chat,
    };
    let toasts = signing_toasts(&window);
    crate::emojis::connect(&window);
    let (desk, mut later) = Desk::new(&window, work.handle(), &api, &core, hears, &inside, &toasts);
    xove_design::typing_lights!(&window, xove_design::Strikes::new(3));
    let background = xove_design::background_of!(&window);
    let (drawn, steps) = (screen.clone(), screen.clone());
    background.before(move || steps.step());
    background.on_card(move |card| drawn.draw_on(card));
    let made: Rc<RefCell<Vec<(Instant, Duration)>>> = Rc::default();
    let told = made.clone();
    background.on_frame(move |took| told.borrow_mut().push((Instant::now(), took)));
    window.show().unwrap();
    let following = desk.clone();
    slint::spawn_local(async move {
        let mut news = following.0.chat.clone();
        loop {
            following.draw();
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Some(one) = later.recv() => following.hears(one),
            }
        }
    })
    .unwrap();
    slint::spawn_local(async move {
        let (handle, _kept) = (work.handle().clone(), (work, background));
        wait(500).await;
        for which in ["BIA screen", "LEO camera", "RAFA screen"] {
            coloured(&feeds, &super::super::which(which).unwrap());
        }
        let all = now("BIA screen,LEO camera,RAFA screen", SIX);
        inside.show(&window, &all, &Pictures::default());
        tells_now.send_modify(|now| now.room = all.room.clone());
        made_by(Stage {
            window,
            desk,
            inside,
            work: handle,
            api,
            now: tells_now,
            toasts,
            chat,
            made,
            folder,
        })
        .await;
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}

/// Asked to be over the others, for Windows to show every frame of it. All but an edge of it is then out of the screen, so
/// that nobody's work is under it.
fn edge() -> bool {
    crate::setting("XOVE_EDGE").is_some()
}

/// On the fastest screen, at a side with no other screen beside it.
fn to_the_edge(window: &AppWindow) {
    const SEEN: i32 = 60;
    window.window().with_winit_window(|window| {
        let screens: Vec<_> = window
            .available_monitors()
            .map(|one| {
                let (at, size) = (one.position(), one.size());
                (
                    [at.x, at.y, size.width as i32, size.height as i32],
                    one.refresh_rate_millihertz().unwrap_or_default(),
                )
            })
            .collect();
        let size = window.outer_size();
        let (wide, tall) = (size.width as i32, size.height as i32);
        let over = |x: i32, y: i32, of: &[i32; 4]| {
            let across = (x + wide).min(of[0] + of[2]) - x.max(of[0]);
            let down = (y + tall).min(of[1] + of[3]) - y.max(of[1]);
            across > 0 && down > 0
        };
        let mut fastest: Vec<_> = (0..screens.len()).collect();
        fastest.sort_by_key(|at| std::cmp::Reverse(screens[*at].1));
        let place = fastest.iter().find_map(|at| {
            let [x, y, across, down] = screens[*at].0;
            [
                [x + across - SEEN, y],
                [x - wide + SEEN, y],
                [x, y - tall + SEEN],
                [x, y + down - SEEN],
            ]
            .into_iter()
            .find(|[x, y]| {
                screens
                    .iter()
                    .enumerate()
                    .all(|(other, one)| other == *at || !over(*x, *y, &one.0))
            })
            .map(|place| (place, screens[*at].1))
        });
        let ([x, y], rate) = place.expect("a side with nothing beside it");
        println!("at the edge of a screen of {} Hz", rate / 1000);
        window.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(x, y));
    });
}

fn signing_toasts(window: &AppWindow) -> ToastLine {
    crate::signing::toasts(window)
}

pub fn sized(window: &AppWindow, wide: f32, tall: f32) {
    let pixels = |side: f32| (side * window.window().scale_factor()) as u32;
    window
        .window()
        .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
}

#[test]
#[ignore = "needs a screen, and folders for the pictures and the faces"]
fn pictures_of_the_chat() {
    stage(async |stage| {
        let only = crate::setting("XOVE_ONLY").unwrap_or_default();
        let window = stage.window.clone_strong();
        let shown = Shown::get(&window);
        let number = |at: usize| shown.get_rows().row_data(at).unwrap().id;
        for (size, wide, tall) in [("full-hd", 1920.0, 1080.0), ("smallest", 1280.0, 720.0)] {
            sized(&window, wide, tall);
            for name in [
                "talk",
                "tools",
                "menu",
                "sure",
                "lots",
                "lots-next",
                "lots-end",
                "none",
                "emojis",
                "reply",
                "fail",
                "up",
                "typing",
                "typing-two",
                "typing-lit",
                "hidden",
                "many",
                "many-hidden",
                "long",
                "long-names",
                "hides-150",
                "hides-300",
                "hides-500",
                "opens-200",
                "opens-450",
                "opens-700",
            ] {
                if !only.is_empty() && !only.split(',').any(|one| one == name) {
                    continue;
                }
                window.window().dispatch_event(WindowEvent::PointerExited);
                shown.invoke_set_open(true);
                shown.invoke_stop_answering();
                shown.set_text("".into());
                shown.invoke_typed();
                stage.begins(if name == "none" { Vec::new() } else { talks() });
                wait(900).await;
                match name {
                    "tools" => stage.point("Davi: who's up for co-op after this one? we need four people and I already have the keys"),
                    "menu" | "sure" => {
                        stage.point("Gil: me");
                        wait(200).await;
                        press(&window, "More");
                        wait(300).await;
                        if name == "sure" {
                            press(&window, "Delete");
                        }
                    }
                    "lots" | "lots-next" | "lots-end" => {
                        let all: Vec<(&str, &[&str])> = MANY.iter().map(|one| (*one, &["GIL", "NINA"][..])).collect();
                        stage.hears([reacts(8, &all)]);
                        let times = ["lots", "lots-next", "lots-end"].iter().position(|one| *one == name);
                        for _ in 0..times.unwrap() {
                            wait(600).await;
                            press(&window, "More reactions");
                        }
                    }
                    "emojis" => press(&window, "Emojis"),
                    "reply" => shown.invoke_answer(number(8)),
                    "fail" => {
                        stage.hears([says(20, "HUGO", "21:12", "I have to go, see you tomorrow", None), says(21, "HUGO", "21:13", "good game", None)]);
                        stage.chat.send_modify(|chat| {
                            let end = chat.messages.len();
                            let again = tokio::time::Instant::now() + Duration::from_secs(9);
                            for (at, why, again) in [(end - 2, "Xovê isn't connected.", None), (end - 1, "Too many messages. Wait a moment.", Some(again))] {
                                chat.messages[at].sending = Sending::Failed { why: why.into(), again };
                            }
                        });
                    }
                    "up" => {
                        stage.begins(many());
                        wait(300).await;
                        let [x, y, wide, tall] = place(&window, "Messages");
                        let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
                        window.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: 400.0 });
                        window.window().dispatch_event(WindowEvent::PointerExited);
                        wait(300).await;
                        stage.hears([says(900, "LEO", "21:13", "one", None), says(901, "LEO", "21:13", "two", None)]);
                    }
                    "typing" => stage.hears([types("NINA", true)]),
                    "typing-two" => stage.hears([types("NINA", true), types("GIL", true)]),
                    "typing-lit" => {
                        // All three at once, and they stay.
                        let lights = TypingLights::get(&window);
                        lights.on_first(|_| 1);
                        lights.on_strike(|_| Strike { top: 1.0, fades: 400_000, next: 400_000 });
                        stage.hears([types("NINA", true), types("GIL", true)]);
                    }
                    "hidden" => {
                        shown.invoke_set_open(false);
                        wait(900).await;
                        stage.hears((30..33).map(|at| says(at, "LEO", "21:14", "one more", None)));
                    }
                    "many" | "many-hidden" => {
                        press(&window, "Multiview");
                        wait(900).await;
                        shown.invoke_set_open(name == "many");
                    }
                    "long-names" => {
                        let long = "Maria Aparecida of the Long Names";
                        let quoted = json!({ "message": "B8", "code": "LEO", "name": long, "text": "who's up for co-op after this one?" });
                        stage.hears([
                            sent("L1", "LEO", "I am", json!({ "name": long, "answers": quoted })),
                            sent("L2", "LEO", "😂😂😂", json!({ "name": long, "at": at("21:30") })),
                            types("NINA", true),
                        ]);
                        let types = json!({ "room": "SOFA", "code": "LEO", "name": long, "on": true });
                        stage.hears([News::Types(serde_json::from_value(types).unwrap())]);
                    }
                    "long" => {
                        shown.set_text("one line\nand another, which is long enough to go on in the next one\nthird\nfourth\nfifth\nsixth\nseventh".into());
                        shown.invoke_typed();
                    }
                    _ if name.starts_with("hides") || name.starts_with("opens") => {
                        if name.starts_with("opens") {
                            shown.invoke_set_open(false);
                            wait(1300).await;
                        }
                        shown.invoke_set_open(name.starts_with("opens"));
                        wait(name.rsplit_once('-').unwrap().1.parse().unwrap()).await;
                    }
                    _ => {}
                }
                if !name.starts_with("hides") && !name.starts_with("opens") {
                    wait(1100).await;
                }
                stage.save(&format!("chat-{name}-{size}"));
                match name {
                    "menu" | "emojis" => {
                        let position = LogicalPosition::new(300.0, 300.0);
                        let button = PointerEventButton::Left;
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerPressed { position, button });
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerReleased { position, button });
                    }
                    "sure" => press(&window, "Cancel"),
                    "many" | "many-hidden" => press(&window, "One stream"),
                    _ => {}
                }
                wait(300).await;
            }
        }
    });
}

#[test]
#[ignore = "needs a screen, and folders for the pictures and the faces"]
fn frames_of_the_chat() {
    stage(async |stage| {
        let window = stage.window.clone_strong();
        let shown = Shown::get(&window);
        println!("part {}", App::get(&window).get_part());
        for (size, wide, tall) in [("1080p", 1920.0, 1080.0), ("1440p", 2560.0, 1440.0)] {
            sized(&window, wide, tall);
            if edge() {
                wait(200).await;
                to_the_edge(&window);
            }
            stage.begins(many());
            for streams in ["one stream", "multiview"] {
                if streams == "multiview" {
                    press(&window, "Multiview");
                }
                let named = |what: &str| format!("{what}, {streams}, {size}");
                stage.measures(&named("nothing"), 600, || {}).await;
                stage
                    .measures(&named("hides"), 820, || shown.invoke_set_open(false))
                    .await;
                stage
                    .measures(&named("opens"), 980, || shown.invoke_set_open(true))
                    .await;
                shown.invoke_set_open(false);
                wait(1000).await;
                stage.hears([types("NINA", true)]);
                let later = stage.chat.clone();
                stage
                    .measures(&named("opens, one comes, types"), 980, || {
                        shown.invoke_set_open(true);
                        let mut at = 1000;
                        Timer::single_shot(Duration::from_millis(700), move || {
                            at += 1;
                            later.send_modify(|chat| {
                                chat.hears(says(at, "LEO", "21:20", "starting in a minute", None));
                            });
                        });
                    })
                    .await;
                stage
                    .measures(&named("typing"), 1000, || stage.hears([types("NINA", true)]))
                    .await;
                stage.hears([types("NINA", false)]);
                stage
                    .measures(&named("reactions"), 340, || press(&window, "More reactions"))
                    .await;
            }
            press(&window, "One stream");
        }
    });
}
