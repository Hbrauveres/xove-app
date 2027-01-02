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
/// How long news may be older than an answer: until then the app waits to see.
const DOUBT: Duration = Duration::from_millis(3100);
/// How long a call given up on can explain a move.
const EXPLAINS: Duration = Duration::from_secs(60);
/// How long after a yes "Cancel" can still be on its way.
const LATE_CANCEL: Duration = Duration::from_secs(3);

/// Which room is right, and where I'd go back to.
#[derive(Default)]
struct Person {
    wants: Option<String>,
    /// I was let in there: it's where I am, not only where I'd like to be.
    mine: bool,
    /// Read in that same moment, a move is before the seat is asked for again, or after.
    went_back: Option<Instant>,
    /// And nothing about it is being asked.
    confirmed: bool,
    back: Option<(String, Option<Instant>)>,
    /// The news said so of the room wanted, also when its page still shows the seat until the API answers.
    said_out: bool,
    /// News of another Xovê of mine: what's pressed or answered until then may be before it or after it.
    doubt: Option<Instant>,
    /// The room wanted before that news. Moved back into it at once, it's as if nothing was said.
    doubted: Option<String>,
    /// The API orders what's asked of it, and says when I moved.
    marks: bool,
    /// Nobody here could tell which of two is right. Either is fair, until the next quiet time.
    unsure: bool,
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
        self.confirmed = self.mine;
        self.said_out = false;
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
        self.went_back = Some(Instant::now());
        let back = self.back.take();
        let back = back.filter(|(_, until)| until.is_none_or(|until| Instant::now() < until));
        (self.wants, self.mine, self.confirmed) = (back.map(|(back, _)| back), true, true);
    }

    fn takes_back(&mut self, room: &str) {
        if self.wants.as_deref() == Some(room) {
            self.goes_back();
        }
    }

    /// The API said it, and it arrived.
    fn is_let_in(&mut self, room: &str) {
        if self.wants.as_deref() == Some(room) {
            (self.mine, self.confirmed) = (true, true);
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

    fn in_doubt(&self) -> bool {
        self.doubt.is_some_and(|until| Instant::now() < until)
    }

    /// Read here: another Xovê of theirs went there, or out.
    fn hears(&mut self, at: Option<&str>, still: bool) {
        if self.marks {
            // What's old is told apart, so nothing waits and nothing is in doubt.
            if still && !self.confirmed && at.is_none() {
                // Out of everywhere, where they were is as good as before.
            } else if still && !self.confirmed {
                // What's asked for here counts, and not where they were.
                self.back = self.back.take().filter(|(back, _)| at == Some(back));
            } else if still && self.wants.as_deref() != at {
                self.is_elsewhere();
            }
            return;
        }
        self.unsure |= self.went_back == Some(Instant::now());
        self.unsure |= self.in_doubt() && at.is_some() && self.doubted.as_deref() == at;
        if self.wants.is_none() || self.wants.as_deref() == at {
            return;
        }
        self.doubted = self.wants.clone();
        self.doubt = Some(Instant::now() + DOUBT);
        if self.confirmed {
            if still {
                self.is_elsewhere();
            }
        } else if at.is_some() {
            // What's asked for here counts, and not where they were.
            self.unsure |= self.back.is_some();
            self.back = None;
        }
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

/// Which calls the API does, by their marks: the same rules as xove-api's `Moves`. It knows nothing from before it started.
#[derive(Default)]
struct Order {
    started: u64,
    moved: u64,
    /// The word of the app here, once it asked for something.
    me: String,
    mine: bool,
    went_in: u64,
    mine_went_in: bool,
    /// My newest number, and the newest that went in.
    any: u64,
    into: u64,
}

impl Order {
    fn takes(&self, call: Call, mark: &Mark) -> bool {
        if call == Call::Exit {
            mark.number >= self.into && (self.mine_went_in || mark.seen >= self.went_in)
        } else {
            mark.number > self.any && mark.seen >= self.started && (self.mine || mark.seen >= self.moved)
        }
    }

    fn took(&mut self, call: Call, mark: &Mark) {
        self.me = mark.app.to_string();
        self.any = self.any.max(mark.number);
        if call != Call::Exit {
            self.into = self.into.max(mark.number);
        }
    }

    fn by(&self) -> &str {
        if self.mine { &self.me } else { "another-app" }
    }

    fn moves(&mut self, at: u64, mine: bool, goes_in: bool) {
        (self.moved, self.mine) = (at, mine);
        if goes_in {
            (self.went_in, self.mine_went_in) = (at, mine);
        }
    }
}

/// An API that really has one seat for me at a time.
#[derive(Clone)]
struct Seats(Arc<Mutex<Inside>>);

struct Inside {
    random: u64,
    /// None: an API from before the marks.
    order: Option<Order>,
    /// It only goes up, also when it starts again.
    clock: u64,
    at: Option<(String, &'static str)>,
    /// The seat another Xovê of mine asked for, or took over. Only it, or a press here, may end it.
    theirs: Option<String>,
    /// Calls given up on: into a room, or out of it. A move they explain can be undone, once.
    given_up: Vec<(Call, String, Instant)>,
    /// The last room one of those was about that let me in. A move into it is another one's.
    explained: Option<&'static str>,
    /// Calls given up on that were done after all, since the last quiet time.
    done_late: Vec<(Call, String)>,
    /// Rooms I was in or asked for here, with no answer since that says I'm out: leaving them is still to be told.
    owed: HashSet<String>,
    /// The last exit that was still to be told when it was sent. Nothing calls it back.
    owed_exit: Option<String>,
    /// How often another Xovê of mine moved me, and how often by the last call done from here.
    moves: u32,
    /// The last of those that was read here.
    read: u32,
    moves_before_mine: u32,
    /// The same, of the last call that moved me and was answered: with the marks, older news says nothing here.
    moves_answered: u32,
    /// My video was taken over during this call.
    taken_over: Option<String>,
    /// The same, until that one goes elsewhere.
    took_over: Option<String>,
    /// The last accept had no answer yet.
    accepting: bool,
    /// The last call that happened to. Given up on, what it does later is for either of us.
    taken_in: Option<(u32, String)>,
    /// Something was pressed since the cut.
    pressed: bool,
    /// Of how many quiet times, and in how many it couldn't be told.
    quiets: u32,
    unsures: u32,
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

    fn explains(&self, call: Call, room: Option<&str>) -> bool {
        let one = |(which, of, since): &(Call, String, Instant)| {
            (*which == call || (call, *which) == (Call::Enter, Call::Accept))
                && room.is_none_or(|room| room == of)
                && since.elapsed() < EXPLAINS + DOUBT * 2
        };
        self.given_up.iter().any(one)
    }

    fn is_explained(&mut self, room: &str) {
        let one = |(call, of, _): &(Call, String, Instant)| *call != Call::Exit && of == room;
        if self.given_up.iter().any(one) {
            self.explained = [SOFA, GAMES, FULL].into_iter().find(|of| *of == room);
        }
        self.given_up
            .retain(|(call, of, _)| *call == Call::Exit || of != room);
    }

    /// A call given up on looks the same as this move, and what it did is put right.
    fn may_be_undone(&mut self, at: Option<&str>) {
        if self.order.is_some() {
            return;
        }
        let wants = self.person.wants.clone();
        self.person.unsure |= self.accepting || self.explains(Call::Accept, wants.as_deref());
        self.person.unsure |= match at {
            Some(_) => self.explains(Call::Enter, at),
            None => self.explains(Call::Enter, None) || self.explains(Call::Exit, wants.as_deref()),
        };
    }

    /// Another Xovê of mine goes there, or out. A late call that nothing here remembers looks the same.
    fn another_goes(&mut self, to: Option<(&str, &'static str)>) {
        let room = to.map(|(room, _)| room);
        self.may_be_undone(room);
        self.theirs = room.map(str::to_owned);
        self.took_over = None;
        self.moves += 1;
        self.is_a_move(false, to.is_some());
        self.goes_as(to, &format!(r#","move":"{}""#, self.moves));
    }

    fn goes(&mut self, to: Option<(&str, &'static str)>) {
        self.moves_before_mine = self.moves;
        self.is_a_move(true, to.is_some());
        self.goes_as(to, "");
    }

    fn is_a_move(&mut self, mine: bool, goes_in: bool) {
        self.clock += 1;
        if let Some(order) = &mut self.order {
            order.moves(self.clock, mine, goes_in);
        }
    }

    fn goes_as(&mut self, to: Option<(&str, &'static str)>, by: &str) {
        let left = self
            .at
            .take()
            .filter(|(at, _)| to.is_none_or(|(room, _)| room != at));
        self.at = to.map(|(room, seat)| (room.to_owned(), seat));
        self.log.push(format!("        now at {to:?}"));
        let Some(line) = &self.line else { return };
        let moved = self.order.as_ref();
        let moved = moved.map_or(String::new(), |order| {
            format!(r#","moved":{},"by":"{}""#, order.moved, order.by())
        });
        if let Some((room, _)) = left {
            let by = if self.at.is_none() { by } else { "" };
            seat(line, &room, &format!(r#""status":"out"{by}{moved}"#));
        }
        if let Some((room, status)) = &self.at {
            let status = status.trim_matches(['{', '}']);
            seat(line, room, &format!("{status}{by}{moved}"));
        }
    }

    fn is_read(&mut self, said: &[u8]) {
        let said = String::from_utf8_lossy(said);
        let word = |name: &str| said.split(name).nth(1).and_then(|of| of.split('"').next());
        let of = word(r#""room":""#);
        if said.starts_with("event: seat.updated") && of == self.person.wants.as_deref() {
            self.person.said_out = said.contains(r#""status":"out""#);
        }
        if said.starts_with("event: seat.updated") && !said.contains(r#""status":"out""#) {
            // Without an answer too, the news lets me in. Another one's looks the same.
            if let Some(room) = of.filter(|room| self.person.wants.as_deref() == Some(room)) {
                self.is_explained(room);
            }
        }
        if let Some(moved) = word(r#""move":""#) {
            let at = of.filter(|_| !said.contains(r#""status":"out""#));
            self.note(format!("read: another is at {at:?}"));
            // Older than what was asked for here, it's over.
            let still = moved.parse().is_ok_and(|moved: u32| match self.order {
                Some(_) => moved > self.moves_answered,
                None => moved > self.moves_before_mine,
            });
            self.read = moved.parse().unwrap();
            self.may_be_undone(at);
            if still
                && self.person.confirmed
                && self.person.wants.is_some()
                && self.person.wants.as_deref() != at
            {
                self.steps_back(at);
            }
            self.person.hears(at, still);
        }
        if said.starts_with("event: room.gone") && !self.unheard.is_empty() {
            let room = self.unheard.remove(0);
            self.person.unsure |= self.person.in_doubt();
            self.note(format!("read: {room} is gone"));
            self.person.has_no_place_in(room);
        }
    }

    /// Back in the room before, it's asked for again when another one may have me by now. Until the
    /// answer it's what I ask for here, and not only where I am.
    fn goes_back_by_asking(&mut self) {
        if self.order.is_some() {
            let wants = self.person.wants.as_deref();
            let another = |room: &String| Some(room.as_str()) != wants;
            self.person.confirmed &= !self.owed.iter().any(another);
        }
    }

    /// It may have chosen a room I gave up on here.
    fn steps_back(&mut self, at: Option<&str>) {
        self.given_up.retain(|(_, of, _)| Some(of.as_str()) != at);
        self.owed.clear();
    }

    /// As it arrives. None: older than what I chose since, and nothing is done.
    fn takes(&mut self, call: Call, room: &str, mark: &Mark) -> Option<Result<Seat, Problem>> {
        if let Some(order) = &mut self.order {
            if !order.takes(call, mark) {
                order.any = order.any.max(mark.number);
                return None;
            }
            order.took(call, mark);
        }
        Some(self.does(call, room))
    }

    /// Long after I gave up on it.
    fn does_late(&mut self, call: Call, room: &str, number: u32, mark: &Mark) -> bool {
        if self.order.is_some() {
            return self.takes(call, room, mark).is_some_and(|done| done.is_ok());
        }
        let there = self.at.as_ref().is_some_and(|(at, _)| at == room);
        if there == (call != Call::Exit) {
            // It changes nothing.
            return true;
        }
        let on_its_way = self.flying > 0 && self.calls == number;
        let remembered = on_its_way || self.explains(call, Some(room));
        // Of two into the same room, only one is remembered.
        let one = (call, room.to_owned());
        self.person.unsure |= self.taken_in.as_ref().is_some_and(|(call, _)| *call == number);
        self.person.unsure |= self.person.in_doubt() || (remembered && self.done_late.contains(&one));
        self.done_late.push(one);
        if remembered {
            if call != Call::Exit {
                self.owed.insert(room.to_owned());
            }
            let theirs = self.theirs.take();
            let done = self.does(call, room).is_ok();
            if self.at.as_ref().map(|(at, _)| at) == theirs.as_ref() {
                self.theirs = theirs;
            }
            return done;
        }
        // As if another one did it.
        let (was, line) = (self.at.clone(), self.line.take());
        let done = self.does(call, room).is_ok();
        let to = std::mem::replace(&mut self.at, was);
        self.line = line;
        if done && to != self.at {
            self.another_goes(to.as_ref().map(|(room, seat)| (room.as_str(), *seat)));
        }
        done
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
                // Asked for before my other one took over: the seat is that one's all the same.
                self.theirs = self.taken_over.clone().filter(|of| of == room);
                self.goes(Some((room, seat)));
                Ok(serde_json::from_str(seat).unwrap())
            }
            Call::Accept if there == Some(OFFERED) => {
                self.theirs = None;
                self.goes(Some((room, IN)));
                Ok(Seat::In)
            }
            Call::Accept => no("No seat is held for you"),
            Call::Exit => {
                if there.is_some() {
                    // With the marks, one pressed before my other one went in never comes this far.
                    if self.order.is_none()
                        && (self.owed.contains(room) || self.owed_exit.as_deref() == Some(room))
                    {
                        self.theirs = None;
                    }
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

    async fn call(&self, call: Call, room: &str, mark: &Mark) -> Result<Done<Seat>, Problem> {
        let what = format!("{call:?} {room}").to_lowercase();
        let (began, there, back, fate, long, number) = self.with(|api| {
            api.note(&what);
            api.taken_over = None;
            api.accepting |= call == Call::Accept;
            if call == Call::Enter && api.person.wants.as_deref() == Some(room) {
                api.person.confirmed = false;
            }
            if call != Call::Exit {
                api.owed.insert(room.to_owned());
            } else if api.owed.contains(room) {
                api.owed_exit = Some(room.to_owned());
            }
            (api.calls, api.flying) = (api.calls + 1, api.flying + 1);
            let (calm, began) = (api.calm, api.began);
            let mut any = |most| if calm { 0 } else { api.any(most) };
            let (there, back) = (any(1500), any(1500));
            let fate = if calm { 9 } else { any(12) };
            (began, there, back, fate, any(3) == 1, api.calls)
        });
        let answers = BEGAN.scope(began, async {
            after(there, 0).await;
            let answer = match fate {
                0 => Err("lost on its way there"),
                2 => {
                    // Given up on here, and done there long after.
                    let (api, room, what, mark) = (self.clone(), room.to_owned(), what.clone(), mark.clone());
                    let later = 500 + self.with(|api| api.any(40_000));
                    tokio::spawn(BEGAN.scope(began, async move {
                        after(later, 0).await;
                        api.with(|api| {
                            let done = api.does_late(call, &room, number, &mark);
                            api.note(format!("{what}: done now, {done}"));
                        });
                    }));
                    Err("given up on")
                }
                _ => Ok(self.with(|api| {
                    let done = api.takes(call, room, mark);
                    let moved = api.order.as_ref().map(|order| order.moved.max(order.started));
                    // Up to the last one that was mine, whatever is told later is older than it.
                    let mine = api.order.as_ref().is_some_and(|order| order.mine);
                    (done, moved, mine.then_some(api.moves))
                })),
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
                Ok((None, ..)) => "too old",
                Ok((Some(Ok(_)), ..)) => "yes",
                Ok((Some(Err(_)), ..)) => "no",
            };
            api.note(format!("{what}: {word}"));
            if let Ok((Some(Ok(_)), _, Some(moves))) = &answer {
                api.moves_answered = *moves;
            }
            api.person.unsure |= api.person.in_doubt();
            let taken = api.taken_in == Some((api.calls, room.to_owned()));
            if answer.is_err() && !taken {
                let given_up = (call, room.to_owned(), Instant::now());
                api.given_up.push(given_up);
                if fate == 1 {
                    api.done_late.push((call, room.to_owned()));
                }
            }
            if answer.is_ok() {
                api.accepting = false;
            }
            let refused = matches!(answer, Ok((Some(Err(_)), ..))) && api.order.is_some();
            if answer.is_ok() && (call == Call::Exit || (call == Call::Enter && refused)) {
                api.owed.remove(room);
            }
            match &answer {
                Ok((Some(Ok(_)), ..)) if call != Call::Exit => {
                    if api.taken_in.as_ref().is_none_or(|(call, _)| *call != api.calls) {
                        api.owed.clear();
                    }
                    if api.taken_over.as_deref() != Some(room) {
                        api.owed.insert(room.to_owned());
                    }
                    if api.person.wants.as_deref() == Some(room) {
                        api.is_explained(room);
                    }
                    api.person.is_let_in(room);
                }
                Ok((Some(Err(_)), ..)) if call == Call::Enter => api.person.has_no_place_in(room),
                _ => {}
            }
        });
        match answer {
            Err(_) => Err(Problem::NotReached),
            Ok((None, moved, _)) => Ok(Done::Outdated(moved.unwrap_or_default())),
            Ok((Some(done), moved, _)) => done.map(|seat| Done::Yes(seat, moved)),
        }
    }

    fn cut(&self) {
        self.with(|api| {
            // Out by another one, or by a restart: nobody here can tell.
            api.person.unsure |= api.person.in_doubt();
            api.line = None;
            api.pressed = false;
            api.note("cut");
        });
    }
}

impl Server for Seats {
    async fn me(&self) -> Result<Me, Problem> {
        Ok(serde_json::from_str(ME).unwrap())
    }
    async fn events(&self, _: &str) -> Result<Incoming, Problem> {
        let (line, mut said) = mpsc::unbounded_channel();
        self.with(|api| {
            let at = api.at.clone();
            let room = at.as_ref().map(|(room, _)| room.as_str());
            let moved = api
                .order
                .as_ref()
                .map(|order| (order.moved, order.started, order.by()));
            picture_of(
                &line,
                1,
                room,
                at.as_ref().map_or("null", |(_, seat)| *seat),
                moved,
            );
            if room.is_none()
                && api.moves > api.read
                && api.order.as_ref().is_some_and(|order| order.moved > 0)
            {
                // Out by my other one, and not because the API started again.
                api.person.hears(None, true);
            }
            let unread = api.order.is_some() && api.moves > api.read;
            api.read = api.moves;
            // The same when this says it.
            api.person.unsure |= room.is_none() && api.person.in_doubt();
            api.person.said_out = room != api.person.wants.as_deref();
            // What wasn't read before the cut never is: a no says it, or this picture.
            api.unheard.clear();
            if let Some(room) = room {
                let theirs = unread && api.theirs.as_deref() == Some(room);
                if theirs && api.person.confirmed && api.person.wants.as_deref() == Some(room) {
                    // My other one went into this very room during the cut, and nobody asked for it here since.
                    api.steps_back(Some(room));
                    api.person.is_elsewhere();
                } else if api.person.wants.as_deref() == Some(room) {
                    api.is_explained(room);
                    api.person.is_let_in(room);
                } else if api.theirs.as_deref() == Some(room) {
                    api.may_be_undone(Some(room));
                    if api.person.confirmed && api.person.wants.is_some() {
                        api.steps_back(Some(room));
                    }
                    api.person.unsure |= api.pressed && api.order.is_none();
                    api.person.hears(Some(room), true);
                }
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
    async fn enter(&self, room: &str, _: Option<&str>, mark: &Mark) -> Result<Done<Seat>, Problem> {
        self.call(Call::Enter, room, mark).await
    }
    async fn accept(&self, room: &str, mark: &Mark) -> Result<Done<Seat>, Problem> {
        self.call(Call::Accept, room, mark).await
    }
    async fn exit(&self, room: &str, mark: &Mark) -> Result<Done<()>, Problem> {
        Ok(match self.call(Call::Exit, room, mark).await? {
            Done::Yes(_, moved) => Done::Yes((), moved),
            Done::Outdated(moved) => Done::Outdated(moved),
        })
    }
    async fn say(&self, _: &str, _: &Words, _: &str, _: Option<&str>) -> Result<Receipt, Problem> {
        unreachable!("nobody writes here")
    }
    async fn react(&self, _: &str, _: &str, _: &str, _: bool) -> Result<(), Problem> {
        unreachable!("nor reacts")
    }
    async fn typing(&self, _: &str, _: bool) -> Result<bool, Problem> {
        unreachable!("nor says so")
    }
    async fn delete_message(&self, _: &str, _: &str) -> Result<(), Problem> {
        unreachable!("nor deletes")
    }
    async fn confirm(&self) -> Result<(), Problem> {
        Ok(())
    }
    async fn talked(&self, _: &str, _: u64) -> Result<(), Problem> {
        Ok(())
    }
    fn sign_out(
        &self,
        _: Option<(Code, u64)>,
        _: Vec<(Code, Mark)>,
    ) -> impl Future<Output = ()> + Send + 'static {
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
        if press == Press::Accept && seen.at.as_deref() != Some(page) {
            // Not there any more: nothing to take.
            return;
        }
        let there = seen.at.as_deref() == Some(page) && seen.leaving.as_deref() != Some(page);
        self.api.with(|api| {
            api.note(format!(
                "  {press:?} {page}, at {:?} on the page",
                seen.at.as_deref()
            ));
            api.pressed = true;
            api.person.unsure |= api.person.in_doubt();
            // Cancelling what already got its no does nothing.
            let leaves =
                press == Press::GoOut || (press == Press::TakeBack && seen.wants.as_deref() == Some(page));
            let shown = seen.at.as_deref() == Some(page);
            let was_there = api.person.mine && api.person.wants.as_deref() == Some(page);
            // One that was never asked for has nothing to be told.
            if leaves && (api.order.is_none() || shown || was_there) {
                api.owed.insert(page.to_owned());
            }
            // The one that took over here is known of, whatever is still to be read.
            let known =
                api.read == api.moves || (api.order.is_some() && api.took_over.as_deref() == Some(page));
            if shown && leaves && known && api.theirs.as_deref() == Some(page) {
                (api.theirs, api.taken_over) = (None, None);
            }
            // Its page shows it, answered or not.
            let wants = api.person.wants.as_deref();
            // What was shown as mine is left for the next one, and told if that one doesn't take me.
            let left = wants.filter(|wants| press == Press::Enter && seen.at.as_deref() == Some(*wants));
            api.owed.extend(left.map(str::to_owned));
            let moves_on = press == Press::Enter && wants != Some(page);
            api.person.mine |=
                moves_on && !api.person.said_out && seen.at.as_deref() == wants && seen.leaving != seen.at;
            match press {
                Press::Enter => {
                    api.person.enters(page);
                    // Its page shows me in it already.
                    api.person.mine |= there;
                    // With the marks it's asked for again: the page can be wrong.
                    api.person.confirmed |= there;
                    api.person.confirmed &= api.order.is_none();
                    if moves_on {
                        api.goes_back_by_asking();
                    }
                }
                Press::Accept => api.person.accepts(page),
                Press::GoOut => api.person.goes_out(page, there),
                Press::TakeBack => {
                    let still_asked = api.person.wants.as_deref() == Some(page);
                    api.person.takes_back(page);
                    if still_asked {
                        api.goes_back_by_asking();
                    }
                }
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
            let still = api.flying == 0
                && api.line.is_some()
                && api.unheard.is_empty()
                && !api.person.unsure
                && !api.person.in_doubt();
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
        let (at, theirs, right, calls) = self.api.with(|api| {
            api.quiets += 1;
            if api.person.unsure {
                // Either was fair, and from here on it's what it is.
                api.unsures += 1;
                api.person = Person {
                    wants: now.wants.as_ref().map(ToString::to_string),
                    mine: true,
                    confirmed: true,
                    marks: api.order.is_some(),
                    ..Person::default()
                };
                let at = api.at.as_ref().map(|(at, _)| at.clone());
                api.theirs = at.filter(|_| now.wants.is_none());
            }
            (
                api.at.clone(),
                api.theirs.clone(),
                api.person.wants.clone(),
                api.calls,
            )
        });
        let room = at.as_ref().map(|(room, _)| room.clone());
        // With no room wanted here, another Xovê's seat is still there.
        assert_eq!(room, right.clone().or(theirs), "in the right room: {story}");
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
        self.api.with(|api| {
            api.calm = false;
            api.done_late.clear();
        });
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
                    (api.at, api.theirs) = (None, None);
                    api.clock += 1;
                    let started = api.clock;
                    api.order = api.order.take().map(|_| Order {
                        started,
                        ..Order::default()
                    });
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
                    api.theirs = None;
                    api.goes_as(None, "");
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
                    api.goes_as(Some((&room, seat)), "");
                }
            }),
            7 if api.with(|api| api.order.is_some()) => {
                self.core.slept();
                api.cut();
            }
            _ => return false,
        }
        true
    }

    /// Another Xovê of mine takes this one's video, goes somewhere or out, whatever this one is doing.
    fn another(&self) {
        let seated = self.now().seated_in().cloned();
        let taken = self.api.with(|api| {
            let kind = api.any(4);
            if let Some(seated) =
                seated.filter(|room| kind < 2 && !api.gone.contains(room.to_string().as_str()))
            {
                api.note(format!("another takes over {seated}"));
                // It asks for the seat too: after a restart nobody has it.
                let there = api.at.clone().filter(|(at, _)| *at == *seated);
                let (_, seat) = there.unwrap_or((String::new(), IN));
                api.theirs = Some(seated.to_string());
                api.moves_before_mine = api.moves;
                api.is_a_move(false, true);
                api.goes_as(Some((&seated, seat)), "");
                api.steps_back(Some(&seated));
                api.taken_over = Some(seated.to_string());
                api.took_over = api.taken_over.clone();
                api.taken_in = Some((api.calls, seated.to_string()));
                api.person.is_elsewhere();
                return Some(seated);
            }
            let to = [Some(SOFA), Some(GAMES), Some("DESK"), None][api.any(4) as usize];
            let at = api.at.as_ref().map(|(at, _)| at.as_str());
            let to = api.explained.filter(|room| at != Some(*room)).or(to);
            if to == api.explained {
                api.explained = None;
            }
            let at = api.at.as_ref().map(|(at, _)| at.as_str());
            if at == to || to.is_some_and(|to| api.gone.contains(to)) {
                return None;
            }
            api.note(format!("another goes to {to:?}"));
            api.another_goes(to.map(|to| (to, IN)));
            None
        });
        if let Some(room) = taken {
            self.core.taken_over(room);
        }
    }
}

thread_local! {
    static LUCK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// From 0 to 1, the next of this evening's own.
fn luck() -> f64 {
    let next = LUCK.get().wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
    LUCK.set(next);
    f64::from((next >> 32) as u32) / (f64::from(u32::MAX) + 1.0)
}

/// How many quiet times it had, and in how many of them it couldn't be told where I should be.
async fn one_evening(number: u64, marks: bool) -> (u32, u32) {
    let began = Instant::now();
    let api = Seats(Arc::new(Mutex::new(Inside {
        random: (number + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        order: marks.then(Order::default),
        clock: 1000,
        at: None,
        theirs: None,
        given_up: vec![],
        explained: None,
        done_late: vec![],
        owed: HashSet::new(),
        owed_exit: None,
        moves: 0,
        read: 0,
        moves_before_mine: 0,
        moves_answered: 0,
        taken_over: None,
        took_over: None,
        accepting: false,
        taken_in: None,
        pressed: false,
        quiets: 0,
        unsures: 0,
        line: None,
        calm: true,
        sofa_is_closed: false,
        full: HashSet::from([FULL]),
        gone: HashSet::new(),
        flying: 0,
        calls: 0,
        unheard: vec![],
        person: Person {
            marks,
            ..Person::default()
        },
        log: vec![],
        began,
    })));
    // The waits are by chance too, and the same ones when an evening is played again.
    LUCK.set(number);
    let (core, work) = start_with(api.clone(), luck);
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
                // Nobody presses anything on the page of a room that's gone.
                if !api.with(|api| api.gone.contains(page)) {
                    evening.presses(press, page).await;
                }
                after(rests / 2, 2).await;
                evening.troubles += u32::from(evening.trouble());
                // The hardest moments come more often: a call for the seat it takes over, and the time after one that
                // had no answer was explained.
                let taken = evening.now().wants == evening.now().at;
                let hard = api.with(|api| {
                    (api.flying > 0 && taken)
                        || (api.flying == 0
                            && api
                                .explained
                                .is_some_and(|room| api.at.as_ref().is_none_or(|(at, _)| at != room)))
                });
                if api.with(|api| api.any(if hard { 2 } else { 8 })) == 0 {
                    evening.another();
                    evening.troubles += 1;
                }
                after(rests, 2).await;
                evening.heard().await;
                evening.agrees();
                if then < 2 {
                    evening.quiet().await;
                    after(1, 2).await;
                }
            }
            evening.quiet().await;
        })
        .await;
    work.abort();
    api.with(|api| (api.quiets, api.unsures))
}

#[tokio::test(start_paused = true)]
async fn whatever_is_pressed_im_where_i_asked_to_be_also_with_an_api_from_before_the_marks() {
    let (mut quiets, mut unsures) = (0, 0);
    for evening in 0..500 {
        let (all, unsure) = one_evening(evening, false).await;
        (quiets, unsures) = (quiets + all, unsures + unsure);
    }
    // One that excuses everything proves nothing.
    println!("couldn't be told: {unsures} of {quiets}");
    assert!(unsures * 8 < quiets, "couldn't be told: {unsures} of {quiets}");
}

/// The API orders the calls and says when I moved, so there's always one right answer.
#[tokio::test(start_paused = true)]
async fn with_the_marks_im_always_where_i_asked_to_be() {
    let (mut quiets, mut unsures) = (0, 0);
    for evening in 0..500 {
        let (all, unsure) = one_evening(evening, true).await;
        (quiets, unsures) = (quiets + all, unsures + unsure);
    }
    println!("couldn't be told: {unsures} of {quiets}");
    assert_eq!(unsures, 0, "couldn't be told, of {quiets}");
}
