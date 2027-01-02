//! What people in a room write to each other. It's only ever in memory: of the room I'm in, since I went into it.
//!
//! It's apart from [`crate::now::Now`], so a message redraws nothing but the chat. No words of a message are ever in an
//! error, a log or what a crash writes down: [`Words`] doesn't print them.
use crate::{
    api::{self, Problem},
    live::Server,
    now::Me,
    room::Code,
    typing::LASTS,
};
use jiff::Timestamp;
use serde::Deserialize;
use std::{collections::VecDeque, fmt};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::Instant,
};

/// The oldest go first.
const MOST_KEPT: usize = 500;

pub const NOT_IN_IT: &str = "You aren't in this room.";
const TOO_FAST: &str = "Too many messages. Try again in a moment.";
const REACTS_FAST: &str = "Too many reactions. Try again in a moment.";
const DELETES_FAST: &str = "Too many at once. Try again in a moment.";
/// An API from before reactions, or a message it no longer remembers.
pub(crate) const NO_REACTIONS: &str = "This message can't get reactions any more.";
pub(crate) const NO_DELETING: &str = "This message can't be deleted any more.";
pub(crate) const WENT: &str = "This message is gone.";
/// How much of a message is quoted, as the API does.
const QUOTED: usize = 200;
const NO_ANSWER: &str = "Xovê didn't answer. Try again.";
const SIGNED_OUT: &str = "You're signed out.";

/// What someone wrote. It isn't printable.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Words(String);

impl Words {
    pub(crate) fn new(text: String) -> Self {
        Self(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Words(..)")
    }
}

/// A message, as the API's event brings it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Heard {
    pub room: Code,
    /// The message's own code.
    pub message: String,
    /// Who wrote it.
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    pub text: Words,
    pub at: Timestamp,
    /// Only with mine, when the app that sent it gave one.
    #[serde(default)]
    pub mark: Option<String>,
    /// What it answers, when it does. None from an API that doesn't know of answers.
    #[serde(default)]
    pub answers: Option<Quoted>,
}

/// The message that one answers, as the API quotes it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Quoted {
    /// Its own code.
    pub message: String,
    /// Who wrote it.
    pub code: Code,
    pub name: String,
    /// How it begins, on one line.
    pub text: Words,
    /// It was deleted since: its words are no longer here.
    #[serde(skip)]
    pub gone: bool,
}

/// Everything a message got so far.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Reacted {
    pub room: Code,
    pub message: String,
    pub reactions: Vec<Reaction>,
}

/// One emoji, and whose it is, in the order they came.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub people: Vec<Who>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Who {
    pub code: Code,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Deleted {
    pub room: Code,
    pub message: String,
}

/// Someone in the room writes, or stopped. Never what.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Types {
    pub room: Code,
    #[serde(flatten)]
    pub who: Who,
    pub on: bool,
}

/// What the API's events say of the chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Sent(Box<Heard>),
    Reacted(Reacted),
    Deleted(Deleted),
    Types(Types),
}

/// The API's yes to a message: its code, and when.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Receipt {
    pub message: String,
    pub at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sending {
    /// On its way, or waiting for the one before it.
    Going,
    Sent,
    /// It can be sent again.
    Failed {
        /// Safe to show.
        why: String,
        /// Before this the API says no again. None when it didn't say.
        again: Option<Instant>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// This app's own. It stays the same once it's sent.
    pub number: u64,
    pub from: Code,
    pub name: String,
    pub picture: Option<String>,
    pub text: Words,
    /// None until it's sent.
    pub at: Option<Timestamp>,
    pub sending: Sending,
    pub answers: Option<Quoted>,
    /// It was deleted for everyone: its place stays, and its words are gone.
    pub deleted: bool,
    /// As the API last said.
    reactions: Vec<Reaction>,
    /// Mine that are on their way: the emoji, and whether it's added.
    asked: Vec<(String, bool)>,
    /// The API's, once it's sent.
    code: Option<String>,
    /// The word it's sent with, also when it's sent again: to the API it's the same message. None for what wasn't written
    /// here.
    mark: Option<String>,
}

/// The chat of the room I'm in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chat {
    pub room: Option<Code>,
    /// The last ones, as they came. What was said while the connection was cut isn't here.
    pub messages: VecDeque<Message>,
    /// Who is writing, in the order they began, and until when if they don't say so again.
    typing: Vec<(Who, Instant)>,
    /// The last message's number, of all there were.
    last: u64,
}

