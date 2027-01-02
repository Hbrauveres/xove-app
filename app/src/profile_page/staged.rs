//! A window with the people of the page's drawing, whose API is on this PC: for the tests, and for the pictures.
use super::*;
use crate::{
    Showing,
    made_up::{self, Answer, Asked},
    room::tests::now,
};
use serde_json::{Value, json};
use slint::LogicalSize;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::runtime::Runtime;

pub const ME: &str = "HUG05R2W";
pub const LEO: &str = "LE0X9T4M";
pub const NINA: &str = "N1NA77QX";
pub const GIL: &str = "G1L4MM20";
pub const RAFA: &str = "RAFA0001";
pub const DAVI: &str = "DAV13RTY";

/// What the API answers, by what it's asked. What isn't here is a 404.
pub type Says = Arc<Mutex<HashMap<String, Answer>>>;

pub struct Stage {
    pub window: AppWindow,
    pub says: Says,
    pub asked: Arc<Mutex<Vec<Asked>>>,
    pub news: watch::Sender<Now>,
    pub model: Rc<VecModel<crate::RailRoom>>,
    /// Mine, for the rail.
    face: Image,
    _work: Runtime,
}

fn ago(minutes: i64) -> String {
    let then = Timestamp::now().as_second() - minutes * 60;
    Timestamp::from_second(then).unwrap().to_string()
}

fn name_of(code: &str) -> &'static str {
    match code {
        ME => "Hugo",
        LEO => "Leo",
        NINA => "Nina",
        GIL => "Gil",
        RAFA => "Rafa",
        DAVI => "Davi",
        _ => unreachable!("{code}"),
    }
}

/// Where the picture of someone is, when there are pictures.
fn picture(code: &str, pictures: bool) -> Value {
    if pictures {
        json!(format!("/api/people/{code}/picture?v=1"))
    } else {
        Value::Null
    }
}

fn profile(code: &str, pictures: bool) -> Value {
    let account = |network: &str, handle: &str, url: &str| json!({ "network": network, "handle": handle, "url": if url.is_empty() { Value::Null } else { json!(url) } });
    let (joined, before, about, dots, accounts) = match code {
        ME => (
            "2026-10-12",
            vec!["Huguinho", "hugo_r"],
            "Platformers, old films and too much coffee. Usually around after nine.",
            [("#3f7be0", 20, 40), ("#e0744a", 82, 55)].to_vec(),
            vec![
                account("STEAM", "hugo_r", "https://steamcommunity.com/id/hugo_r"),
                account("DISCORD", "hugo.r", ""),
                account("GITHUB", "hugo-r", "https://github.com/hugo-r"),
                account("YOUTUBE", "Hugo plays", "https://youtube.com/@hugoplays"),
            ],
        ),
        LEO => (
            "2026-09-03",
            vec!["Leozin", "leo_77", "Captain Leo"],
            "Racing games on weekdays, my dog on camera the rest of the time.",
            [("#8a63d9", 12, 30), ("#d0607a", 52, 50), ("#e0744a", 92, 40)].to_vec(),
            vec![
                account("TWITCH", "leoplays", "https://twitch.example.test/leoplays"),
                account("YOUTUBE", "Leo on track", "https://youtube.example.test/leo"),
                account("STEAM", "leo", "https://steam.example.test/leo"),
                account("DISCORD", "leo.77", ""),
                account("XBOX", "Leo 77", ""),
                account(
                    "INSTAGRAM",
                    "leo.and.the.dog",
                    "https://instagram.example.test/leo",
                ),
            ],
        ),
        GIL => (
            "2026-11-02",
            vec![],
            "Here for the films.",
            [("#22543d", 20, 50), ("#b7d36b", 85, 40)].to_vec(),
            vec![account("REDDIT", "gil_m", "https://reddit.example.test/gil_m")],
        ),
        _ => (
            "2026-12-28",
            vec![],
            "",
            [("#1f8fb0", 15, 60), ("#5b2a86", 80, 40)].to_vec(),
            vec![],
        ),
    };
    let dots: Vec<_> = dots
        .iter()
        .map(|(colour, x, y)| json!({ "colour": colour, "x": x, "y": y, "strength": 50 }))
        .collect();
    let has_image = code == ME && pictures;
    json!({
        "code": code, "name": name_of(code), "previousNames": before, "about": if about.is_empty() { Value::Null } else { json!(about) },
        "accounts": accounts, "picture": picture(code, pictures), "joined": joined, "admin": code == ME, "founder": code == ME || code == LEO,
        "banner": if has_image { json!("/api/people/HUG05R2W/banner?v=1") } else { Value::Null },
        "bannerColours": { "type": "spots", "colours": dots },
        "bannerShows": if has_image { "image" } else { "colours" }, "bannerPixels": false,
    })
}

