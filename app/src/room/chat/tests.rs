use super::{super::tests::*, *};
use crate::{
    TypingLights, made_up,
    made_up::{Answer, until},
    rooms::tests::press,
    signing,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use serde_json::{Value, json};
use slint::{
    LogicalPosition,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{
    cell::Cell,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
};
use xove_core::chat::News;

/// A room with its chat, and everything that's said in it.
pub(crate) struct Talked {
    pub(crate) room: Watched,
    desk: Desk,
    now: watch::Sender<Now>,
    chat: watch::Sender<Chat>,
    _later: mpsc::UnboundedReceiver<Later>,
}

pub(super) fn sent(code: &str, from: &str, text: &str, more: Value) -> News {
    let mut all = json!({
        "room": "SOFA", "message": code, "code": from, "name": name(from), "picture": null,
        "text": text, "at": "2027-01-01T10:00:00Z",
    });
    for (key, value) in more.as_object().unwrap() {
        all[key] = value.clone();
    }
    News::Sent(serde_json::from_value(all).unwrap())
}

impl Talked {
    pub(crate) fn new(streams: &str) -> Self {
        let room = Watched::new();
        let first = now(streams, &["BIA", "LEO", "RAFA"]);
        let (now, hears_now) = watch::channel(first);
        let (chat, hears_chat) = watch::channel(Chat::default());
        let hears = Hears {
            now: hears_now,
            chat: hears_chat,
        };
        let toasts = signing::toasts(&room.window);
        crate::emojis::connect(&room.window);
        let (desk, _later) = Desk::new(
            &room.window,
            room.work.handle(),
            &room.api,
            &room.core,
            hears,
            &room.inside,
            &toasts,
        );
        xove_design::typing_lights!(&room.window, xove_design::Strikes::new(7));
        let this = Self {
            room,
            desk,
            now,
            chat,
            _later,
        };
        this.chat.send_modify(|chat| {
            chat.is_in(Some(&"SOFA".into()));
        });
        this.comes();
        settle();
        this
    }

    pub(crate) fn window(&self) -> &AppWindow {
        &self.room.window
    }

    pub(crate) fn shown(&self) -> Shown<'_> {
        Shown::get(self.window())
    }

    /// What's new is drawn, and no time passes.
    fn comes(&self) {
        let now = self.now.borrow().clone();
        self.room.show_now(&now);
        self.desk.draw();
        mock_elapsed_time(Duration::ZERO);
    }

    fn changes(&self, then: impl FnOnce(&mut Chat)) {
        self.chat.send_modify(then);
        self.comes();
    }

    /// Someone wrote this.
    pub(crate) fn says(&self, code: &str, from: &str, text: &str) {
        self.hears([sent(code, from, text, json!({}))]);
    }

    pub(crate) fn hears(&self, all: impl IntoIterator<Item = News>) {
        self.changes(|chat| {
            for one in all {
                chat.hears(one);
            }
        });
    }

    pub(crate) fn reacts(&self, code: &str, all: &[(&str, &[&str])]) {
        let all: Vec<_> = all
            .iter()
            .map(|(emoji, people)| {
                let people: Vec<_> = people
                    .iter()
                    .map(|code| json!({ "code": code, "name": name(code) }))
                    .collect();
                json!({ "emoji": emoji, "people": people })
            })
            .collect();
        let now = json!({ "room": "SOFA", "message": code, "reactions": all });
        self.hears([News::Reacted(serde_json::from_value(now).unwrap())]);
    }

    pub(crate) fn types(&self, code: &str, on: bool) {
        let types = json!({ "room": "SOFA", "code": code, "name": name(code), "on": on });
        self.hears([News::Types(serde_json::from_value(types).unwrap())]);
    }

    /// Of those on the screen, the one with these words.
    fn row(&self, words: &str) -> ChatRow {
        let all = self.shown().get_rows();
        all.iter()
            .find(|row| row.text == words)
            .unwrap_or_else(|| panic!("{words}"))
    }

    fn number(&self, words: &str) -> SharedString {
        self.row(words).id
    }

    pub(crate) fn there(&self, words: &str) -> bool {
        self.room.says(words)
    }

    fn of(&self, words: &str) -> [f32; 4] {
        place(self.window(), words)
    }

    fn point(&self, [x, y]: [f32; 2]) {
        let position = LogicalPosition::new(x, y);
        let window = self.window().window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        settle();
    }

    fn point_at(&self, words: &str) {
        let [x, y, wide, tall] = self.of(words);
        self.point([x + wide / 2.0, y + tall / 2.0]);
    }

    fn clicks(&self, words: &str, button: PointerEventButton) {
        self.point_at(words);
        let [x, y, wide, tall] = self.of(words);
        let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
        let window = self.window().window();
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        settle();
    }

    fn keys(&self, text: impl Into<SharedString>) {
        let text = text.into();
        let window = self.window().window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        settle();
    }

    fn writes(&self, text: &str) {
        for c in text.chars() {
            self.keys(SharedString::from(c));
        }
    }

    /// The mouse's wheel, up.
    fn scrolls(&self, by: f32) {
        let [x, y, wide, tall] = self.of("Messages");
        let middle = [x + wide / 2.0, y + tall / 2.0];
        self.point(middle);
        self.window()
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(middle[0], middle[1]),
                delta_x: 0.0,
                delta_y: by,
            });
        settle();
    }

    fn opens(&self, open: bool) {
        self.shown().invoke_set_open(open);
        settle();
    }

    fn toast(&self) -> Option<String> {
        let cards = crate::Toasts::get(self.window()).get_cards();
        cards.iter().last().map(|card| card.text.into())
    }
}

