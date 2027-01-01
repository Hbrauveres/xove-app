//! What people in a room write to each other. It's only ever in memory: of the room I'm in, since I went into it.
//!
//! It's apart from [`crate::now::Now`], so a message redraws nothing but the chat. No words of a message are ever in an
//! error, a log or what a crash writes down: [`Words`] doesn't print them.
use crate::{api::Problem, live::Server, now::Me, room::Code};
use jiff::Timestamp;
use serde::Deserialize;
use std::{collections::VecDeque, fmt};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

/// The oldest go first.
const MOST_KEPT: usize = 500;

pub const NOT_IN_IT: &str = "You aren't in this room.";
const TOO_FAST: &str = "Too many messages. Try again in a moment.";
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
    /// The last message's number, of all there were.
    last: u64,
}

/// Each says whether something is different.
impl Chat {
    /// Another room, or none, begins with nothing.
    pub(crate) fn is_in(&mut self, room: Option<&Code>) -> bool {
        if self.room.as_ref() == room {
            return false;
        }
        self.room = room.cloned();
        self.messages.clear();
        true
    }

    /// I wrote this. It shows at once, and has to be sent.
    pub(crate) fn write(&mut self, me: &Me, room: &Code, text: Words, mark: String) -> bool {
        if self.room.as_ref() != Some(room) {
            return false;
        }
        self.put(Message {
            number: 0,
            from: me.code.clone(),
            name: me.name.clone(),
            picture: me.picture.clone(),
            text,
            at: None,
            sending: Sending::Going,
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
        self.put(Message {
            number: 0,
            from: heard.code,
            name: heard.name,
            picture: heard.picture,
            text: heard.text,
            at: Some(heard.at),
            sending: Sending::Sent,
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
    fn to_send(&self, mark: &str) -> Option<(Code, Words)> {
        let going = |one: &&Message| one.mark.as_deref() == Some(mark) && one.sending == Sending::Going;
        let one = self.messages.iter().find(going)?;
        Some((self.room.clone()?, one.text.clone()))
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

impl Message {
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
        let Some((room, text)) = to_send else { continue };
        let session = server.session();
        let answer = server.say(&room, &text, &mark).await;
        // A no to the one before says nothing about who signed in since.
        if answer == Err(Problem::SignedOut) && server.session() == session {
            ended();
        }
        chat.send_if_modified(|chat| chat.answered(&mark, answer, Instant::now()));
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
        }
    }

    fn receipt() -> Result<Receipt, Problem> {
        let message = "M1".into();
        Ok(Receipt { message, at: at() })
    }

    /// With one message of mine on its way.
    fn wrote() -> Chat {
        let mut chat = sofa();
        assert!(chat.write(&me(), &"SOFA".into(), Words::new("bom dia".into()), MARK.into()));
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
        assert!(!chat.write(&me(), &"GAMES".into(), Words::new("bom dia".into()), MARK.into()));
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