/// What the API has of each of them.
fn as_it_begins(pictures: bool) -> HashMap<String, Answer> {
    let of = |code: &str, all: &[Wrote]| {
        let what = format!("GET /api/people/{code}/comments");
        (what, Answer::ok(comments(true, all, code == ME, pictures)))
    };
    let mut says = HashMap::from([
        ("GET /api/me/profile".to_owned(), mine(pictures, |_| {})),
        of(ME, &on_mine()),
        of(LEO, &on_leos()),
    ]);
    let rooms = |all: &[(&str, &str, &str)]| {
        let all = all
            .iter()
            .map(|(code, name, role)| json!({ "code": code, "name": name, "picture": null, "role": role }));
        Answer::ok(Value::from_iter(all).to_string())
    };
    if pictures {
        let recent = |of: &str, name: &str, cut: &str, [x, y, w, h]: [u32; 4], used: bool| {
            json!({
                "code": name, "width": 1280, "height": 720, "crop": { "x": x, "y": y, "w": w, "h": h }, "inUse": used,
                "original": format!("/api/me/{of}/{name}?v=1"), "cut": format!("/api/me/{of}/{cut}?v=1"),
            })
        };
        let faces = json!([
            recent("picture", "canal", "hugo", [304, 48, 351, 351], true),
            recent("picture", "sea", "sea-face", [528, 12, 480, 480], false),
        ]);
        let banners = json!([recent("banner", "sea", "banner", [0, 110, 1280, 384], true)]);
        says.extend([
            (
                "GET /api/me/picture/recent".to_owned(),
                Answer::ok(faces.to_string()),
            ),
            (
                "GET /api/me/banner/recent".to_owned(),
                Answer::ok(banners.to_string()),
            ),
        ]);
    }
    for code in [ME, LEO, NINA] {
        says.insert(format!("GET /api/people/{code}/statistics"), did(code));
    }
    for code in [LEO, NINA, GIL, RAFA, DAVI] {
        let what = format!("GET /api/people/{code}");
        says.insert(what.clone(), Answer::ok(profile(code, pictures).to_string()));
        let together = match code {
            LEO => rooms(&[("SOFA", "Sofá", "MODERATOR"), ("FRI", "Friday games", "OWNER")]),
            _ => rooms(&[("SOFA", "Sofá", "MEMBER")]),
        };
        says.insert(what + "/rooms", together);
        if code != LEO {
            says.extend([of(code, &[])]);
        }
    }
    says
}

/// What an achievement counts to, in the API's order.
const GOALS: [(&str, u64); 24] = [
    ("FIRST_STREAM", 1),
    ("HUNDRED_HOURS", 360_000),
    ("NIGHT_OWL", 5),
    ("FULL_HOUSE", 1),
    ("ROOM_BUILDER", 1),
    ("CHATTERBOX", 1000),
    ("FOUNDER", 1),
    ("MULTI_VIEWER", 3600),
    ("FRONT_ROW", 900_000),
    ("FACE_TO_FACE", 1),
    ("MARATHON", 21_600),
    ("DOUBLE_FEATURE", 1),
    ("MOVIE_NIGHT", 10_800),
    ("BIG_SCREEN", 36_000),
    ("SIDE_BY_SIDE", 1),
    ("EARLY_BIRD", 10),
    ("HOST", 10),
    ("REGULAR", 30),
    ("TRUSTED", 1),
    ("NEIGHBOUR", 5),
    ("GOOD_ANSWER", 100),
    ("CROWD_PLEASER", 10),
    ("ON_THE_AIR", 36_000),
    ("WELL_WISHER", 10),
];