pub(super) fn name(code: &str) -> String {
    let (first, rest) = code.split_at(1);
    first.to_owned() + &rest.to_lowercase()
}

#[test]
fn what_people_write_is_there_with_who_and_when() {
    let talk = Talked::new("BIA screen");
    for words in ["No messages yet", "Messages aren't saved.", "Message Sofá"] {
        assert!(talk.there(words), "{words}");
    }
    talk.says("B1", "BIA", "Who is in?");
    talk.says("B2", "BIA", "I am");
    talk.says("B3", "LEO", "me too");
    settle();
    assert!(!talk.there("No messages yet"));
    for words in ["Bia: Who is in?", "Bia: I am", "Leo: me too"] {
        assert!(talk.there(words), "{words}");
    }
    let more = |words: &str| talk.row(words).more;
    assert_eq!(
        [more("Who is in?"), more("I am"), more("me too")],
        [false, true, false]
    );
    let late = json!({ "at": "2027-01-01T10:01:00Z" });
    talk.hears([sent("B4", "LEO", "a minute later", late)]);
    let answer = json!({ "at": "2027-01-01T10:01:00Z", "answers": { "message": "B1", "code": "BIA", "name": "Bia", "text": "Who is in?" } });
    talk.hears([sent("B5", "LEO", "an answer", answer)]);
    assert_eq!([more("a minute later"), more("an answer")], [false, false]);
    // The same name has one colour, wherever it is.
    assert_eq!(talk.row("an answer").answers_ink, talk.row("Who is in?").ink);
    // Their place in the list is from the top, the newest at the foot.
    assert!(talk.of("Bia: I am")[1] > talk.of("Bia: Who is in?")[1]);
}

#[test]
fn a_few_emojis_alone_are_big_and_links_are_links() {
    let talk = Talked::new("");
    for (code, text) in [
        ("B1", "🔥🔥"),
        ("B2", "🔥 yes"),
        ("B3", "see https://xove.app, *now*"),
    ] {
        talk.says(code, "BIA", text);
    }
    let row = |words: &str| talk.row(words);
    assert!(row("🔥🔥").big && !row("🔥 yes").big);
    assert!(!row("🔥 yes").linked && row("see https://xove.app, *now*").linked);
    // One that stays as it is isn't drawn again.
    let one = row("see https://xove.app, *now*");
    assert!(same(&one, &one.clone()));
    assert_eq!(plain("a*b\n\n_c"), "a\\*b\\\n\u{a0}\\\n\\_c");
}

#[test]
fn hidden_it_counts_those_that_come_and_opening_it_reads_them() {
    let talk = Talked::new("BIA screen");
    talk.says("B1", "BIA", "one");
    assert_eq!(talk.shown().get_unread(), 0);
    press(talk.window(), "Hide the chat");
    settle();
    assert!(!talk.shown().get_open() && !talk.there("Bia: one"));
    assert!(talk.there("Show the chat"));
    talk.says("B2", "LEO", "two");
    settle();
    assert!(talk.there("Show the chat, 1 new message"));
    talk.says("B3", "LEO", "three");
    talk.says("B4", "HUGO", "mine, from another PC");
    settle();
    press(talk.window(), "Show the chat, 2 new messages");
    settle();
    assert!(talk.there("Leo: three") && talk.there("Hide the chat"));
    assert_eq!(talk.shown().get_unread(), 0);
}