/// Each says whether something is different.
impl Chat {
    /// Another room, or none, begins with nothing.
    pub fn is_in(&mut self, room: Option<&Code>) -> bool {
        if self.room.as_ref() == room {
            return false;
        }
        self.room = room.cloned();
        self.messages.clear();
        self.typing.clear();
        true
    }

    /// Who is writing now, in the order they began.
    pub fn typing(&self) -> impl Iterator<Item = &Who> {
        self.typing.iter().map(|(who, _)| who)
    }

    /// When the first of them is over, with no word of it.
    pub(crate) fn typing_until(&self) -> Option<Instant> {
        self.typing.iter().map(|(_, until)| *until).min()
    }

    pub(crate) fn typing_is_over(&mut self, now: Instant) -> bool {
        let before = self.typing.len();
        self.typing.retain(|(_, until)| *until > now);
        self.typing.len() != before
    }

    /// They wrote it, stopped, or left.
    pub(crate) fn stopped_typing(&mut self, person: &Code) -> bool {
        let before = self.typing.len();
        self.typing.retain(|(who, _)| who.code != *person);
        self.typing.len() != before
    }

    fn types(&mut self, types: Types, now: Instant) -> bool {
        if !types.on {
            return self.stopped_typing(&types.who.code);
        }
        let until = now + LASTS;
        match self.typing.iter_mut().find(|(who, _)| who.code == types.who.code) {
            // Nobody has to look again for that.
            Some(one) => {
                one.1 = until;
                false
            }
            None => {
                self.typing.push((types.who, until));
                true
            }
        }
    }

    /// I wrote this, and it may answer the one with that number. It shows at once, and has to be sent.
    pub(crate) fn write(
        &mut self,
        me: &Me,
        room: &Code,
        text: Words,
        answers: Option<u64>,
        mark: String,
    ) -> bool {
        if self.room.as_ref() != Some(room) {
            return false;
        }
        let answers = answers
            .and_then(|number| self.messages.iter().find(|one| one.number == number))
            .and_then(Message::quoted);
        self.put(Message {
            number: 0,
            from: me.code.clone(),
            name: me.name.clone(),
            picture: me.picture.clone(),
            text,
            at: None,
            sending: Sending::Going,
            answers,
            deleted: false,
            reactions: Vec::new(),
            asked: Vec::new(),
            code: None,
            mark: Some(mark),
        });
        true
    }

    /// One that failed goes again, as the last one. Gives its mark.
    pub(crate) fn again(&mut self, number: u64) -> Option<String> {
        let failed = |one: &Message| one.number == number && matches!(one.sending, Sending::Failed { .. });
        let at = self.messages.iter().position(failed)?;
        let mut one = self.messages.remove(at)?;
        one.sending = Sending::Going;
        let mark = one.mark.clone();
        self.messages.push_back(one);
        mark
    }

    /// One of mine that wasn't sent is no longer wanted.
    pub(crate) fn drop_failed(&mut self, number: u64) -> bool {
        let before = self.messages.len();
        self.messages
            .retain(|one| one.number != number || !matches!(one.sending, Sending::Failed { .. }));
        self.messages.len() != before
    }