/// The four numbers, what was earned and its day, and what's on its way.
pub fn said(numbers: [u64; 4], earned: &[(&str, &str)], on_the_way: &[(&str, u64)]) -> Answer {
    let all = GOALS.iter().map(|(what, goal)| {
        let day = earned.iter().find(|(one, _)| one == what).map(|(_, day)| day);
        let have = on_the_way.iter().find(|(one, _)| one == what);
        let have = have.map_or(if day.is_some() { *goal } else { 0 }, |(_, have)| *have);
        let mut one = json!({ "what": what, "goal": goal, "have": have });
        if let Some(day) = day {
            one["earnedAt"] = json!(format!("{day}T12:00:00Z"));
        }
        one
    });
    let [streamed, watched, streams, messages] = numbers;
    let said = json!({
        "streamedSeconds": streamed, "watchedSeconds": watched, "streams": streams, "messages": messages,
        "achievements": Value::from_iter(all),
    });
    Answer::ok(said.to_string())
}

/// All of them, earned.
pub fn every_one() -> Answer {
    let all: Vec<_> = GOALS.iter().map(|(what, _)| (*what, "2027-01-02")).collect();
    said([461_000, 771_300, 96, 3400], &all, &[])
}

pub fn did(code: &str) -> Answer {
    const HOUR: u64 = 3600;
    match code {
        ME => said(
            [128 * HOUR, 214 * HOUR, 96, 3400],
            &[
                ("FIRST_STREAM", "2026-10-12"),
                ("HUNDRED_HOURS", "2026-12-09"),
                ("NIGHT_OWL", "2026-11-02"),
                ("FULL_HOUSE", "2026-11-20"),
                ("ROOM_BUILDER", "2026-10-12"),
                ("CHATTERBOX", "2026-11-15"),
                ("FOUNDER", "2026-10-12"),
            ],
            &[
                ("MULTI_VIEWER", 42 * 60),
                ("FRONT_ROW", 214 * HOUR),
                ("MOVIE_NIGHT", 2 * HOUR),
                ("EARLY_BIRD", 4),
                ("HOST", 6),
                ("REGULAR", 22),
                ("NEIGHBOUR", 3),
                ("GOOD_ANSWER", 61),
                ("CROWD_PLEASER", 4),
                ("ON_THE_AIR", 7 * HOUR),
                ("WELL_WISHER", 3),
                ("BIG_SCREEN", 5 * HOUR),
            ],
        ),
        LEO => said(
            [231 * HOUR, 96 * HOUR, 164, 870],
            &[
                ("FIRST_STREAM", "2026-09-04"),
                ("FACE_TO_FACE", "2026-09-04"),
                ("MARATHON", "2026-09-19"),
                ("FULL_HOUSE", "2026-10-03"),
                ("ROOM_BUILDER", "2026-09-05"),
                ("TRUSTED", "2026-10-14"),
                ("FOUNDER", "2026-09-03"),
                ("HUNDRED_HOURS", "2026-10-30"),
                ("DOUBLE_FEATURE", "2026-09-11"),
                ("CROWD_PLEASER", "2026-12-01"),
                ("ON_THE_AIR", "2026-09-20"),
            ],
            &[
                ("MULTI_VIEWER", 20 * 60),
                ("NIGHT_OWL", 4),
                ("CHATTERBOX", 870),
                ("REGULAR", 26),
                ("FRONT_ROW", 96 * HOUR),
            ],
        ),
        _ => said(
            [0, 6 * HOUR, 0, 35],
            &[("SIDE_BY_SIDE", "2026-12-29")],
            &[("FRONT_ROW", 6 * HOUR), ("CHATTERBOX", 35)],
        ),
    }
}

/// My own, changed.
pub fn mine(pictures: bool, change: impl FnOnce(&mut Value)) -> Answer {
    let mut mine = profile(ME, pictures);
    change(&mut mine);
    Answer::ok(json!({ "profile": mine, "nextNameChangeAt": null }).to_string())
}

pub fn own(change: impl FnOnce(&mut Value)) -> Answer {
    mine(false, change)
}

/// What someone wrote: who, how many minutes ago, the words, and the answers, each with its own code.
type Wrote<'a> = (&'a str, i64, &'a str, Vec<(&'a str, i64, &'a str)>);

const DAY: i64 = 24 * 60;