#[test]
fn closed_to_the_tray_nothing_of_it_is_made_and_all_of_it_is_there_when_it_comes_back() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "one");
    let window = talk.window();
    let back = || {
        window.set_put_away(false);
        talk.shown().invoke_comes_back();
        settle();
    };
    window.set_put_away(true);
    talk.says("B2", "LEO", "two");
    talk.types("BIA", true);
    assert_eq!(talk.shown().get_rows().row_count(), 1);
    assert!(!talk.shown().get_is_typing());
    back();
    assert!(talk.there("Leo: two") && talk.there("Bia is typing"));
    assert!(!talk.row("two").arrives, "it came long ago");
    assert_eq!(talk.shown().get_unread(), 0, "it's in sight");
    talk.says("B3", "LEO", "three");
    assert!(talk.row("three").arrives);
    // With the chat hidden, those that came meanwhile are counted.
    talk.opens(false);
    window.set_put_away(true);
    talk.says("B4", "LEO", "four");
    talk.says("B5", "LEO", "five");
    back();
    assert!(talk.there("Show the chat, 2 new messages"));
    // Out of the room meanwhile, nothing of it stays.
    window.set_put_away(true);
    talk.changes(|chat| {
        chat.is_in(None);
    });
    back();
    assert_eq!(talk.shown().get_of(), "");
}

fn gives_its_room(many: bool) {
    let talk = Talked::new("BIA screen,LEO camera");
    if many {
        press(talk.window(), "Multiview");
        settle();
    }
    let streams = || {
        let all = ["Bia's screen", "Leo's camera", "Watch Leo's camera"].into_iter();
        all.filter(|one| talk.there(one))
            .map(|one| talk.of(one))
            .collect::<Vec<_>>()
    };
    let right = || {
        streams()
            .iter()
            .map(|one| one[0] + one[2])
            .fold(0.0_f32, f32::max)
    };
    let panel = talk.of("Hide the chat");
    let open = right();
    assert!(open < panel[0] && open > 800.0, "{open}");
    talk.opens(false);
    assert!(right() > open + 100.0, "{} {open}", right());
    let button = talk.of("Show the chat");
    for [x, y, wide, _] in streams() {
        assert!(y >= button[1] + button[3] || x + wide <= button[0]);
    }
}

#[test]
fn hidden_it_gives_its_room_to_one_stream_and_its_button_isnt_on_it() {
    gives_its_room(false);
}

#[test]
fn hidden_it_gives_its_room_to_many_and_its_button_is_on_none() {
    gives_its_room(true);
}

#[test]
fn reading_older_ones_nothing_moves_and_a_button_says_how_many_came() {
    let talk = Talked::new("");
    for at in 0..40 {
        talk.says(&format!("B{at}"), "BIA", &format!("line {at}"));
    }
    settle();
    talk.scrolls(300.0);
    assert!(!talk.shown().get_follows());
    let before = talk.of("Bia: line 20")[1];
    talk.says("C1", "LEO", "new");
    settle();
    assert!((talk.of("Bia: line 20")[1] - before).abs() < 0.5);
    assert!(talk.there("1 new message"));
    talk.says("C2", "LEO", "newer");
    settle();
    press(talk.window(), "2 new messages");
    settle();
    assert!(talk.shown().get_follows() && talk.shown().get_unread() == 0);
}

#[test]
fn of_many_only_the_last_are_drawn_and_more_come_near_the_top_without_a_jump() {
    let talk = Talked::new("");
    talk.hears((0..200).map(|at| sent(&format!("B{at}"), "BIA", &format!("line {at}"), json!({}))));
    settle();
    let shown = talk.shown();
    assert_eq!(shown.get_rows().row_count(), PAGE);
    assert!(shown.get_has_older());
    talk.scrolls(300.0);
    let seen = (0..200)
        .map(|at| format!("Bia: line {at}"))
        .filter(|one| talk.there(one))
        .collect::<Vec<_>>();
    let seen = &seen[seen.len() / 2];
    let before = talk.of(seen)[1];
    shown.invoke_older();
    settle();
    assert_eq!(shown.get_rows().row_count(), 2 * PAGE);
    let after = talk.of(seen)[1];
    assert!((after - before).abs() < 0.5, "{before} {after}");
    // Near the top they're asked for.
    talk.scrolls(2500.0);
    assert!(shown.get_rows().row_count() > 2 * PAGE);
}