    pub fn hears(&mut self, news: News) -> bool {
        match news {
            News::Sent(heard) => self.heard(*heard),
            News::Reacted(now) => {
                self.room.as_ref() == Some(&now.room)
                    && self
                        .with_code(&now.message)
                        .is_some_and(|one| one.has_now(now.reactions))
            }
            News::Types(types) => {
                self.room.as_ref() == Some(&types.room) && self.types(types, Instant::now())
            }
            News::Deleted(gone) => self.room.as_ref() == Some(&gone.room) && self.deleted(&gone.message),
        }
    }

    fn with_code(&mut self, code: &str) -> Option<&mut Message> {
        self.messages
            .iter_mut()
            .find(|one| one.code.as_deref() == Some(code))
    }

    /// Its words leave this PC's memory too, and every quote of them.
    fn deleted(&mut self, code: &str) -> bool {
        let mut new = false;
        for one in &mut self.messages {
            if one.code.as_deref() == Some(code) && !one.deleted {
                (one.deleted, one.text, one.answers) = (true, Words::new(String::new()), None);
                one.reactions.clear();
                one.asked.clear();
                new = true;
            }
            if let Some(quoted) = one
                .answers
                .as_mut()
                .filter(|quoted| quoted.message == code && !quoted.gone)
            {
                (quoted.gone, quoted.text) = (true, Words::new(String::new()));
                new = true;
            }
        }
        new
    }

    /// I react, or take mine back. It shows at once. What to tell the API, for a message it knows.
    pub(crate) fn react(&mut self, number: u64, emoji: &str, on: bool) -> Option<Touch> {
        let room = self.room.clone()?;
        let one = self.messages.iter_mut().find(|one| one.number == number)?;
        let message = one.code.clone().filter(|_| !one.deleted)?;
        one.asked.retain(|(asked, _)| !same_emoji(asked, emoji));
        one.asked.push((emoji.to_owned(), on));
        Some(Touch {
            room,
            message,
            what: Does::React(emoji.to_owned(), on),
        })
    }

    /// What to tell the API for a message of this number to be deleted. It stays until the API says yes.
    pub(crate) fn delete(&self, number: u64) -> Option<Touch> {
        let one = self.messages.iter().find(|one| one.number == number)?;
        Some(Touch {
            room: self.room.clone()?,
            message: one.code.clone().filter(|_| !one.deleted)?,
            what: Does::Delete,
        })
    }

    /// The API's answer to one of those. A no leaves everything as it was.
    fn touched(&mut self, me: &Who, touch: &Touch, yes: bool) -> bool {
        if self.room.as_ref() != Some(&touch.room) {
            return false;
        }
        let Does::React(emoji, on) = &touch.what else {
            return yes && self.deleted(&touch.message);
        };
        let Some(one) = self.with_code(&touch.message) else {
            return false;
        };
        let asked = (emoji.clone(), *on);
        // A newer press of the same one counts.
        let Some(at) = one.asked.iter().position(|one| *one == asked) else {
            return false;
        };
        one.asked.remove(at);
        if yes {
            // Its event may come later, and it would be gone until then.
            put(&mut one.reactions, me, emoji, *on);
        }
        true
    }

    pub(crate) fn heard(&mut self, heard: Heard) -> bool {
        if self.room.as_ref() != Some(&heard.room) {
            return false;
        }
        let same = |one: &&mut Message| {
            one.code.as_ref() == Some(&heard.message) || (one.mark.is_some() && one.mark == heard.mark)
        };
        if let Some(one) = self.messages.iter_mut().find(same) {
            // Also one that failed: it got there, and only the answer was lost.
            return one.is_sent(heard.message, heard.at);
        }
        self.stopped_typing(&heard.code);
        self.put(Message {
            number: 0,
            from: heard.code,
            name: heard.name,
            picture: heard.picture,
            text: heard.text,
            at: Some(heard.at),
            sending: Sending::Sent,
            answers: heard.answers.map(|quoted| self.still_there(quoted)),
            deleted: false,
            reactions: Vec::new(),
            asked: Vec::new(),
            code: Some(heard.message),
            mark: None,
        });
        true
    }