pub fn comments(on: bool, all: &[Wrote], on_mine: bool, pictures: bool) -> String {
    let one = |code: String, (who, minutes, text): (&str, i64, &str), replies: Vec<Value>| {
        json!({
            "code": code, "author": who, "name": name_of(who), "picture": picture(who, pictures), "text": text,
            "at": ago(minutes), "canDelete": on_mine || who == ME, "replies": replies,
        })
    };
    // Each keeps its code when another one comes or goes.
    let place = |at: usize, text: &str| {
        let known = [self::on_mine(), on_leos()]
            .iter()
            .find_map(|all| all.iter().position(|one| one.2 == text));
        known.map_or_else(|| format!("N{at}"), |known| format!("C{known}"))
    };
    let count: usize = all.iter().map(|one| 1 + one.3.len()).sum();
    // The API has the oldest first.
    let all: Vec<_> = all
        .iter()
        .enumerate()
        .rev()
        .map(|(at, (who, minutes, text, answers))| {
            let code = place(at, text);
            let answers = answers.iter().enumerate();
            let answers = answers.map(|(answer, said)| one(format!("{code}R{answer}"), *said, vec![]));
            one(code.clone(), (who, *minutes, text), answers.collect())
        })
        .collect();
    json!({ "on": on, "count": count, "comments": all }).to_string()
}

pub fn on_mine() -> Vec<Wrote<'static>> {
    vec![
        (
            NINA,
            20,
            "That last jump took you forty tries. I counted.",
            vec![],
        ),
        (
            GIL,
            DAY,
            "Thank you for the help with the second boss.",
            vec![(ME, DAY, "Any time.")],
        ),
        (
            LEO,
            3 * DAY,
            "Co-op on Friday?",
            vec![
                (ME, 3 * DAY, "Yes, after nine."),
                (LEO, 3 * DAY, "I'll bring the dog."),
            ],
        ),
        (
            RAFA,
            14 * DAY,
            "The film you picked was worth staying up for. The next one is mine, and it has whales in it, so nobody gets to complain.",
            vec![],
        ),
        (DAVI, 35 * DAY, "Good game.", vec![]),
    ]
}

pub fn on_leos() -> Vec<Wrote<'static>> {
    vec![
        (NINA, 180, "Great race last night.", vec![]),
        (
            ME,
            DAY,
            "How is the dog?",
            vec![(LEO, DAY, "Asleep on my keyboard.")],
        ),
        (
            GIL,
            14 * DAY,
            "Same track on Tuesday?",
            vec![(LEO, 14 * DAY, "Tuesday works.")],
        ),
        (DAVI, 35 * DAY, "Welcome to Sofá.", vec![]),
    ]
}

/// My rooms: I own Sofá, where Leo is live with others, and I'm not in any.
fn world(pictures: bool) -> Now {
    let face =
        |code: &str| json!({ "code": code, "name": name_of(code), "picture": picture(code, pictures) });
    let room = |code: &str, name: &str, role: &str, people: u32, here: &[&str], live: bool| {
        let here: Vec<_> = here.iter().map(|code| face(code)).collect();
        let streams = if live {
            json!([{ "code": LEO, "kind": "camera" }])
        } else {
            json!([])
        };
        serde_json::from_value(json!({
            "code": code, "name": name, "picture": null, "role": role, "people": people, "live": live, "here": here,
            "streams": streams,
        }))
        .unwrap()
    };
    Now {
        me: serde_json::from_value(
            json!({ "code": ME, "name": "Hugo", "picture": picture(ME, pictures), "status": "MEMBER" }),
        )
        .unwrap(),
        rooms: vec![
            room("SOFA", "Sofá", "OWNER", 7, &[LEO, RAFA, GIL, NINA], true),
            room("FRI", "Friday games", "MEMBER", 0, &[], false),
            room("MOV", "Movies", "MODERATOR", 0, &[], false),
        ],
        ..Now {
            link: Link::Live,
            loaded: true,
            ..Now::default()
        }
    }
}

/// The same with me seated in Sofá, which is known from inside then.
/// Their room from outside, with a camera of this person's on for so many minutes: brown with something dark in the middle.
pub fn outside(code: &str, minutes: i64) -> String {
    let since = Timestamp::from_second(Timestamp::now().as_second() - minutes * 60).unwrap();
    // Three bytes are four letters, so each point is the same four.
    let point = |at: usize| {
        if (8..24).contains(&(at % 32)) {
            "DAwO"
        } else {
            "loJq"
        }
    };
    let colours: String = (0..32 * 18).map(point).collect();
    json!({
        "total": 20, "taken": 1, "waiting": 0, "people": [],
        "streams": [{ "kind": "camera", "code": code, "name": "Leo", "picture": null, "since": since.to_string(),
            "cover": colours }],
    })
    .to_string()
}