#[test]
fn the_box_says_how_much_is_left_and_sends_only_what_can_be_sent() {
    let talk = Talked::new("");
    let shown = talk.shown();
    let send = || {
        let all = ElementHandle::find_by_accessible_label(talk.window(), "Send");
        all.last().unwrap().accessible_enabled()
    };
    assert_eq!(send(), Some(false));
    shown.set_writes(shown.get_writes() + 1);
    settle();
    talk.writes("oi");
    assert_eq!((shown.get_text().as_str(), send()), ("oi", Some(true)));
    assert!(!talk.there("498 left"), "only near the end");
    shown.set_text("a".repeat(460).into());
    shown.invoke_typed();
    settle();
    assert!(talk.there("40 left"));
    shown.set_text("a".repeat(503).into());
    shown.invoke_typed();
    settle();
    assert!(talk.there("-3 left"));
    assert_eq!(send(), Some(false));
}

#[test]
fn shift_and_enter_is_another_line_and_the_box_grows_to_its_most() {
    let talk = Talked::new("");
    let shown = talk.shown();
    shown.set_writes(1);
    settle();
    let tall = || talk.of("Message Sofá")[3];
    let one = tall();
    let window = talk.window().window();
    let shift: SharedString = Key::Shift.into();
    talk.writes("a");
    window.dispatch_event(WindowEvent::KeyPressed { text: shift.clone() });
    talk.keys(Key::Return);
    talk.keys(Key::Return);
    window.dispatch_event(WindowEvent::KeyReleased { text: shift });
    assert_eq!(shown.get_text(), "a\n\n");
    assert!(tall() > one + 20.0);
    shown.set_text("a\n".repeat(30).into());
    settle();
    assert!((tall() - 133.0).abs() < 1.0);
}

#[test]
fn the_keyboard_goes_from_the_box_to_the_button_that_shows_it_and_back() {
    let talk = Talked::new("");
    let shown = talk.shown();
    press(talk.window(), "Hide the chat");
    settle();
    talk.keys(Key::Return);
    assert!(shown.get_open(), "the button had it");
    talk.writes("oi");
    assert_eq!(shown.get_text(), "oi", "and the box has it");
}

#[test]
fn the_mouse_and_the_keyboard_bring_what_can_be_done_with_one() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "one");
    talk.says("B2", "LEO", "two");
    settle();
    let tools = || {
        let all = ElementHandle::find_by_accessible_label(talk.window(), "Reply");
        all.filter(|one| one.accessible_enabled() == Some(true)).count()
    };
    assert_eq!(tools(), 0);
    talk.point_at("Bia: one");
    assert_eq!(tools(), 1);
    press(talk.window(), "More");
    settle();
    assert!(talk.there("Copy text"));
    // While its menu is open, no other has them.
    talk.point_at("Leo: two");
    assert_eq!(talk.shown().get_held(), talk.number("one"));
    press(talk.window(), "Copy text");
    settle();
    assert!(!talk.there("Copy text"));
    assert_eq!(talk.toast().as_deref(), Some("Copied"));
    // Up from an empty box, and down again.
    talk.shown().set_writes(1);
    settle();
    talk.keys(Key::UpArrow);
    assert_eq!(talk.shown().get_keyed(), talk.number("two"));
    talk.keys(Key::UpArrow);
    assert_eq!(talk.shown().get_keyed(), talk.number("one"));
    talk.keys(Key::Return);
    assert!(talk.there("Copy text"));
    talk.keys(Key::Escape);
    talk.keys(Key::DownArrow);
    talk.keys(Key::DownArrow);
    assert_eq!(talk.shown().get_keyed(), "");
    talk.writes("x");
    assert_eq!(talk.shown().get_text(), "x");
}

#[test]
fn only_whoever_may_delete_one_has_the_row_for_it() {
    let talk = Talked::new("");
    for (code, from) in [("B1", "HUGO"), ("B2", "BIA"), ("B3", "LEO"), ("B4", "GONE")] {
        talk.says(code, from, from);
    }
    let may = || ["HUGO", "BIA", "LEO", "GONE"].map(|words| talk.row(words).may_delete);
    let im = |role: Role| {
        talk.now.send_modify(|now| now.rooms[0].role = role);
        talk.comes();
    };
    assert_eq!(may(), [true, false, false, false], "only mine");
    im(Role::Owner);
    assert_eq!(may(), [true; 4]);
    im(Role::Moderator);
    assert_eq!(may(), [true, false, false, false], "until it's known who is who");
    let member = |code: &str, role: &str| json!({ "code": code, "name": code, "picture": null, "role": role, "since": "2026-12-29T01:00:00Z" });
    let members = json!([
        member("HUGO", "MODERATOR"),
        member("BIA", "OWNER"),
        member("LEO", "MEMBER")
    ]);
    talk.desk.hears(Later::Members(
        "SOFA".into(),
        serde_json::from_value(members).unwrap(),
    ));
    talk.comes();
    assert_eq!(may(), [true, false, true, true]);
    settle();
    talk.clicks("Bia: BIA", PointerEventButton::Right);
    assert!(talk.there("Copy text") && !talk.there("Delete"));
    talk.keys(Key::Escape);
    talk.clicks("Leo: LEO", PointerEventButton::Right);
    press(talk.window(), "Delete");
    settle();
    assert!(talk.there("Delete this message?") && talk.there("It is removed from the chat for everyone."));
    press(talk.window(), "Cancel");
    settle();
    assert!(!talk.there("Delete this message?") && talk.there("Leo: LEO"));
}

