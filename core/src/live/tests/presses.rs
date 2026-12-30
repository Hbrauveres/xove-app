//! Presses in any order, over an API that is late, says no, loses answers, is cut and starts again. Whatever happens, I'm
//! never put out of a room I didn't ask to leave, and never left in one I took back.
use super::*;
use std::collections::{HashMap, HashSet};

const CLUB: &str = "CLUB";
const FULL: &str = "FULL";
const ROOMS: [&str; 4] = [SOFA, GAMES, CLUB, FULL];
const WAITING: &str = r#"{"status":"waiting","place":1}"#;
const OFFERED: &str = r#"{"status":"offered","until":"2026-12-26T12:00:00Z","seconds":60}"#;

/// An API that really has one seat for me at a time.
#[derive(Clone)]
struct Seats(Arc<Mutex<Inside>>);

struct Inside {
    random: u64,
    at: Option<(String, &'static str)>,
    line: Option<Line>,
    /// It answers at once and loses nothing.
    calm: bool,
    /// The sofa takes nobody new in.
    sofa_is_closed: bool,
    let_in: HashSet<String>,
    /// A room that had let me in says no: there's nowhere left to go back to.
    turned_away: bool,
    log: Vec<String>,
}

impl Inside {
    /// From 0 to one less than this.
    fn any(&mut self, most: u64) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random % most
    }

