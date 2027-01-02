//! The card of a person in the room's list. It opens at once with what the room knows of them; what they say of
//! themselves and their role here are asked for each time, and kept to show at once the next time. When it comes and when it
//! leaves is the window's.
use crate::{
    AppWindow, CardAccount, Cards, PersonCard, RoomPerson, RoomRole, Watching, banner, browser, join::words,
    person::decoded,
};
use slint::{Color, ComponentHandle, Global, Image, Model, ModelRc, VecModel, Weak};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    Url,
    api::{Api, Problem},
    networks::{Account, Network},
    now::{Banner, Now},
    profile::Person,
    room::Code,
    rooms::{Member, Role},
};
use xove_design::{Picture, ToastLine, banner_across, banner_squares, drawn, whole_banner};

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
pub(crate) const NO_BROWSER: &str = "The browser could not be opened.";
/// How many of their accounts show. The others are counted.
const ACCOUNTS: usize = 5;
/// How much of the banner's colour its line keeps, the rest being white: it's seen on the banner too.
const LINE: f32 = 0.7;

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Desk(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    news: watch::Receiver<Now>,
    toasts: ToastLine,
    /// Two: the last one leaves while the next one comes.
    cards: Rc<VecModel<PersonCard>>,
    read: Read,
    /// Who is in the room for good, as last read.
    members: RefCell<(Code, Vec<Member>)>,
    /// Counts what was asked: an answer to an older question changes nothing.
    turn: Cell<u32>,
    failed: Cell<bool>,
    trying: Cell<bool>,
    changing: Cell<bool>,
    given: Cell<bool>,
    tell: mpsc::UnboundedSender<&'static str>,
}

/// What's known of people so far, by their code: a card and a page each show at once what the other one read.
pub(crate) type Read = Rc<RefCell<HashMap<Code, Known>>>;

/// What someone says of themselves, with their banner ready to show.
#[derive(Clone)]
pub(crate) struct Known {
    pub person: Person,
    /// Whole, or its squares when it's shown in them.
    pub banner: Image,
    pub line: Vec<Color>,
    pub edge: Color,
}

pub(crate) fn connect(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    news: watch::Receiver<Now>,
    toasts: &ToastLine,
) -> Read {
    let (tell, mut told) = mpsc::unbounded_channel();
    let desk = Desk(Rc::new(Inner {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        news: news.clone(),
        toasts: toasts.clone(),
        cards: Rc::new(VecModel::from(vec![PersonCard::default(); 2])),
        read: Read::default(),
        members: RefCell::default(),
        turn: Cell::default(),
        failed: Cell::default(),
        trying: Cell::default(),
        changing: Cell::default(),
        given: Cell::default(),
        tell,
    }));
    let cards = Cards::get(window);
    cards.set_cards(ModelRc::from(desk.0.cards.clone()));
    let here = desk.clone();
    cards.on_show(move |code| here.open(&code));
    let here = desk.clone();
    cards.on_people_changed(move || here.follow_the_list());
    let here = desk.clone();
    cards.on_try_again(move || here.ask());
    let here = desk.clone();
    cards.on_give(move |moderator| here.give(if moderator { Role::Moderator } else { Role::Member }));
    let here = desk.clone();
    cards.on_go_to(move |account| here.go_to(account));
    let toasts = toasts.clone();
    cards.on_copied(move |says| toasts.good(says));
    let read = desk.0.read.clone();
    let following = async move {
        let mut news = news;
        let numbers = |now: &Now| (now.members_news, now.profile_news);
        let mut last = numbers(&news.borrow_and_update());
        loop {
            tokio::select! {
                changed = news.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let now = numbers(&news.borrow_and_update());
                    if now != last {
                        last = now;
                        desk.ask();
                    }
                    // My own role may be another one.
                    desk.draw();
                }
                Some(words) = told.recv() => desk.0.toasts.bad(words),
            }
        }
    };
    slint::spawn_local(following).expect("the window's thread is this one");
    read
}