pub fn seated(before: &Now) -> Now {
    let inside = now("LEO camera,BIA screen", &["LEO", "BIA"]);
    let mut room = inside.room.unwrap();
    for one in &mut room.streams {
        if one.code == "LEO" {
            one.code = LEO.into();
            one.since = Timestamp::from_second(Timestamp::now().as_second() - 72 * 60).unwrap();
        }
    }
    for one in &mut room.here {
        match one.code.as_str() {
            "LEO" => one.code = LEO.into(),
            "HUGO" => one.code = ME.into(),
            _ => {}
        }
    }
    Now {
        wants: inside.wants,
        at: inside.at,
        seat: inside.seat,
        room: Some(room),
        ..before.clone()
    }
}

impl Stage {
    /// `pictures`: a folder with everyone's.
    pub fn new(window: AppWindow, pictures: Option<PathBuf>) -> Self {
        window.set_showing(Showing::App);
        window.window().set_size(LogicalSize::new(1920.0, 1080.0));
        let has = pictures.is_some();
        let face = pictures.as_ref().map(|folder| folder.join("hugo.png"));
        let face = face.map(|file| Image::load_from_path(&file).unwrap());
        let says = Says::new(Mutex::new(as_it_begins(has)));
        let told = says.clone();
        let (api, asked) = made_up::api(move |what| {
            if let Some(answer) = told.lock().unwrap().get(what) {
                return Answer {
                    status: answer.status,
                    body: answer.body.clone(),
                };
            }
            let folder = pictures.as_ref().filter(|_| what.contains('?'));
            let file = folder.and_then(|folder| {
                // Such as "/api/people/LE0X9T4M/picture?v=1", and "/api/me/picture/sea?v=1".
                let way = what.split(['/', '?']).collect::<Vec<_>>();
                let name = match way[..] {
                    [.., code, "picture", _] => &name_of(code).to_lowercase(),
                    [.., name, _] => name,
                    _ => return None,
                };
                std::fs::read(folder.join(format!("{name}.png"))).ok()
            });
            file.map_or_else(|| Answer::no(404), Answer::ok)
        });
        let work = Runtime::new().unwrap();
        let (news, heard) = watch::channel(world(has));
        let (core, _following) = xove_core::live::start(api.clone());
        let toasts = crate::signing::toasts(&window);
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        rooms::lights(&window);
        rooms::names(&window);
        rooms::arrows(&window, heard.clone());
        let (known, shown) = (heard.clone(), window.as_weak());
        window.on_choose_room(move |code| {
            let now = known.borrow().clone();
            rooms::open(&shown.unwrap(), &code, &now);
        });
        crate::emojis::connect(&window);
        let desk_of_images = picture::connect(&window, work.handle(), &api, &core, &toasts);
        let around = Around {
            read: card::connect(&window, work.handle(), &api, heard.clone(), &toasts),
            banners: crate::banner::connect(&window, &desk_of_images),
            desk_of_images,
            toasts,
            news: heard,
        };
        connect(&window, work.handle(), &api, &core, around);
        let stage = Self {
            window,
            says,
            asked,
            news,
            model,
            face: face.unwrap_or_default(),
            _work: work,
        };
        stage.news(|_| {});
        stage
    }

    pub fn tells(&self, what: &str, answer: Answer) {
        self.says.lock().unwrap().insert(what.into(), answer);
    }

    /// What was told is taken back.
    pub fn as_it_began(&self, pictures: bool) {
        *self.says.lock().unwrap() = as_it_begins(pictures);
        self.news(|now| {
            now.profile_news += 1;
            now.comments_news += 1;
        });
    }

    pub fn news(&self, change: impl FnOnce(&mut Now)) {
        self.news.send_modify(change);
        let now = self.news.borrow().clone();
        rooms::tests::show(&self.window, &self.model, &now, &Pictures::default());
        // The rail's own pictures aren't read here.
        self.window.set_my_picture(self.face.clone());
    }

    pub fn page(&self) -> ProfilePage<'_> {
        ProfilePage::get(&self.window)
    }

    pub fn opens(&self, code: &str) {
        self.page().invoke_opens(code.into());
    }

    /// A toast says it, or waits to.
    pub fn says(&self, what: &str) -> bool {
        let cards = crate::Toasts::get(&self.window).get_cards();
        slint::Model::iter(&cards).any(|card| card.text == what)
    }

    pub fn toast(&self) -> String {
        crate::Toasts::get(&self.window).get_text().into()
    }
}