    fn goes(&mut self, to: Option<(&str, &'static str)>) {
        let left = self
            .at
            .take()
            .filter(|(at, _)| to.is_none_or(|(room, _)| room != at));
        self.at = to.map(|(room, seat)| (room.to_owned(), seat));
        let Some(line) = &self.line else { return };
        if let Some((room, _)) = left {
            seat(line, &room, r#""status":"out""#);
        }
        if let Some((room, status)) = &self.at {
            seat(line, room, status.trim_matches(['{', '}']));
        }
    }
}

impl Seats {
    fn with<T>(&self, then: impl FnOnce(&mut Inside) -> T) -> T {
        then(&mut self.0.lock().unwrap())
    }

    /// Part of the way. False when what's on it is lost.
    async fn arrives(&self) -> bool {
        let (late, lost) = self.with(|api| {
            if api.calm {
                (1, false)
            } else {
                (api.any(1500), api.any(8) == 0)
            }
        });
        tokio::time::sleep(Duration::from_millis(late)).await;
        !lost
    }

    async fn call<T>(
        &self,
        what: String,
        then: impl FnOnce(&mut Inside) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        self.with(|api| api.log.push(what.clone()));
        if !self.arrives().await {
            return Err(Problem::NotReached);
        }
        let answer = self.with(then);
        let arrived = self.arrives().await;
        let word = match &answer {
            _ if !arrived => "lost on its way back",
            Ok(_) => "yes",
            Err(_) => "no",
        };
        self.with(|api| api.log.push(format!("{what}: {word}")));
        if arrived { answer } else { Err(Problem::NotReached) }
    }

    fn cut(&self) {
        self.with(|api| {
            api.line = None;
            api.log.push("cut".into());
        });
    }
}

impl Server for Seats {
    async fn me(&self) -> Result<Me, Problem> {
        Ok(serde_json::from_str(ME).unwrap())
    }
    async fn events(&self) -> Result<Incoming, Problem> {
        let (line, mut said) = mpsc::unbounded_channel();
        self.with(|api| {
            let at = api.at.as_ref();
            in_room(
                &line,
                1,
                at.map(|(room, _)| room.as_str()),
                at.map_or("null", |(_, seat)| *seat),
            );
            api.line = Some(line);
        });
        Ok(Box::pin(futures_util::stream::poll_fn(move |cx| {
            said.poll_recv(cx)
        })))
    }
    async fn enter(&self, room: &str, _: Option<&str>) -> Result<Seat, Problem> {
        self.call(format!("enter {room}"), |api| {
            let there = api.at.clone().filter(|(at, _)| at == room);
            let no = match room {
                _ if there.is_some() => false,
                SOFA => api.sofa_is_closed,
                GAMES => !api.calm && api.any(3) == 0,
                CLUB => true,
                _ => false,
            };
            if no {
                api.turned_away |= api.let_in.contains(room);
                return Err(Problem::Refused("Members only".into()));
            }
            let seat = there.map_or(if room == FULL { WAITING } else { IN }, |(_, seat)| seat);
            api.let_in.insert(room.into());
            api.goes(Some((room, seat)));
            Ok(serde_json::from_str(seat).unwrap())
        })
        .await
    }
    async fn accept(&self, room: &str) -> Result<Seat, Problem> {
        self.call(format!("accept {room}"), |api| match &api.at {
            Some((at, OFFERED)) if at == room => {
                api.goes(Some((room, IN)));
                Ok(Seat::In)
            }
            _ => Err(Problem::Refused("No seat is held for you".into())),
        })
        .await
    }
    async fn exit(&self, room: &str) -> Result<(), Problem> {
        self.call(format!("exit {room}"), |api| {
            if api.at.as_ref().is_some_and(|(at, _)| at == room) {
                api.goes(None);
            }
            Ok(())
        })
        .await
    }
    async fn confirm(&self) -> Result<(), Problem> {
        Ok(())
    }
    fn sign_out(&self) -> impl Future<Output = ()> + Send + 'static {
        std::future::ready(())
    }
    fn session(&self) -> Option<String> {
        Some("first".into())
    }
    fn forget(&self) {}
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Press {
    Enter,
    Accept,
    GoOut,
    TakeBack,
}

/// What this room's page can be asked for, as it shows.
fn button(now: &Now, page: &str, other: bool) -> Press {
    let is = |room: &Option<Code>| room.as_deref() == Some(page);
    let about = is(&now.at) && !is(&now.leaving);
    match now.seat {
        Seat::In if now.seated_in().is_some_and(|room| room == page) => Press::GoOut,
        Seat::Offered { .. } if about && other => Press::Accept,
        Seat::Offered { .. } | Seat::Waiting { .. } if about => Press::GoOut,
        _ if is(&now.wants) && !is(&now.leaving) => Press::TakeBack,
        _ => Press::Enter,
    }
}

async fn one_evening(evening: u64) {
    let api = Seats(Arc::new(Mutex::new(Inside {
        random: (evening + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        at: Some((SOFA.into(), IN)),
        line: None,
        calm: true,
        sofa_is_closed: evening.is_multiple_of(5),
        let_in: HashSet::from([SOFA.into()]),
        turned_away: false,
        log: vec![],
    })));
    let (core, work) = start(api.clone());
    let work = tokio::spawn(work);
    pass(0).await;
    core.enter(SOFA.into());
    pass(5).await;
    assert!(core.now().borrow().seated_in().is_some());
    // In half of them I never leave a room, so I'm always in one.
    let leaves = evening.is_multiple_of(2);
    api.with(|api| api.calm = false);
    let mut last = HashMap::new();
    let mut pressed_sofa = false;
    // Taken back on the way to where I already was: that's leaving it.
    let mut been = HashSet::from([SOFA.to_owned()]);
    let mut left_by_that = false;
    for _ in 0..api.with(|api| 3 + api.any(8)) {
        // The API may have answered since what a person saw. Their own last press they always see: it shows at once.
        let seen = core.now().borrow().clone();
        let (page, other, late, rests) = api.with(|api| {
            (
                ROOMS[api.any(4) as usize],
                api.any(2) == 0,
                api.any(4) * 40,
                [1, 20, 300, 1200, 9000][api.any(5) as usize],
            )
        });
        tokio::time::sleep(Duration::from_millis(late)).await;
        let press = button(&seen, page, other);
        been.extend(seen.at.iter().map(ToString::to_string));
        left_by_that |= press == Press::TakeBack && been.contains(page);
        if press != Press::GoOut || leaves {
            api.with(|api| api.log.push(format!("  {press:?} {page}")));
            match press {
                Press::Enter => core.enter(page.into()),
                Press::Accept => core.accept(page.into()),
                Press::GoOut => core.go_out(page.into()),
                Press::TakeBack => core.take_back(page.into()),
            }
            last.insert(page, press);
            pressed_sofa |= page == SOFA;
        }
        match api.with(|api| api.any(12)) {
            0 => api.cut(),
            1 => {
                // It starts again, and knows no seats.
                api.with(|api| api.at = None);
                api.cut();
            }
            2 | 3 => api.with(|api| {
                if matches!(&api.at, Some((_, WAITING))) {
                    api.goes(Some((FULL, OFFERED)));
                }
            }),
            _ => {}
        }
        tokio::time::sleep(Duration::from_millis(rests)).await;
    }
    api.with(|api| api.calm = true);
    pass(200).await;

    let now = core.now().borrow().clone();
    let (at, turned_away, log) = api.with(|api| (api.at.clone(), api.turned_away, api.log.join("\n")));
    let story = format!("evening {evening}\n{log}\n{now:?}");
    let room = at.as_ref().map(|(room, _)| room.as_str());
    assert_eq!(now.at.as_deref(), room, "what shows is what is: {story}");
    assert!(
        now.leaving.is_none() && !now.accepting && !now.unconfirmed,
        "{story}"
    );
    if let Some(room) = room {
        assert!(
            !matches!(last.get(room), Some(Press::GoOut | Press::TakeBack)),
            "left in it: {story}"
        );
        assert_eq!(
            now.wants.as_deref(),
            Some(room),
            "in it, and not only for the API: {story}"
        );
    } else {
        assert!(leaves || left_by_that || turned_away, "put out: {story}");
    }
    assert!(
        pressed_sofa || !log.contains("exit SOFA"),
        "nobody asked for that: {story}"
    );
    work.abort();
}

#[tokio::test(start_paused = true)]
async fn whatever_is_pressed_im_where_i_asked_to_be() {
    for evening in 0..300 {
        one_evening(evening).await;
    }
}