impl Desk {
    /// Puts someone in the card that isn't showing. The one that's theirs already stays.
    fn open(&self, code: &str) -> bool {
        let Some(window) = self.0.window.upgrade() else {
            return false;
        };
        if self.found(code).is_none() {
            return false;
        }
        let cards = Cards::get(&window);
        if cards.get_open() == code {
            return true;
        }
        for flag in [&self.0.failed, &self.0.changing, &self.0.given] {
            flag.set(false);
        }
        cards.set_turn(1 - cards.get_turn());
        cards.set_open(code.into());
        self.draw();
        self.ask();
        true
    }

    fn whose(&self) -> Option<Code> {
        let window = self.0.window.upgrade()?;
        let open = Cards::get(&window).get_open();
        (!open.is_empty()).then(|| open.into())
    }

    /// Them in the list, and whether they're live.
    fn found(&self, code: &str) -> Option<(RoomPerson, bool)> {
        in_the_list(&self.0.window.upgrade()?, code)
    }

    /// Whoever left takes their card with them.
    fn follow_the_list(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        forget_who_left(&window);
        self.draw();
    }

    fn draw(&self) {
        let (Some(window), Some(code)) = (self.0.window.upgrade(), self.whose()) else {
            return;
        };
        let Some((person, live)) = self.found(&code) else {
            return;
        };
        let now = self.0.news.borrow();
        let room = now.seated_in();
        let role = room.and_then(|room| self.role(room, &code));
        let mine = room.and_then(|room| now.rooms.iter().find(|mine| mine.code == *room));
        let read = self.0.read.borrow();
        let known = read.get(&code);
        let mut card = PersonCard {
            person,
            live,
            told: known.is_some(),
            failed: known.is_none() && self.0.failed.get(),
            trying: self.0.trying.get(),
            role: match role {
                Some(Role::Owner) => RoomRole::Owner,
                Some(Role::Moderator) => RoomRole::Moderator,
                Some(Role::Member) | None => RoomRole::Member,
            },
            has_role: role.is_some(),
            may_change: mine.is_some_and(|mine| mine.role == Role::Owner)
                && role.is_some_and(|role| role != Role::Owner),
            changing: self.0.changing.get(),
            given: self.0.given.get(),
            ..PersonCard::default()
        };
        if let Some(known) = known {
            let profile = &known.person.profile;
            card.banner = known.banner.clone();
            card.squares = profile.banner.pixels;
            card.edge = known.edge;
            card.line = ModelRc::new(VecModel::from(known.line.clone()));
            card.about = profile.about.as_deref().unwrap_or_default().trim().into();
            card.before = rows(known.person.previous.iter().map(|name| name.as_str().into()));
            card.accounts = rows(profile.accounts.iter().take(ACCOUNTS).map(|account| CardAccount {
                network: place(account.network),
                handle: account.handle.as_str().into(),
                has_page: page(account).is_some(),
            }));
            card.more = profile.accounts.len().saturating_sub(ACCOUNTS) as i32;
        }
        let at = Cards::get(&window).get_turn() as usize;
        // Its lists are other ones each time, so what they hold is compared.
        if self.0.cards.row_data(at).is_none_or(|last| !same(&last, &card)) {
            self.0.cards.set_row_data(at, card);
        }
    }

    /// None until who is in the room is known. Whoever isn't in it for good has no other role.
    fn role(&self, room: &str, code: &str) -> Option<Role> {
        let members = self.0.members.borrow();
        let (of, all) = &*members;
        if of != room {
            return None;
        }
        let member = all.iter().find(|one| one.code == code);
        Some(member.map_or(Role::Member, |one| one.role))
    }