#[test]
fn a_deleted_one_says_so_and_only_that() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "secret words");
    let answer =
        json!({ "answers": { "message": "B1", "code": "BIA", "name": "Bia", "text": "secret words" } });
    talk.hears([sent("B2", "LEO", "what?", answer)]);
    talk.reacts("B1", &[("🔥", &["LEO"])]);
    settle();
    assert!(talk.there("Answers Bia: secret words") && talk.there("🔥 1"));
    let gone = json!({ "room": "SOFA", "message": "B1" });
    talk.hears([News::Deleted(serde_json::from_value(gone).unwrap())]);
    settle();
    assert!(talk.there("Bia: Message deleted") && talk.there("Answers Bia: Message deleted"));
    assert!(!talk.there("🔥 1"));
    let row = talk.shown().get_rows().row_data(0).unwrap();
    assert!(!row.there && !row.may_delete && row.text.is_empty());
    talk.point_at("Bia: Message deleted");
    let tools = ElementHandle::find_by_accessible_label(talk.window(), "Reply");
    assert_eq!(
        tools.filter(|one| one.accessible_enabled() == Some(true)).count(),
        0
    );
}

#[test]
fn what_i_answer_is_over_the_box_until_its_sent_or_i_change_my_mind() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "one");
    talk.says("B2", "HUGO", "mine");
    settle();
    let shown = talk.shown();
    let line = || talk.of("Message Sofá")[1];
    let before = line();
    shown.invoke_answer(talk.number("one"));
    settle();
    assert_eq!(
        (
            shown.get_answering_name().as_str(),
            shown.get_answering_text().as_str()
        ),
        ("Bia", "one")
    );
    assert!((line() - before).abs() < 0.1, "the box stays where it is");
    talk.writes("x");
    assert_eq!(shown.get_text(), "x", "the box has the keyboard");
    talk.keys(Key::Escape);
    assert_eq!(shown.get_answering(), "");
    shown.invoke_answer(talk.number("mine"));
    settle();
    assert_eq!(shown.get_answering_name(), "yourself");
    press(talk.window(), "Cancel the reply");
    settle();
    assert_eq!(shown.get_answering(), "");
    shown.invoke_answer(talk.number("one"));
    let gone = json!({ "room": "SOFA", "message": "B1" });
    talk.hears([News::Deleted(serde_json::from_value(gone).unwrap())]);
    assert_eq!(shown.get_answering(), "", "it was deleted meanwhile");
}

#[test]
fn a_press_on_whats_answered_goes_to_it_also_to_one_that_wasnt_drawn() {
    let talk = Talked::new("");
    talk.hears((0..200).map(|at| sent(&format!("B{at}"), "BIA", &format!("line {at}"), json!({}))));
    let answer = json!({ "answers": { "message": "B20", "code": "BIA", "name": "Bia", "text": "line 20" } });
    talk.hears([sent("C1", "LEO", "that one", answer)]);
    settle();
    press(talk.window(), "Answers Bia: line 20");
    // What waits for its place is a turn of the window's loop.
    for _ in 0..4 {
        settle();
    }
    let list = talk.of("Messages");
    let there = talk.of("Bia: line 20");
    assert!(
        there[1] > list[1] && there[1] + there[3] < list[1] + list[3],
        "{there:?} {list:?}"
    );
}

pub(super) const MANY: [&str; 9] = ["🔥", "😂", "👍", "❤️", "👏", "😮", "🎉", "💀", "👀"];