    /// What the API said to the one with this mark. Its event may have come first, and then there's nothing to add.
    fn answered(&mut self, mark: &str, answer: Result<Receipt, Problem>, now: Instant) -> bool {
        let Some(one) = self.going(mark) else { return false };
        let (why, again) = match answer {
            Ok(Receipt { message, at }) => return one.is_sent(message, at),
            Err(Problem::TooMany(wait)) => (TOO_FAST.into(), wait.map(|wait| now + wait)),
            Err(Problem::Refused(why)) => (why, None),
            Err(Problem::Banned(_)) => (api::BANNED.into(), None),
            Err(Problem::NotReached) => (NO_ANSWER.into(), None),
            Err(Problem::SignedOut) => (SIGNED_OUT.into(), None),
        };
        one.sending = Sending::Failed { why, again };
        true
    }

    fn going(&mut self, mark: &str) -> Option<&mut Message> {
        let going = |one: &&mut Message| one.mark.as_deref() == Some(mark) && one.sending == Sending::Going;
        self.messages.iter_mut().find(going)
    }

    /// Where the one with this mark goes, and what it says. None once I left: then it isn't sent any more.
    fn to_send(&self, mark: &str) -> Option<(Code, Words, Option<String>)> {
        let going = |one: &&Message| one.mark.as_deref() == Some(mark) && one.sending == Sending::Going;
        let one = self.messages.iter().find(going)?;
        let answers = one.answers.as_ref().map(|quoted| quoted.message.clone());
        Some((self.room.clone()?, one.text.clone(), answers))
    }

    /// A quote can come after the news that what it quotes was deleted.
    fn still_there(&self, quoted: Quoted) -> Quoted {
        let gone = |one: &Message| one.deleted && one.code.as_ref() == Some(&quoted.message);
        if self.messages.iter().any(gone) {
            Quoted {
                text: Words::new(String::new()),
                gone: true,
                ..quoted
            }
        } else {
            quoted
        }
    }

    fn put(&mut self, mut one: Message) {
        self.last += 1;
        one.number = self.last;
        self.messages.push_back(one);
        if self.messages.len() > MOST_KEPT {
            // What hasn't been sent yet would never be.
            let going = |one: &Message| one.sending == Sending::Going;
            let oldest = self.messages.iter().position(|one| !going(one));
            self.messages.remove(oldest.unwrap_or_default());
        }
    }
}

/// The same one, also when only one of them says that it's drawn in colour: the API always says it, whatever it was sent.
pub fn same_emoji(one: &str, other: &str) -> bool {
    let plain = |sign: &char| *sign != '\u{fe0f}';
    one.chars().filter(plain).eq(other.chars().filter(plain))
}

/// Adds someone to an emoji, or takes them away. One that nobody has any more goes.
fn put(reactions: &mut Vec<Reaction>, who: &Who, emoji: &str, on: bool) {
    let at = reactions.iter().position(|one| same_emoji(&one.emoji, emoji));
    let at = at.unwrap_or_else(|| {
        reactions.push(Reaction {
            emoji: emoji.to_owned(),
            people: Vec::new(),
        });
        reactions.len() - 1
    });
    let people = &mut reactions[at].people;
    if !on {
        people.retain(|one| one.code != who.code);
    } else if people.iter().all(|one| one.code != who.code) {
        people.push(who.clone());
    }
    if reactions[at].people.is_empty() {
        reactions.remove(at);
    }
}

/// Something done to a message that's there: on its way to the API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Touch {
    room: Code,
    /// Its own code.
    message: String,
    what: Does,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Does {
    /// Adds this emoji of mine, or takes it back.
    React(String, bool),
    Delete,
}

/// Who did it, what, and where the answer goes.
pub(crate) type Touching = (Who, Touch, oneshot::Sender<Result<(), String>>);