    /// Asks for whoever's card is open. What's known of them stays meanwhile.
    fn ask(&self) {
        let Some(code) = self.whose() else { return };
        let turn = self.next_turn();
        self.0.trying.set(true);
        self.draw();
        let room = self.0.news.borrow().seated_in().cloned();
        let api = self.0.api.clone();
        let asked = code.clone();
        let asking = self.0.work.spawn(async move {
            let members = async {
                let room = room?;
                let all = api.members(&room).await.ok()?;
                Some((room, all))
            };
            tokio::join!(person(&api, &asked), members)
        });
        let here = self.clone();
        let answer = async move {
            let (person, members) = asking.await.unwrap_or((Err(Problem::NotReached), None));
            // Good whoever's card is open by now.
            let read = person.is_ok();
            if let Ok((person, made)) = person {
                here.0.read.borrow_mut().insert(code, known(person, made));
            }
            if turn != here.0.turn.get() {
                return here.draw();
            }
            if let Some(members) = members {
                *here.0.members.borrow_mut() = members;
            }
            here.0.trying.set(false);
            here.0.failed.set(!read);
            here.draw();
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn next_turn(&self) -> u32 {
        self.0.turn.set(self.0.turn.get().wrapping_add(1));
        self.0.turn.get()
    }

    /// They have it once the API says so. If it says no, a toast says why.
    fn give(&self, role: Role) {
        let room = self.0.news.borrow().seated_in().cloned();
        let (Some(code), Some(room)) = (self.whose(), room) else {
            return;
        };
        if self.0.changing.replace(true) {
            return;
        }
        // What was asked before may tell of the role they had.
        let turn = self.next_turn();
        self.draw();
        let (api, asked) = (self.0.api.clone(), (room.clone(), code.clone()));
        let asking = (self.0.work).spawn(async move { api.give_role(&asked.0, &asked.1, role).await });
        let here = self.clone();
        let answer = async move {
            let answer = asking.await.unwrap_or(Err(Problem::NotReached));
            let same = here.whose().as_ref() == Some(&code);
            if same {
                here.0.changing.set(false);
            }
            match answer {
                Ok(all) => {
                    here.0.given.set(same);
                    *here.0.members.borrow_mut() = (room, all);
                }
                Err(problem) => here.0.toasts.bad(words(problem, NOT_DONE)),
            }
            here.draw();
            if turn == here.0.turn.get() {
                // Whatever was being asked before it was dropped.
                here.ask();
            }
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn go_to(&self, account: i32) {
        let page = self.whose().and_then(|code| {
            let read = self.0.read.borrow();
            let accounts = &read.get(&code)?.person.profile.accounts;
            page(accounts.get(usize::try_from(account).ok()?)?)
        });
        if let Some(page) = page {
            let tell = self.0.tell.clone();
            browser::open(&page, move |error| {
                eprintln!("The browser didn't open: {error}");
                let _ = tell.send(NO_BROWSER);
            });
        }
    }
}

fn forget_who_left(window: &AppWindow) {
    let cards = Cards::get(window);
    for code in [cards.get_near(), cards.get_keyed(), cards.get_open()] {
        if !code.is_empty() && in_the_list(window, &code).is_none() {
            cards.invoke_gone(code.clone());
            if cards.get_open() == code {
                cards.invoke_close();
            }
        }
    }
}

fn in_the_list(window: &AppWindow, code: &str) -> Option<(RoomPerson, bool)> {
    let watching = Watching::get(window);
    let of = |rows: ModelRc<RoomPerson>| rows.iter().find(|row| row.code == code);
    let live = of(watching.get_live()).map(|row| (row, true));
    let others = || of(watching.get_others()).or_else(|| of(watching.get_away()));
    live.or_else(|| others().map(|row| (row, false)))
}

/// What someone says of themselves, and their banner: their picture, their colours or their code's.
async fn person(api: &Api, code: &str) -> Result<(Person, Option<Picture>), Problem> {
    let person = api.person(code).await?;
    let banner = banner_of(api, &person.profile.banner, code).await;
    Ok((person, banner))
}

/// As it's shown: whole, or in squares.
pub(crate) async fn banner_of(api: &Api, banner: &Banner, code: &str) -> Option<Picture> {
    let bytes = match banner.shown_picture() {
        Some(path) => api.picture(path).await.ok(),
        None => None,
    };
    let (look, code) = (banner.clone(), code.to_owned());
    let made = tokio::task::spawn_blocking(move || {
        let picture = bytes.and_then(|bytes| decoded(&bytes, None));
        let picture = picture.or_else(|| drawn(&banner::spots(&look, &code)))?;
        if look.pixels {
            banner_squares(&picture)
        } else {
            whole_banner(&picture)
        }
    });
    made.await.ok().flatten()
}

pub(crate) fn known(person: Person, banner: Option<Picture>) -> Known {
    let across = banner.as_ref().map(banner_across).unwrap_or_default();
    let colours = across.map(|point| Color::from_rgb_u8(point.r, point.g, point.b));
    let white = Color::from_rgb_u8(255, 255, 255);
    Known {
        person,
        banner: banner.map(Image::from_rgba8_premultiplied).unwrap_or_default(),
        line: colours.map(|colour| colour.mix(&white, LINE)).to_vec(),
        edge: colours[0],
    }
}

fn rows<T: Clone + 'static>(all: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(all.collect::<Vec<_>>()))
}

fn same(one: &PersonCard, other: &PersonCard) -> bool {
    let lists = |card: &PersonCard| PersonCard {
        line: ModelRc::default(),
        before: ModelRc::default(),
        accounts: ModelRc::default(),
        person: RoomPerson {
            lines: ModelRc::default(),
            ..card.person.clone()
        },
        ..card.clone()
    };
    one.line.iter().eq(other.line.iter())
        && one.before.iter().eq(other.before.iter())
        && one.accounts.iter().eq(other.accounts.iter())
        && lists(one) == lists(other)
}

/// The page they gave, when it can be opened.
pub(crate) fn page(account: &Account) -> Option<Url> {
    let page = Url::parse(account.url.as_deref()?).ok()?;
    matches!(page.scheme(), "http" | "https").then_some(page)
}

/// Where the window has its sign.
pub(crate) fn place(network: Network) -> i32 {
    let at = Network::ALL.iter().position(|one| *one == network);
    at.unwrap_or_default() as i32
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        e2e_rooms::alone_in,
        made_up::{self, Answer, until},
        room::tests::now,
    };
    use slint::SharedString;
    use std::sync::{Arc, Mutex};
    use xove_core::rooms::MyRoom;

    /// A card with nothing but what the room knows, for what moves without the API.
    pub fn pretend(window: &AppWindow) {
        let cards = Rc::new(VecModel::from(vec![PersonCard::default(); 2]));
        Cards::get(window).set_cards(ModelRc::from(cards.clone()));
        let shown = window.as_weak();
        let put = move |code: &SharedString, others: bool| {
            let window = shown.unwrap();
            let all = Cards::get(&window);
            let Some((person, live)) = in_the_list(&window, code) else {
                return false;
            };
            if others && all.get_open() != *code {
                all.set_turn(1 - all.get_turn());
                all.set_open(code.clone());
            }
            let card = PersonCard {
                person,
                live,
                has_role: true,
                may_change: true,
                before: rows(["Captain".into()].into_iter()),
                ..PersonCard::default()
            };
            cards.set_row_data(all.get_turn() as usize, card);
            true
        };
        let puts = put.clone();
        Cards::get(window).on_show(move |code| puts(&code, true));
        let shown = window.as_weak();
        Cards::get(window).on_people_changed(move || {
            let window = shown.unwrap();
            forget_who_left(&window);
            put(&Cards::get(&window).get_open(), false);
        });
    }

    /// The made-up people of the card's drawing.
    pub fn profile_of(code: &str) -> Option<String> {
        let account = |network: &str, handle: &str, page: bool| {
            let url = page.then(|| format!("https://{}.example.test/{handle}", network.to_lowercase()));
            serde_json::json!({ "network": network, "handle": handle, "url": url })
        };
        let look = |colours: [&str; 3]| {
            let places = [(8, 40), (50, 60), (94, 40)];
            let all = colours.iter().zip(places);
            let all: Vec<_> = all
                .map(|(colour, (x, y))| serde_json::json!({ "colour": colour, "x": x, "y": y, "strength": 70 }))
                .collect();
            serde_json::json!({ "type": "spots", "colours": all })
        };
        let (name, before, about, colours, accounts) = match code {
            "LEO" => (
                "Leo",
                vec!["Captain Leo", "leo_77", "Leozin"],
                Some("Racing games on weekdays, my dog on camera the rest of the time."),
                look(["#8a63d9", "#d0607a", "#e0744a"]),
                vec![
                    account("TWITCH", "leoplays", true),
                    account("YOUTUBE", "Leo on track", true),
                    account("STEAM", "leo", true),
                    account("DISCORD", "leo.77", false),
                    account("XBOX", "Leo 77", false),
                    account("GITHUB", "leo", true),
                    account("REDDIT", "leo", true),
                ],
            ),
            "DAVI" => (
                "Davi",
                vec!["Davizao"],
                Some("Friday nights: football, then anything."),
                look(["#7a1f2b", "#c8553d", "#f2b632"]),
                vec![
                    account("PLAYSTATION", "davi_fc", false),
                    account("DISCORD", "davi", false),
                ],
            ),
            "NINA" => ("Nina", vec![], None, serde_json::Value::Null, vec![]),
            _ => return None,
        };
        let profile = serde_json::json!({
            "code": code, "name": name, "previousNames": before, "about": about, "accounts": accounts, "picture": null,
            "banner": null, "bannerColours": colours, "bannerShows": "colours", "bannerPixels": false, "joined": "2026-09-01",
        });
        Some(profile.to_string())
    }

    pub fn members(moderators: &[&str]) -> String {
        let all = ["HUGO", "BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
        let all: Vec<_> = all
            .iter()
            .map(|code| {
                let role = match *code {
                    "HUGO" => "OWNER",
                    code if moderators.contains(&code) => "MODERATOR",
                    _ => "MEMBER",
                };
                serde_json::json!({ "code": code, "name": code, "picture": null, "role": role, "since": "2026-09-01T10:00:00Z" })
            })
            .collect();
        serde_json::to_string(&all).unwrap()
    }

    struct There {
        window: AppWindow,
        news: watch::Sender<Now>,
        inside: crate::room::Inside,
        says: Arc<Mutex<HashMap<String, Answer>>>,
        asked: Arc<Mutex<Vec<made_up::Asked>>>,
        _work: tokio::runtime::Runtime,
    }

    impl There {
        fn new(role: Role) -> Self {
            let window = AppWindow::new().unwrap();
            window.set_showing(crate::Showing::App);
            window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
            window.set_open("SOFA".into());
            window.show().unwrap();
            let says: Arc<Mutex<HashMap<String, Answer>>> = Arc::default();
            let told = says.clone();
            let (api, asked) = made_up::api(move |what| {
                let told = told.lock().unwrap();
                let answer = told.get(what).map(|answer| Answer {
                    status: answer.status,
                    body: answer.body.clone(),
                });
                answer.unwrap_or_else(|| Answer::no(500))
            });
            let work = tokio::runtime::Runtime::new().unwrap();
            let mut whole = now("BIA screen", &["BIA", "LEO", "NINA", "DAVI"]);
            whole.rooms = vec![MyRoom {
                role,
                ..whole.rooms.remove(0)
            }];
            let (news, heard) = watch::channel(whole.clone());
            let (core, _following) = xove_core::live::start(api.clone());
            let screen = crate::streams::Screen::new(&crate::streams::Feeds::default());
            let (wants, _wanted) = watch::channel(crate::streams::Wanted::default());
            let inside = crate::room::connect(&window, work.handle(), &api, &core, &screen, wants);
            connect(
                &window,
                work.handle(),
                &api,
                heard,
                &crate::signing::toasts(&window),
            );
            let it = Self {
                window,
                news,
                inside,
                says,
                asked,
                _work: work,
            };
            it.tells("GET /api/rooms/SOFA/members", Answer::ok(members(&["LEO"])));
            for code in ["LEO", "NINA", "DAVI"] {
                it.tells(
                    &format!("GET /api/people/{code}"),
                    Answer::ok(profile_of(code).unwrap()),
                );
            }
            it.show(&whole);
            it
        }

        fn tells(&self, what: &str, answer: Answer) {
            self.says.lock().unwrap().insert(what.into(), answer);
        }

        fn show(&self, now: &Now) {
            self.news.send_replace(now.clone());
            self.inside
                .show(&self.window, now, &crate::pictures::Pictures::default());
        }

        fn card(&self) -> PersonCard {
            let cards = Cards::get(&self.window);
            cards.get_cards().row_data(cards.get_turn() as usize).unwrap()
        }

        fn opens(&self, code: &str) {
            let cards = Cards::get(&self.window);
            assert!(cards.invoke_show(code.into()));
            // As from the menu: with no mouse on it, it would close while its answers are on their way.
            cards.set_held(true);
        }

        fn toast(&self) -> String {
            crate::Toasts::get(&self.window).get_text().into()
        }
    }

    /// It ends as soon as the test does.
    fn run(test: impl Future<Output = ()> + 'static) {
        made_up::run(async {
            test.await;
            slint::quit_event_loop().unwrap();
        });
    }

    fn alone(name: &str, test: fn()) {
        alone_in("card::tests", name, test);
    }

    #[test]
    fn it_opens_with_what_the_room_knows_and_the_rest_comes() {
        alone("it_opens_with_what_the_room_knows_and_the_rest_comes", || {
            run(async {
                let room = There::new(Role::Member);
                room.opens("LEO");
                let card = room.card();
                assert_eq!(
                    (card.person.name.as_str(), card.told, card.has_role),
                    ("Leo", false, false)
                );
                assert!(card.trying && !card.failed);
                until("it's read", || room.card().told && room.card().has_role).await;
                let card = room.card();
                assert!(card.about.starts_with("Racing"));
                assert_eq!(card.before.iter().next().as_deref(), Some("Captain Leo"));
                let accounts: Vec<_> = card.accounts.iter().collect();
                assert_eq!((accounts.len(), card.more), (ACCOUNTS, 2));
                assert_eq!((accounts[0].network, accounts[0].has_page), (4, true));
                assert_eq!(
                    (accounts[3].handle.as_str(), accounts[3].has_page),
                    ("leo.77", false)
                );
                assert_eq!(
                    (card.role, card.may_change),
                    (RoomRole::Moderator, false),
                    "I'm not the owner"
                );
                assert!(card.banner.size().width > 0 && card.line.row_count() == 5);
                // Someone who wrote nothing, and then the first one again, whole at once.
                room.opens("NINA");
                until("the next one is read", || room.card().told).await;
                assert!(room.card().about.is_empty() && room.card().accounts.row_count() == 0);
                assert!(room.card().banner.size().width > 0, "their code's own");
                room.opens("LEO");
                assert!(room.card().told && room.card().has_role);
            });
        });
    }

    #[test]
    fn what_changes_shows_in_place_and_whoever_leaves_takes_it() {
        alone("what_changes_shows_in_place_and_whoever_leaves_takes_it", || {
            run(async {
                let room = There::new(Role::Owner);
                room.opens("DAVI");
                until("it's read", || room.card().told && room.card().has_role).await;
                let other = profile_of("DAVI").unwrap().replace("football", "chess");
                room.tells("GET /api/people/DAVI", Answer::ok(other));
                room.news.send_modify(|now| now.profile_news += 1);
                until("the new words", || room.card().about.contains("chess")).await;
                room.tells("GET /api/rooms/SOFA/members", Answer::ok(members(&["DAVI"])));
                room.news.send_modify(|now| now.members_news += 1);
                until("the new role", || room.card().role == RoomRole::Moderator).await;
                let mut now = room.news.borrow().clone();
                now.room = crate::room::tests::now("DAVI camera", &["DAVI"]).room;
                room.show(&now);
                assert!(room.card().live && Cards::get(&room.window).get_open() == "DAVI");
                now.room = crate::room::tests::now("", &["BIA"]).room;
                room.show(&now);
                assert_eq!(Cards::get(&room.window).get_open(), "");
                assert!(!Cards::get(&room.window).invoke_show("DAVI".into()));
            });
        });
    }

    #[test]
    fn one_that_cant_be_read_says_so_and_is_tried_again() {
        alone("one_that_cant_be_read_says_so_and_is_tried_again", || {
            run(async {
                let room = There::new(Role::Member);
                room.tells("GET /api/people/LEO", Answer::no(500));
                room.opens("LEO");
                until("it failed", || room.card().failed && !room.card().trying).await;
                assert!(room.card().person.name == "Leo" && room.card().has_role);
                room.tells("GET /api/people/LEO", Answer::ok(profile_of("LEO").unwrap()));
                Cards::get(&room.window).invoke_try_again();
                assert!(room.card().trying);
                until("it's read", || room.card().told && !room.card().failed).await;
                // From now on what was read stays, also when it can't be read again.
                room.tells("GET /api/people/LEO", Answer::no(500));
                Cards::get(&room.window).invoke_try_again();
                until("it's over", || !room.card().trying).await;
                assert!(room.card().told && !room.card().failed);
            });
        });
    }

    #[test]
    fn the_owner_gives_a_role_and_takes_it_and_a_no_puts_it_back() {
        alone(
            "the_owner_gives_a_role_and_takes_it_and_a_no_puts_it_back",
            || {
                run(async {
                    let room = There::new(Role::Owner);
                    let give = "PUT /api/rooms/SOFA/members/DAVI";
                    room.opens("DAVI");
                    until("the role", || room.card().has_role && !room.card().trying).await;
                    assert!(room.card().may_change && room.card().role == RoomRole::Member);
                    room.tells(
                        give,
                        Answer {
                            status: 409,
                            body: r#"{"detail":"Not now."}"#.into(),
                        },
                    );
                    let cards = Cards::get(&room.window);
                    cards.invoke_give(true);
                    // A second press before the answer asks nothing more.
                    cards.invoke_give(true);
                    assert!(room.card().changing);
                    until("the no", || !room.card().changing).await;
                    assert_eq!(
                        (room.card().role, room.toast().as_str()),
                        (RoomRole::Member, "Not now.")
                    );
                    let puts = || {
                        let asked = room.asked.lock().unwrap();
                        let all = asked.iter().filter(|one| one.what == give);
                        all.map(|one| one.body.clone()).collect::<Vec<_>>()
                    };
                    assert_eq!(puts().len(), 1);
                    room.tells(give, Answer::ok(members(&["DAVI"])));
                    room.tells("GET /api/rooms/SOFA/members", Answer::ok(members(&["DAVI"])));
                    cards.invoke_give(true);
                    until("the role is theirs", || room.card().role == RoomRole::Moderator).await;
                    assert!(room.card().given && room.card().may_change);
                    assert_eq!(puts()[1], r#"{"role":"MODERATOR"}"#);
                    room.tells(give, Answer::ok(members(&[])));
                    room.tells("GET /api/rooms/SOFA/members", Answer::ok(members(&[])));
                    cards.invoke_give(false);
                    until("it's taken", || room.card().role == RoomRole::Member).await;
                    // The owner's own has nothing to change.
                    let mut now = room.news.borrow().clone();
                    now.room = crate::room::tests::now("HUGO screen", &["BIA"]).room;
                    room.show(&now);
                    room.opens("HUGO");
                    until("mine", || room.card().has_role).await;
                    assert!(room.card().role == RoomRole::Owner && !room.card().may_change);
                });
            },
        );
    }

    #[test]
    fn only_a_page_on_the_web_opens() {
        let account = |url: Option<&str>| Account {
            network: Network::Steam,
            handle: "leo".into(),
            url: url.map(str::to_owned),
        };
        for (url, opens) in [
            (Some("https://example.test/leo"), true),
            (Some("file:///C:/Windows"), false),
            (Some("not one"), false),
            (None, false),
        ] {
            assert_eq!(page(&account(url)).is_some(), opens, "{url:?}");
        }
    }
}
