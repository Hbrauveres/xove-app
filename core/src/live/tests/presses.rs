//! Presses in any order, over an API that is late, says no, loses answers or does things long after I gave up on them,
//! is cut and starts again, while rooms go and another Xovê of mine moves me. Beside it, the person: only what they
//! pressed, what was answered and what happened to them says which room is right.
use super::*;
use std::collections::HashSet;

const CLUB: &str = "CLUB";
const FULL: &str = "FULL";
const ROOMS: [&str; 4] = [SOFA, GAMES, CLUB, FULL];
const WAITING: &str = r#"{"status":"waiting","place":1}"#;
const OFFERED: &str = r#"{"status":"offered","until":"2026-12-26T12:00:00Z","seconds":60}"#;
/// Everything late is done by then, and what an unanswered call explains is forgotten.
const QUIET: u64 = 75;
/// How long after a yes "Cancel" can still be on its way.
const LATE_CANCEL: Duration = Duration::from_secs(3);

/// Which room is right, and where I'd go back to.
#[derive(Default)]
struct Person {
    wants: Option<String>,
    /// I was let in there: it's where I am, not only where I'd like to be.
    mine: bool,
    back: Option<(String, Option<Instant>)>,
}

impl Person {
    fn enters(&mut self, room: &str) {
        if self.wants.as_deref() == Some(room) {
            return;
        }
        let back = match self.wants.take() {
            Some(was) if self.mine => Some((was, None)),
            Some(_) => self.back.take(),
            None => None,
        };
        self.mine = back.as_ref().is_some_and(|(back, _)| back == room);
        self.back = back.filter(|(back, _)| back != room);
        self.wants = Some(room.into());
    }

    fn accepts(&mut self, room: &str) {
        if self.wants.as_deref() != Some(room) {
            (self.mine, self.wants, self.back) = (true, Some(room.into()), None);
        }
    }

    fn goes_out(&mut self, room: &str, there: bool) {
        self.back = self.back.take().filter(|(back, _)| back != room);
        if self.wants.as_deref() == Some(room) && !self.mine && !there {
            self.goes_back();
        } else if self.wants.as_deref() == Some(room) {
            (self.wants, self.back) = (None, None);
        }
    }

    fn goes_back(&mut self) {
        let back = self.back.take();
        let back = back.filter(|(_, until)| until.is_none_or(|until| Instant::now() < until));
        (self.wants, self.mine) = (back.map(|(back, _)| back), true);
    }

    fn takes_back(&mut self, room: &str) {
        if self.wants.as_deref() == Some(room) {
            self.goes_back();
        }
    }

    /// The API said it, and it arrived.
    fn is_let_in(&mut self, room: &str) {
        if self.wants.as_deref() == Some(room) {
            self.mine = true;
            if let Some((_, until @ None)) = &mut self.back {
                *until = Some(Instant::now() + LATE_CANCEL);
            }
        }
    }

    /// The room said no, or it's gone.
    fn has_no_place_in(&mut self, room: &str) {
        self.back = self.back.take().filter(|(back, _)| back != room);
        self.takes_back(room);
    }