impl Message {
    /// When it was sent, such as "09:05", on a clock that's so many seconds ahead of UTC. One on its way is from now.
    pub fn clock(&self, ahead: i64) -> String {
        let at = self.at.unwrap_or_else(Timestamp::now).as_second() + ahead;
        let minutes = at.div_euclid(60).rem_euclid(24 * 60);
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }

    /// What everyone gave it, with mine as I last pressed it.
    pub fn reactions(&self, me: &Who) -> Vec<Reaction> {
        let mut all = self.reactions.clone();
        for (emoji, on) in &self.asked {
            put(&mut all, me, emoji, *on);
        }
        all
    }

    /// The API has it, and it wasn't deleted: it can be answered, and get reactions.
    pub fn is_there(&self) -> bool {
        self.code.is_some() && !self.deleted
    }

    /// It's the one that's quoted.
    pub fn is_of(&self, quoted: &Quoted) -> bool {
        self.code.as_ref() == Some(&quoted.message)
    }

    fn quoted(&self) -> Option<Quoted> {
        // What the API would say, until it does.
        let text: String = self.text.0.replace('\n', " ").chars().take(QUOTED).collect();
        Some(Quoted {
            message: self.code.clone().filter(|_| !self.deleted)?,
            code: self.from.clone(),
            name: self.name.clone(),
            text: Words::new(text),
            gone: false,
        })
    }

    fn has_now(&mut self, reactions: Vec<Reaction>) -> bool {
        let new = !self.deleted && self.reactions != reactions;
        if new {
            self.reactions = reactions;
        }
        new
    }

    fn is_sent(&mut self, code: String, at: Timestamp) -> bool {
        let new = self.sending != Sending::Sent;
        if new {
            (self.code, self.at, self.sending) = (Some(code), Some(at), Sending::Sent);
        }
        new
    }
}

/// Sends what I wrote, one at a time, so that it arrives in the order it was written. It's beside the following, which
/// never waits for it. `ended` hears that the API no longer takes the session.
pub(crate) async fn send_each<S: Server>(
    server: S,
    chat: watch::Sender<Chat>,
    mut marks: mpsc::UnboundedReceiver<String>,
    ended: impl Fn(),
) {
    while let Some(mark) = marks.recv().await {
        let to_send = chat.borrow().to_send(&mark);
        let Some((room, text, answers)) = to_send else {
            continue;
        };
        let session = server.session();
        let answer = server.say(&room, &text, &mark, answers.as_deref()).await;
        // A no to the one before says nothing about who signed in since.
        if answer == Err(Problem::SignedOut) && server.session() == session {
            ended();
        }
        chat.send_if_modified(|chat| chat.answered(&mark, answer, Instant::now()));
    }
}