#[test]
fn reactions_say_who_and_those_that_dont_fit_slide_by_four() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "one");
    talk.reacts("B1", &[("🔥", &["LEO", "HUGO"]), ("😂", &["RAFA"])]);
    settle();
    let fire = || {
        let all = ElementQuery::from_root(talk.window())
            .match_accessible_role(AccessibleRole::Button)
            .match_accessible_label("🔥 2")
            .find_all();
        all.into_iter().next().unwrap()
    };
    assert_eq!(fire().accessible_description().unwrap(), "You, Leo");
    assert_eq!(fire().accessible_checked(), Some(true));
    assert!(!talk.there("More reactions"));
    let all: Vec<(&str, &[&str])> = MANY.iter().map(|one| (*one, &["LEO"][..])).collect();
    talk.reacts("B1", &all);
    settle();
    let list = talk.of("Messages");
    let seen = || {
        let arrow = ["More reactions", "First reactions"]
            .into_iter()
            .find(|one| talk.there(one))
            .unwrap();
        let end = talk.of(arrow)[0];
        let mut all: Vec<(i32, &str)> = Vec::new();
        for one in MANY {
            for at in ElementHandle::find_by_accessible_label(talk.window(), &format!("{one} 1")) {
                let x = at.absolute_position().x;
                if at.accessible_enabled() == Some(true) && x > list[0] && x + at.size().width < end {
                    all.push((x as i32, one));
                }
            }
        }
        all.sort_unstable();
        (arrow, all.into_iter().map(|one| one.1).collect::<Vec<_>>())
    };
    assert_eq!(seen(), ("More reactions", MANY[..4].to_vec()));
    press(talk.window(), "More reactions");
    settle();
    assert_eq!(seen(), ("More reactions", MANY[4..8].to_vec()));
    press(talk.window(), "More reactions");
    settle();
    assert_eq!(
        seen(),
        ("First reactions", MANY[5..].to_vec()),
        "the last ones are four too"
    );
    press(talk.window(), "First reactions");
    settle();
    assert_eq!(seen().1, MANY[..4]);
}

#[test]
fn one_that_wasnt_sent_says_why_and_when_it_may_go_again() {
    let talk = Talked::new("");
    talk.says("B1", "HUGO", "one");
    let fails = |why: &str, seconds: Option<u64>| {
        talk.changes(|chat| {
            chat.messages[0].sending = Sending::Failed {
                why: why.into(),
                again: seconds.map(|seconds| tokio::time::Instant::now() + Duration::from_secs(seconds)),
            };
        });
        settle();
    };
    let retry = |words: &str| {
        let one = ElementHandle::find_by_accessible_label(talk.window(), words).next();
        one.and_then(|one| one.accessible_enabled())
    };
    fails("Xovê is not connected.", None);
    assert_eq!(talk.row("one").failed, "Not sent: Xovê is not connected.");
    assert_eq!(retry("Retry"), Some(true));
    fails("Too many messages.", Some(5));
    assert_eq!(retry("Retry in 5"), Some(false));
    assert!(talk.there("Delete"));
}

#[test]
fn an_emoji_goes_where_the_caret_is_and_the_last_ones_used_are_first() {
    let talk = Talked::new("");
    let shown = talk.shown();
    shown.set_text("GG wp".into());
    assert_eq!(shown.invoke_put(2, 2, "🔥".into()), 6);
    assert_eq!(shown.get_text(), "GG🔥 wp");
    assert_eq!(put("GG🔥 wp", 2, 6, ""), ("GG wp".into(), 2));
    shown.set_text("GG wp".into());
    assert_eq!(put("🔥", 2, 2, "x"), ("x🔥".into(), 1), "never inside one");
    shown.set_writes(1);
    settle();
    press(talk.window(), "Emojis");
    settle();
    assert!(talk.there("Search"));
    assert_eq!(
        EmojiPicker::get(talk.window())
            .get_emojis()
            .row_data(0)
            .unwrap()
            .emoji,
        "🔥"
    );
    talk.writes("trophy");
    assert_eq!(EmojiPicker::get(talk.window()).get_emojis().row_count(), 1);
    talk.keys(Key::Return);
    assert!(!talk.there("Search"));
    assert_eq!(shown.get_text(), "GG wp🏆", "where the caret was");
    talk.writes("!");
    assert_eq!(shown.get_text(), "GG wp🏆!", "the box has the keyboard again");
    press(talk.window(), "Emojis");
    settle();
    talk.writes("zzzz");
    assert!(talk.there("Nothing found"));
    talk.keys(Key::Escape);
    assert!(!talk.there("Search"));
}

/// The three strips of light, and the words beside them.
fn strips(talk: &Talked) -> ([f32; 3], f32) {
    let all = ElementQuery::from_root(talk.window())
        .match_inherits("Strip")
        .find_all();
    let x: Vec<f32> = all.iter().map(|one| one.absolute_position().x).collect();
    let line = ElementQuery::from_root(talk.window())
        .match_inherits("Typing")
        .find_first()
        .unwrap();
    let words = line
        .query_descendants()
        .match_inherits("HorizontalLayout")
        .find_first();
    (
        x.try_into().unwrap(),
        words.map_or(f32::NAN, |words| words.absolute_position().x),
    )
}

