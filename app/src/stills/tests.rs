use super::*;
use crate::made_up::{self, Answer, pause, until};
use slint::{ComponentHandle, Global};
use std::sync::{
    Mutex,
    atomic::{AtomicU32, Ordering::SeqCst},
};
use xove_core::{now::Me, room::Kind, rooms::MyRoom, view::Which};

fn jpeg(colour: [u8; 3]) -> Vec<u8> {
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut file)
        .encode(&colour.repeat(64 * 36), 64, 36, image::ExtendedColorType::Rgb8)
        .unwrap();
    file
}

/// What it's most of: red, green or blue.
fn most(image: &Image) -> &'static str {
    let Some(points) = image.to_rgba8_premultiplied() else {
        return "nothing";
    };
    let point = points.as_slice()[points.as_slice().len() / 2];
    match [point.r, point.g, point.b] {
        [r, g, b] if r > g && r > b => "red",
        [r, g, b] if g > r && g > b => "green",
        _ => "blue",
    }
}

fn sofa(preview: bool, version: u64) -> MyRoom {
    let bia = r#"{"code":"BIA","name":"Bia","picture":null}"#;
    let room = format!(
        r#"{{"code":"SOFA","name":"Sofá","picture":null,"role":"MEMBER","people":1,"live":true,"version":{version},
            "here":[{bia}],"streams":[{{"code":"BIA","kind":"screen","preview":{preview}}}]}}"#
    );
    serde_json::from_str(&room).unwrap()
}

/// The whole of it, against an API that's made up. Run by `made_up`, with the window alive.
pub fn home_asks_for_its_pictures_only_while_its_seen() {
    let work = tokio::runtime::Runtime::new().unwrap();
    // The colours are blue, and the picture is red.
    let cover = "AADI".repeat(Cover::WIDE * Cover::TALL);
    let look = format!(
        r#"{{"total":20,"taken":1,"waiting":0,"people":[],"streams":[{{"kind":"screen","code":"BIA","name":"Bia",
            "picture":null,"since":"2027-01-01T00:00:00Z","cover":"{cover}"}}]}}"#
    );
    let (stills, looks) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let there_is = Arc::new(Mutex::new(false));
    let (asked, looked, has) = (stills.clone(), looks.clone(), there_is.clone());
    let (api, changes) = made_up::api(move |what| match what {
        "GET /api/rooms/SOFA/streams/screen/still?of=BIA" => {
            asked.fetch_add(1, SeqCst);
            if *has.lock().unwrap() {
                Answer::ok(jpeg([200, 0, 0]))
            } else {
                Answer::no(204)
            }
        }
        "GET /api/rooms/SOFA/outside" => {
            looked.fetch_add(1, SeqCst);
            Answer::ok(look.clone())
        }
        _ => Answer::no(204),
    });
    let window = AppWindow::new().unwrap();
    window.show().unwrap();
    let me: Me =
        serde_json::from_str(r#"{"code":"HUGO","name":"Hugo","picture":null,"status":"ACTIVE"}"#).unwrap();
    let (tell, news) = watch::channel(Now {
        link: Link::Live,
        me: Some(me),
        rooms: vec![sofa(true, 1)],
        ..Now::default()
    });
    let shown = listen(&window, work.handle(), &api, news);
    let one = One {
        room: "SOFA".into(),
        of: Which::new("BIA", Kind::Screen),
    };
    let here = window.as_weak();
    made_up::run(async move {
        let window = here.unwrap();
        let has = |what: &str| most(&shown.get(&one)) == what;
        let forgets = || {
            let changes = changes.lock().unwrap();
            changes
                .iter()
                .filter(|one| one.what == "DELETE /api/stills")
                .count()
        };
        pause().await;
        assert_eq!(
            (stills.load(SeqCst), looks.load(SeqCst)),
            (0, 0),
            "Home isn't open"
        );

        // Its colours, until there's a picture.
        window.set_showing(crate::Showing::App);
        until("its colours", || has("blue")).await;
        assert!(stills.load(SeqCst) >= 1);
        *there_is.lock().unwrap() = true;
        until("its picture", || has("red")).await;

        // They turn it off: its colours at once, and nothing more is asked.
        let before = stills.load(SeqCst);
        tell.send_modify(|now| now.rooms = vec![sofa(false, 2)]);
        until("its colours again", || has("blue")).await;
        pause().await;
        assert_eq!(stills.load(SeqCst), before);
        tell.send_modify(|now| now.rooms = vec![sofa(true, 3)]);
        until("and on", || has("red")).await;

        // In the taskbar it asks for none, and says so. The picture is forgotten.
        assert_eq!(forgets(), 0);
        crate::Chat::get(&window).set_seen(false);
        until("the API is told", || forgets() == 1).await;
        let before = stills.load(SeqCst);
        pause().await;
        assert_eq!(stills.load(SeqCst), before);
        assert!(!has("red"));
        crate::Chat::get(&window).set_seen(true);
        until("it's back", || has("red")).await;

        // It ends.
        tell.send_modify(|now| (now.rooms[0].live, now.rooms[0].streams) = (false, Vec::new()));
        until("it's gone", || has("nothing")).await;
    });
}

#[test]
fn its_colours_are_soft_and_keep_their_places() {
    // Half is red, half is blue, and one point of the red half is white.
    let mut colours: Vec<u8> = (0..Cover::WIDE * Cover::TALL)
        .flat_map(|at| {
            if at % Cover::WIDE < 16 {
                [200, 0, 0]
            } else {
                [0, 0, 200]
            }
        })
        .collect();
    colours[(9 * Cover::WIDE + 8) * 3..][..3].fill(255);
    let picture = soft(&Cover::new(colours).unwrap());
    let point = |x: usize, y: usize| picture.as_slice()[y * WIDE + x];
    let (left, right) = (point(4, 4), point(WIDE - 5, 4));
    assert!(left.r > 190 && left.b < 10 && right.b > 190 && right.r < 10);
    assert!(
        picture
            .as_slice()
            .iter()
            .all(|point| point.a == 255 && point.g < 40),
        "no point stands out"
    );
    // From one half to the other there's no edge.
    let steps = (1..WIDE).map(|x| point(x, 4).r.abs_diff(point(x - 1, 4).r));
    assert!(steps.max().unwrap() < 30);
}