    /// Another Xovê of theirs is the one in use.
    fn is_elsewhere(&mut self) {
        (self.wants, self.back) = (None, None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    Enter,
    Accept,
    Exit,
}

/// An API that really has one seat for me at a time.
#[derive(Clone)]
struct Seats(Arc<Mutex<Inside>>);

struct Inside {
    random: u64,
    at: Option<(String, &'static str)>,
    /// Another Xovê of mine asked for that seat, or took it over.
    by_another: bool,
    line: Option<Line>,
    /// It answers at once and loses nothing.
    calm: bool,
    /// The sofa takes nobody new in.
    sofa_is_closed: bool,
    /// Whoever wasn't in it waits.
    full: HashSet<&'static str>,
    gone: HashSet<&'static str>,
    /// Calls not answered yet.
    flying: u32,
    calls: u32,
    /// Rooms that went, and nobody here read it yet.
    unheard: Vec<&'static str>,
    person: Person,
    log: Vec<String>,
    began: Instant,
}

impl Inside {
    /// From 0 to one less than this.
    fn any(&mut self, most: u64) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random % most
    }

    fn note(&mut self, what: impl std::fmt::Display) {
        let at = self.began.elapsed().as_millis();
        self.log.push(format!("{at:>7} {what}"));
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

    fn is_read(&mut self, said: &[u8]) {
        if said.starts_with(b"event: room.gone") {
            let room = self.unheard.remove(0);
            self.note(format!("read: {room} is gone"));
            self.person.has_no_place_in(room);
        }
    }

    fn does(&mut self, call: Call, room: &str) -> Result<Seat, Problem> {
        let no = |why: &str| Err(Problem::Refused(why.into()));
        let there = self.at.clone().filter(|(at, _)| at == room).map(|(_, seat)| seat);
        if self.gone.contains(room) {
            return no("There's no room here");
        }
        match call {
            Call::Enter => {
                let closed = match room {
                    _ if there.is_some() => false,
                    SOFA => self.sofa_is_closed,
                    GAMES => !self.calm && self.any(4) == 0,
                    _ => room == CLUB,
                };
                if closed {
                    return no("Members only");
                }
                let new = if self.full.contains(room) { WAITING } else { IN };
                let seat = there.unwrap_or(new);
                self.by_another = false;
                self.goes(Some((room, seat)));
                Ok(serde_json::from_str(seat).unwrap())
            }
            Call::Accept if there == Some(OFFERED) => {
                self.by_another = false;
                self.goes(Some((room, IN)));
                Ok(Seat::In)
            }
            Call::Accept => no("No seat is held for you"),
            Call::Exit => {
                if there.is_some() {
                    self.goes(None);
                }
                Ok(Seat::Out)
            }
        }
    }
}

/// The API's moments and a person's are never the same one, so which came first is never by chance.
async fn after(least: u64, of: u64) {
    tokio::time::sleep(Duration::from_millis(least)).await;
    let now = Instant::now().duration_since(BEGAN.get()).as_millis() as u64;
    tokio::time::sleep(Duration::from_millis((4 + of - now % 4) % 4)).await;
}

tokio::task_local! {
    static BEGAN: Instant;
}

impl Seats {
    fn with<T>(&self, then: impl FnOnce(&mut Inside) -> T) -> T {
        then(&mut self.0.lock().unwrap())
    }

    async fn call(&self, call: Call, room: &str) -> Result<Seat, Problem> {
        let what = format!("{call:?} {room}").to_lowercase();
        let (began, there, back, fate, long) = self.with(|api| {
            api.note(&what);
            (api.calls, api.flying) = (api.calls + 1, api.flying + 1);
            let (calm, began) = (api.calm, api.began);
            let mut any = |most| if calm { 0 } else { api.any(most) };
            let (there, back) = (any(1500), any(1500));
            let fate = if calm { 9 } else { any(12) };
            (began, there, back, fate, any(3) == 1)
        });
        let answers = BEGAN.scope(began, async {
            after(there, 0).await;
            let answer = match fate {
                0 => Err("lost on its way there"),
                2 => {
                    // Given up on here, and done there long after.
                    let (api, room, what) = (self.clone(), room.to_owned(), what.clone());
                    let later = 500 + self.with(|api| api.any(40_000));
                    tokio::spawn(BEGAN.scope(began, async move {
                        after(later, 0).await;
                        api.with(|api| {
                            let done = api.does(call, &room).is_ok();
                            api.note(format!("{what}: done now, {done}"));
                        });
                    }));
                    Err("given up on")
                }
                _ => Ok(self.with(|api| api.does(call, room))),
            };
            after(back, 0).await;
            let answer = if fate == 1 {
                Err("lost on its way back")
            } else {
                answer
            };
            if answer.is_err() && long {
                after(10_000, 0).await;
            }
            answer
        });
        let answer = answers.await;
        self.with(|api| {
            api.flying -= 1;
            let word = match &answer {
                Err(lost) => *lost,
                Ok(Ok(_)) => "yes",
                Ok(Err(_)) => "no",
            };
            api.note(format!("{what}: {word}"));
            match &answer {
                Ok(Ok(_)) if call != Call::Exit => api.person.is_let_in(room),
                Ok(Err(_)) if call == Call::Enter => api.person.has_no_place_in(room),
                _ => {}
            }
        });
        answer.unwrap_or(Err(Problem::NotReached))
    }

    fn cut(&self) {
        self.with(|api| {
            api.line = None;
            api.note("cut");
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
            let at = api.at.clone();
            let room = at.as_ref().map(|(room, _)| room.as_str());
            in_room(&line, 1, room, at.as_ref().map_or("null", |(_, seat)| *seat));
            if let Some(room) = room {
                api.person.is_let_in(room);
            }
            api.line = Some(line);
            api.note(format!("connected, at {room:?}"));
        });
        let api = self.clone();
        Ok(Box::pin(futures_util::stream::poll_fn(move |cx| {
            let said = said.poll_recv(cx);
            if let std::task::Poll::Ready(Some(Ok(said))) = &said {
                api.with(|api| api.is_read(said));
            }
            said
        })))
    }
    async fn enter(&self, room: &str, _: Option<&str>) -> Result<Seat, Problem> {
        self.call(Call::Enter, room).await
    }
    async fn accept(&self, room: &str) -> Result<Seat, Problem> {
        self.call(Call::Accept, room).await
    }
    async fn exit(&self, room: &str) -> Result<(), Problem> {
        self.call(Call::Exit, room).await.map(|_| ())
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

struct Evening {
    number: u64,
    api: Seats,
    core: Core,
    presses: u32,
    troubles: u32,
}

impl Evening {
    fn story(&self) -> String {
        let log = self.api.with(|api| api.log.join("\n"));
        let now = self.now();
        let now = (
            &now.wants,
            &now.at,
            now.seat,
            &now.leaving,
            now.accepting,
            now.unconfirmed,
            &now.seat_problem,
        );
        format!("evening {}\n{log}\nshown: {now:?}\nend of it", self.number)
    }

    fn now(&self) -> Now {
        self.core.now().borrow().clone()
    }

    async fn heard(&self) {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    async fn presses(&mut self, press: Press, page: &'static str) {
        self.presses += 1;
        let seen = self.now();
        let there = seen.at.as_deref() == Some(page) && seen.leaving.as_deref() != Some(page);
        self.api.with(|api| {
            api.note(format!("  {press:?} {page}"));
            match press {
                Press::Enter => {
                    api.person.enters(page);
                    // Its page shows me in it already.
                    api.person.mine |= there;
                }
                Press::Accept => api.person.accepts(page),
                Press::GoOut => api.person.goes_out(page, there),
                Press::TakeBack => api.person.takes_back(page),
            }
        });
        match press {
            Press::Enter => self.core.enter(page.into()),
            Press::Accept => self.core.accept(page.into()),
            Press::GoOut => self.core.go_out(page.into()),
            Press::TakeBack => self.core.take_back(page.into()),
        }
        self.heard().await;
        let now = self.now();
        let wanted = now.wants.as_deref() == Some(page) && now.leaving.as_deref() != Some(page);
        let shows = match press {
            Press::Enter => wanted,
            Press::Accept => now.accepting || now.seat == Seat::In,
            Press::GoOut | Press::TakeBack => !wanted,
        };
        assert!(shows, "{press:?} shows at once: {}", self.story());
    }

    /// Nothing is on its way, so what I want is what the person wants.
    fn agrees(&self) {
        let now = self.now();
        let (still, wants) = self.api.with(|api| {
            let still = api.flying == 0 && api.line.is_some() && api.unheard.is_empty();
            (still, api.person.wants.clone())
        });
        if still && now.link == Link::Live {
            assert_eq!(now.wants.as_deref(), wants.as_deref(), "wanted: {}", self.story());
        }
    }

    /// Left alone for a while, I'm where the person is right to be, and what shows is what is.
    async fn quiet(&self) {
        self.api.with(|api| {
            api.calm = true;
            api.note("quiet");
        });
        for _ in 0..QUIET / 25 {
            tokio::time::sleep(Duration::from_secs(25)).await;
            self.api.with(|api| {
                if let Some(line) = &api.line {
                    let _ = line.send(Ok(":\n\n".into()));
                }
            });
        }
        self.heard().await;
        let (now, story) = (self.now(), self.story());
        let (at, by_another, right, calls) = self.api.with(|api| {
            (
                api.at.clone(),
                api.by_another,
                api.person.wants.clone(),
                api.calls,
            )
        });
        let room = at.as_ref().map(|(room, _)| room.clone());
        if !(right.is_none() && by_another) {
            assert_eq!(room, right, "in the right room: {story}");
        }
        assert_eq!(now.wants.as_deref(), right.as_deref(), "and wanted: {story}");
        assert_eq!(
            now.at.as_deref(),
            room.as_deref(),
            "what shows is what is: {story}"
        );
        let seat = at.map_or(Seat::Out, |(_, seat)| serde_json::from_str(seat).unwrap());
        assert_eq!(now.seat, seat, "{story}");
        assert!(
            now.leaving.is_none() && !now.accepting && !now.unconfirmed,
            "{story}"
        );
        assert!(
            now.seat_problem.is_none_or(|problem| problem.why != NO_ANSWER),
            "{story}"
        );
        let most = 4 + 5 * (self.presses + self.troubles);
        assert!(calls <= most, "{calls} calls, over {most}: {story}");
        self.api.with(|api| api.calm = false);
    }

    /// One thing that isn't up to me.
    fn trouble(&self) -> bool {
        let api = &self.api;
        let chance = api.with(|api| api.any(16));
        match chance {
            0 => api.cut(),
            1 => {
                api.with(|api| {
                    // It starts again and knows no seats; someone else may have taken mine by the time I ask.
                    api.at = None;
                    if api.any(2) == 0 {
                        api.full.insert(SOFA);
                    }
                    api.note("restart");
                });
                api.cut();
            }
            2 => api.with(|api| {
                let room = [GAMES, FULL, SOFA][api.any(3) as usize];
                if api.line.is_none() || !api.gone.insert(room) {
                    return;
                }
                api.note(format!("{room} is gone"));
                if api.at.as_ref().is_some_and(|(at, _)| at == room) {
                    api.goes(None);
                }
                say(
                    api.line.as_ref().unwrap(),
                    "room.gone",
                    &format!(r#"{{"code":"{room}"}}"#),
                );
                api.unheard.push(room);
            }),
            3..=6 => api.with(|api| {
                let turn = match &api.at {
                    Some((room, WAITING)) => Some((room.clone(), OFFERED)),
                    // It ran out: to the end of the queue.
                    Some((room, OFFERED)) => Some((room.clone(), WAITING)),
                    _ => None,
                };
                if let Some((room, seat)) = turn {
                    api.note(format!("{room}: {seat}"));
                    api.goes(Some((&room, seat)));
                }
            }),
            _ => return false,
        }
        true
    }

    /// After a quiet time: another Xovê of mine takes this one's video, or goes somewhere, seen or during a cut.
    async fn another(&self) {
        let seated = self.now().seated_in().cloned();
        let (kind, room) = self
            .api
            .with(|api| (api.any(3), [SOFA, GAMES, "DESK"][api.any(3) as usize]));
        match seated {
            Some(seated) if kind == 0 => {
                self.api.with(|api| {
                    api.note(format!("{seated} is taken over"));
                    api.by_another = true;
                    api.person.is_elsewhere();
                });
                self.core.taken_over(seated);
            }
            _ => {
                if kind == 1 {
                    self.api.cut();
                }
                self.api.with(|api| {
                    if api.gone.contains(room) || api.at.as_ref().is_some_and(|(at, _)| at == room) {
                        return;
                    }
                    api.note(format!("another goes to {room}"));
                    api.by_another = true;
                    api.goes(Some((room, IN)));
                    api.person.is_elsewhere();
                });
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn one_evening(number: u64) {
    let began = Instant::now();
    let api = Seats(Arc::new(Mutex::new(Inside {
        random: (number + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        at: None,
        by_another: false,
        line: None,
        calm: true,
        sofa_is_closed: false,
        full: HashSet::from([FULL]),
        gone: HashSet::new(),
        flying: 0,
        calls: 0,
        unheard: vec![],
        person: Person::default(),
        log: vec![],
        began,
    })));
    let (core, work) = start(api.clone());
    let work = tokio::spawn(work);
    let mut evening = Evening {
        number,
        api: api.clone(),
        core,
        presses: 0,
        troubles: 0,
    };
    BEGAN
        .scope(began, async {
            pass(0).await;
            evening.presses(Press::Enter, SOFA).await;
            after(4000, 2).await;
            assert_eq!(evening.now().seated_in().map(String::as_str), Some(SOFA));
            api.with(|api| (api.calm, api.sofa_is_closed) = (false, number.is_multiple_of(5)));
            for _ in 0..api.with(|api| 3 + api.any(8)) {
                let seen = evening.now();
                let (page, other, late, rests, then) = api.with(|api| {
                    let page = ROOMS[api.any(4) as usize];
                    let rests = [1, 20, 300, 1200, 9000][api.any(5) as usize];
                    (page, api.any(2) == 0, api.any(4) * 40, rests, api.any(12))
                });
                after(late, 2).await;
                let press = button(&seen, page, other);
                let held = evening.now().at.as_deref() == Some(page);
                let offered = held && matches!(evening.now().seat, Seat::Offered { .. });
                // Nobody presses anything on the page of a room that's gone.
                if !api.with(|api| api.gone.contains(page)) && (press != Press::Accept || offered) {
                    evening.presses(press, page).await;
                }
                after(rests / 2, 2).await;
                evening.troubles += u32::from(evening.trouble());
                after(rests, 2).await;
                evening.heard().await;
                evening.agrees();
                if then < 2 {
                    evening.quiet().await;
                    if then == 0 {
                        evening.another().await;
                        evening.troubles += 1;
                    }
                    after(1, 2).await;
                }
            }
            evening.quiet().await;
        })
        .await;
    work.abort();
}

#[tokio::test(start_paused = true)]
async fn whatever_is_pressed_im_where_i_asked_to_be() {
    for evening in 0..300 {
        one_evening(evening).await;
    }
}