#[test]
fn who_is_typing_is_said_and_nothing_moves_for_it() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "one");
    settle();
    let places = || (talk.of("Message Sofá"), talk.of("Messages"), talk.of("Bia: one"));
    let before = places();
    talk.types("HUGO", true);
    settle();
    assert!(!talk.shown().get_is_typing(), "never me");
    let mut at = Vec::new();
    for (code, says) in [
        ("BIA", "Bia is typing"),
        ("LEO", "Bia and Leo are typing"),
        ("RAFA", "3 people are typing"),
    ] {
        talk.types(code, true);
        settle();
        assert!(talk.there(says), "{says}");
        assert_eq!(places(), before);
        at.push(strips(&talk).0);
    }
    assert!(at.windows(2).all(|pair| pair[0] == pair[1]), "{at:?}");
    talk.types("RAFA", false);
    talk.says("B2", "LEO", "two");
    settle();
    assert!(talk.there("Bia is typing"), "whoever wrote isn't writing");
    talk.types("BIA", false);
    settle();
    assert!(!talk.there("Bia is typing"));
}

#[test]
fn its_lights_are_struck_by_chance_and_only_while_they_can_be_seen() {
    let talk = Talked::new("");
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(talk.window()).set_still(false);
    let strikes = Rc::new(Cell::new(0));
    let (lights, counted) = (TypingLights::get(talk.window()), strikes.clone());
    lights.on_first(|_| 50);
    lights.on_strike(move |_| {
        counted.set(counted.get() + 1);
        Strike {
            top: 1.0,
            fades: 340,
            next: 200,
        }
    });
    let in_a_second = || {
        strikes.set(0);
        for _ in 0..50 {
            mock_elapsed_time(Duration::from_millis(20));
        }
        strikes.get()
    };
    assert_eq!(in_a_second(), 0, "nobody is typing");
    talk.types("BIA", true);
    assert!(in_a_second() > 9);
    talk.shown().set_seen(false);
    mock_elapsed_time(Duration::from_millis(20));
    assert_eq!(in_a_second(), 0, "the window is out of sight");
    talk.shown().set_seen(true);
    assert!(in_a_second() > 9);
    talk.shown().invoke_set_open(false);
    mock_elapsed_time(Duration::from_millis(20));
    assert_eq!(in_a_second(), 0, "the chat is hidden");
    talk.shown().invoke_set_open(true);
    mock_elapsed_time(Duration::from_millis(20));
    crate::Scene::get(talk.window()).set_still(true);
    mock_elapsed_time(Duration::from_millis(20));
    assert_eq!(in_a_second(), 0, "Windows shows no animations");
    crate::Scene::get(talk.window()).set_still(false);
    assert!(in_a_second() > 9);
    talk.types("BIA", false);
    mock_elapsed_time(Duration::from_millis(20));
    assert_eq!(in_a_second(), 0, "they stopped");
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn another_room_has_none_of_it() {
    let talk = Talked::new("");
    talk.says("B1", "BIA", "one");
    talk.shown().set_text("half a mess".into());
    talk.changes(|chat| {
        chat.is_in(Some(&"GAMES".into()));
    });
    settle();
    assert!(
        !talk.there("Bia: one") && !talk.there("Hide the chat"),
        "its page isn't open"
    );
    assert_eq!(
        (
            talk.shown().get_text().as_str(),
            talk.shown().get_rows().row_count()
        ),
        ("", 0)
    );
    talk.changes(|chat| {
        chat.is_in(None);
    });
    assert_eq!(talk.shown().get_of(), "");
}

/// Run by `made_up`, with the window alive: from the box to the API, and from what it says to the page.
pub fn all_of_it_goes_to_the_api_and_back() {
    let old = Arc::new(Mutex::new(false));
    let is_old = old.clone();
    let person = |code: &str| json!({ "code": code, "name": name(code), "picture": null, "since": "2027-01-01T09:00:00Z" });
    let room = json!({ "code": "S0FA0000", "name": "Sofá", "picture": null, "role": "OWNER" });
    let snapshot = json!({
        "me": { "code": "HVG0", "name": "Hugo", "picture": null, "status": "MEMBER" }, "rooms": [room],
        "inside": {
            "room": "S0FA0000", "seat": { "status": "in" },
            "view": { "streams": [], "free": 6, "watching": [], "here": [person("HVG0"), person("B1A")] },
        },
    });
    let hers = json!({ "room": "S0FA0000", "message": "B1", "code": "B1A", "name": "Bia", "picture": null, "text": "who is in?", "at": "2027-01-01T10:00:00Z" });
    let first = format!("event: snapshot\ndata: {snapshot}\n\n");
    let said = format!("{first}event: message.sent\ndata: {hers}\n\n");
    // Cut once: hers comes when I'm in the room.
    let connections = Arc::new(AtomicU32::new(0));
    let (api, told) = made_up::api(move |what| match what {
        "GET /api/me" => Answer::ok(r#"{"code":"HVG0","name":"Hugo","status":"MEMBER"}"#),
        _ if what.starts_with("GET /api/events?") && connections.fetch_add(1, SeqCst) == 0 => {
            Answer::ok(first.clone())
        }
        _ if what.starts_with("GET /api/events?") => Answer::ok(said.clone() + made_up::STAYS),
        _ if what.ends_with("/enter") => Answer::ok(r#"{"status":"in"}"#),
        _ if what.contains("/reactions") && *is_old.lock().unwrap() => Answer::no(405),
        _ if what.contains("/reactions") || what.contains("/typing") || what.starts_with("DELETE") => {
            Answer::no(204)
        }
        _ if what.ends_with("/messages") => Answer::ok(r#"{"message":"B2","at":"2027-01-01T10:00:05Z"}"#),
        _ => Answer::no(404),
    });
    let work = tokio::runtime::Runtime::new().unwrap();
    let (core, following) = xove_core::live::start(api.clone());
    work.spawn(following);
    let window = AppWindow::new().unwrap();
    let toasts = signing::toasts(&window);
    let screen = crate::streams::Screen::new(&Default::default());
    let (wants, _wanted) = watch::channel(Default::default());
    let inside = crate::room::connect(&window, work.handle(), &api, &core, &screen, wants);
    crate::rooms::connect(&window, work.handle(), &api, &core, &inside, Default::default());
    connect(
        &window,
        work.handle(),
        &api,
        &core,
        Hears::of(&core),
        &inside,
        &toasts,
    );
    window.set_showing(crate::Showing::App);
    window.set_open("S0FA0000".into());
    window.show().unwrap();
    core.enter("S0FA0000".into());
    made_up::run(async move {
        let _kept = (work, inside);
        let shown = || Shown::get(&window);
        let rows = || shown().get_rows();
        let asked = |what: &str| {
            let all = told.lock().unwrap();
            let mut all = all.iter().filter(|one| one.what.contains(what));
            all.next_back().map(|one| one.body.clone())
        };
        until("hers is there", || rows().row_count() == 1).await;
        shown().set_text("me".into());
        shown().invoke_typed();
        until("it's told that I'm typing", || {
            asked("/typing").is_some_and(|it| it.contains("true"))
        })
        .await;
        shown().invoke_answer(rows().row_data(0).unwrap().id);
        shown().invoke_send();
        assert_eq!(
            (shown().get_text().as_str(), shown().get_answering().as_str()),
            ("", "")
        );
        until("mine was sent", || {
            rows().row_data(1).is_some_and(|mine| !mine.going && mine.there)
        })
        .await;
        let body = asked("/messages").unwrap();
        assert!(body.contains(r#""text":"me""#) && body.contains(r#""answers":"B1""#));
        // Mine shows at once, and the API hears it.
        shown().invoke_react(rows().row_data(0).unwrap().id, "🔥".into());
        let reactions = |row: usize| rows().row_data(row).unwrap().reactions;
        until("my reaction", || reactions(0).row_count() == 1).await;
        assert!(reactions(0).row_data(0).unwrap().mine);
        until("it's told", || asked("/B1/reactions").is_some()).await;
        assert!(asked("/B1/reactions").unwrap().contains(r#""on":true"#));
        // An API without them: what I see goes back to what is, and I'm told.
        *old.lock().unwrap() = true;
        shown().invoke_react(rows().row_data(1).unwrap().id, "👍".into());
        until("why not", || {
            crate::Toasts::get(&window).get_cards().row_count() == 1
        })
        .await;
        assert_eq!(reactions(1).row_count(), 0);
        shown().invoke_delete(rows().row_data(1).unwrap().id);
        until("it's gone", || rows().row_data(1).unwrap().deleted).await;
        assert!(asked("/messages/B2").is_some());
        assert_eq!(shown().get_deleted(), 1);
    });
}