/// Tells the API what I did to messages that are there, in order. Beside what's written, which can take longer.
pub(crate) async fn touch_each<S: Server>(
    server: S,
    chat: watch::Sender<Chat>,
    mut touches: mpsc::UnboundedReceiver<Touching>,
    ended: impl Fn(),
) {
    while let Some((me, touch, tell)) = touches.recv().await {
        let session = server.session();
        let Touch { room, message, what } = &touch;
        let answer = match what {
            Does::React(emoji, on) => server.react(room, message, emoji, *on).await,
            Does::Delete => server.delete_message(room, message).await,
        };
        if answer == Err(Problem::SignedOut) && server.session() == session {
            ended();
        }
        chat.send_if_modified(|chat| chat.touched(&me, &touch, answer.is_ok()));
        let _ = tell.send(answer.map_err(|problem| match (problem, what) {
            (Problem::TooMany(_), Does::React(..)) => REACTS_FAST.into(),
            (Problem::TooMany(_), Does::Delete) => DELETES_FAST.into(),
            (Problem::Refused(why), _) => why,
            (Problem::Banned(_), _) => api::BANNED.into(),
            (Problem::NotReached, _) => NO_ANSWER.into(),
            (Problem::SignedOut, _) => SIGNED_OUT.into(),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MARK: &str = "mark-of-mine";

    fn me() -> Me {
        serde_json::from_str(r#"{"code":"ANA","name":"Ana","picture":null,"status":"MEMBER"}"#).unwrap()
    }

    #[test]
    fn the_same_emoji_written_shorter_is_one_reaction() {
        let mut chat = sofa();
        assert!(chat.heard(heard("M1", None)));
        let (number, mine) = (
            chat.messages[0].number,
            Who {
                code: "ANA".into(),
                name: "Ana".into(),
            },
        );
        let has = |chat: &Chat| {
            let all = chat.messages[0].reactions(&mine).into_iter();
            all.map(|one| (one.emoji, one.people.len())).collect::<Vec<_>>()
        };
        let touch = chat.react(number, "❤", true).unwrap();
        // The API gives it whole, before its answer.
        let whole = vec![Reaction {
            emoji: "❤️".into(),
            people: vec![mine.clone()],
        }];
        let now = || {
            News::Reacted(Reacted {
                room: "SOFA".into(),
                message: "M1".into(),
                reactions: whole.clone(),
            })
        };
        assert!(chat.hears(now()));
        assert_eq!(has(&chat), [("❤️".to_owned(), 1)]);
        chat.touched(&mine, &touch, true);
        assert_eq!(has(&chat), [("❤️".to_owned(), 1)]);
        // And taken back by either.
        let touch = chat.react(number, "❤", false).unwrap();
        assert_eq!(has(&chat), []);
        chat.touched(&mine, &touch, true);
        assert_eq!(has(&chat), []);
        // One for a message that never came here is nothing.
        let other = Reacted {
            room: "SOFA".into(),
            message: "M9".into(),
            reactions: whole.clone(),
        };
        assert!(!chat.hears(News::Reacted(other)));
    }

    fn sofa() -> Chat {
        let mut chat = Chat::default();
        assert!(chat.is_in(Some(&"SOFA".into())));
        chat
    }

    fn at() -> Timestamp {
        "2027-01-01T10:00:00Z".parse().unwrap()
    }

    fn heard(message: &str, mark: Option<&str>) -> Heard {
        Heard {
            room: "SOFA".into(),
            message: message.into(),
            code: if mark.is_some() { "ANA" } else { "BIA" }.into(),
            name: "Someone".into(),
            picture: None,
            text: Words::new(format!("the words of {message}")),
            at: at(),
            mark: mark.map(Into::into),
            answers: None,
        }
    }

    fn receipt() -> Result<Receipt, Problem> {
        let message = "M1".into();
        Ok(Receipt { message, at: at() })
    }

    #[test]
    fn its_time_is_by_the_clock_of_whoever_reads() {
        let mut chat = sofa();
        assert!(chat.heard(heard("M1", None)));
        let clock = |ahead| chat.messages[0].clock(ahead * 60_i64);
        assert_eq!([clock(0), clock(-185), clock(840)], ["10:00", "06:55", "00:00"]);
    }

    /// With one message of mine on its way.
    fn wrote() -> Chat {
        let mut chat = sofa();
        assert!(chat.write(
            &me(),
            &"SOFA".into(),
            Words::new("bom dia".into()),
            None,
            MARK.into()
        ));
        assert_eq!(chat.messages[0].sending, Sending::Going);
        chat
    }

    #[test]
    fn mine_is_sent_once_whichever_comes_first() {
        let now = Instant::now();
        let mut event_first = wrote();
        assert!(event_first.heard(heard("M1", Some(MARK))));
        assert!(!event_first.answered(MARK, receipt(), now));
        let mut answer_first = wrote();
        assert!(answer_first.answered(MARK, receipt(), now));
        assert!(!answer_first.heard(heard("M1", Some(MARK))));
        assert_eq!(event_first, answer_first);
        let one = &event_first.messages[0];
        assert_eq!((event_first.messages.len(), one.number), (1, 1));
        assert_eq!((&one.sending, one.at), (&Sending::Sent, Some(at())));
    }

    #[test]
    fn each_no_says_why_and_it_goes_again_as_the_same_one() {
        let now = Instant::now();
        let wait = Duration::from_secs(4);
        for (problem, why, again) in [
            (Problem::TooMany(Some(wait)), TOO_FAST, Some(now + wait)),
            (Problem::TooMany(None), TOO_FAST, None),
            (Problem::NotReached, NO_ANSWER, None),
            (Problem::SignedOut, SIGNED_OUT, None),
            (Problem::Refused("No seat in it".into()), "No seat in it", None),
        ] {
            let mut chat = wrote();
            assert!(chat.heard(heard("M0", None)));
            assert!(chat.answered(MARK, Err(problem), now));
            let why = why.into();
            assert_eq!(chat.messages[0].sending, Sending::Failed { why, again });
            assert_eq!(chat.to_send(MARK), None, "not by itself");

            assert_eq!(chat.again(1).as_deref(), Some(MARK));
            assert_eq!(chat.again(1), None, "it's on its way already");
            assert_eq!(chat.to_send(MARK).unwrap().1.as_str(), "bom dia");
            assert!(chat.answered(MARK, receipt(), now));
            let order: Vec<_> = chat.messages.iter().map(|one| one.number).collect();
            assert_eq!(order, [2, 1], "said after what came meanwhile");
        }
    }

    #[test]
    fn one_that_got_there_without_an_answer_is_sent_after_all() {
        let mut chat = wrote();
        assert!(chat.answered(MARK, Err(Problem::NotReached), Instant::now()));
        assert!(chat.heard(heard("M1", Some(MARK))));
        assert_eq!(chat.messages[0].sending, Sending::Sent);
        assert_eq!((chat.messages.len(), chat.again(1)), (1, None));
    }

    #[test]
    fn what_others_write_is_kept_once_and_only_of_this_room() {
        let mut chat = sofa();
        assert!(chat.heard(heard("M1", None)));
        assert!(!chat.heard(heard("M1", None)));
        // From another Xovê of mine.
        assert!(chat.heard(heard("M2", Some("another-mark"))));
        let elsewhere = Heard {
            room: "GAMES".into(),
            ..heard("M3", None)
        };
        assert!(!chat.heard(elsewhere.clone()));
        assert!(!chat.write(
            &me(),
            &"GAMES".into(),
            Words::new("bom dia".into()),
            None,
            MARK.into()
        ));
        assert_eq!(chat.messages.len(), 2);

        assert!(!chat.is_in(Some(&"SOFA".into())));
        assert_eq!(chat.messages.len(), 2);
        assert!(chat.is_in(None) && chat.messages.is_empty());
        assert!(!chat.heard(elsewhere));
        assert!(chat.is_in(Some(&"SOFA".into())));
        assert!(chat.heard(heard("M4", None)));
        assert_eq!(chat.messages[0].number, 3, "no number is ever another message's");
    }

    #[test]
    fn the_oldest_go_first_but_never_one_still_to_be_sent() {
        let mut chat = wrote();
        for number in 0..MOST_KEPT + 10 {
            chat.heard(heard(&format!("M{number}"), None));
        }
        assert_eq!(chat.messages.len(), MOST_KEPT);
        assert!(chat.to_send(MARK).is_some());
        assert_eq!(chat.messages[1].code.as_deref(), Some("M11"));
        assert!(chat.answered(MARK, Err(Problem::NotReached), Instant::now()));
        chat.heard(heard("one more", None));
        assert!(chat.messages.iter().all(|one| one.mark.is_none()));
    }

    #[test]
    fn nothing_printed_has_the_words() {
        let mut chat = wrote();
        chat.heard(heard("M1", None));
        for printed in [format!("{chat:?}"), format!("{:#?}", heard("M1", None))] {
            assert!(printed.contains("Words(..)"));
            assert!(
                !printed.contains("the words of") && !printed.contains("bom dia"),
                "{printed}"
            );
        }
    }
}
