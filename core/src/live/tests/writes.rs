//! What's written in a room, from the ask to the chat, beside everything else that's followed.
use super::*;
use crate::chat::{Message, Sending, Who};

/// In the sofa's room, with its chat open.
pub(super) async fn in_the_sofa(api: &MadeUp) -> (Line, Core, tokio::task::JoinHandle<()>) {
    let line = api.will_connect();
    let (core, work) = following(api);
    picture(&line, 1, "null");
    pass(0).await;
    goes_into(api, &core, SOFA).await;
    (line, core, work)
}

pub(super) async fn goes_into(api: &MadeUp, core: &Core, room: &str) {
    api.will_seat(Ok(Seat::In));
    core.enter(room.into());
    pass(0).await;
}

pub(super) fn writes(line: &Line, room: &str, code: &str, mark: Option<&str>) {
    let mark = mark.map_or(String::new(), |mark| format!(r#","mark":"{mark}""#));
    let data = format!(
        r#"{{"room":"{room}","message":"{code}","code":"BIA","name":"Bia","picture":null,"text":"text of {code}","at":"2027-01-01T10:00:00Z"{mark}}}"#
    );
    say(line, "message.sent", &data);
}

fn messages(core: &Core) -> Vec<Message> {
    core.chat().borrow().messages.iter().cloned().collect()
}

fn texts(core: &Core) -> Vec<String> {
    let all = messages(core);
    all.iter().map(|one| one.text.as_str().to_owned()).collect()
}

fn last_mark(api: &MadeUp) -> String {
    api.0.lock().unwrap().said_as.last().unwrap().clone()
}

fn takes_to_say(api: &MadeUp, seconds: u64) {
    api.0.lock().unwrap().says_in = Duration::from_secs(seconds);
}

fn will_answer(api: &MadeUp, problem: Problem) {
    api.0.lock().unwrap().said.push_back(Err(problem));
}

#[tokio::test(start_paused = true)]
async fn a_message_changes_the_chat_and_nothing_else() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    let (mut now, mut chat) = (core.now(), core.chat());
    now.mark_unchanged();
    chat.mark_unchanged();
    writes(&line, SOFA, "M1", None);
    pass(0).await;
    assert!(chat.has_changed().unwrap());
    chat.mark_unchanged();
    writes(&line, GAMES, "M2", None);
    pass(0).await;
    assert!(!chat.has_changed().unwrap(), "another room's");
    assert_eq!(core.say(SOFA.into(), " oi ", None), Ok(()));
    pass(0).await;
    assert_eq!(texts(&core), ["text of M1", "oi"]);
    assert!(!now.has_changed().unwrap(), "Home has nothing to draw");
}

#[tokio::test(start_paused = true)]
async fn mine_shows_at_once_and_is_sent_once_by_its_answer_or_its_event() {
    for event_first in [false, true] {
        let api = MadeUp::new();
        let (line, core, _work) = in_the_sofa(&api).await;
        takes_to_say(&api, 2);
        core.say(SOFA.into(), "oi", None).unwrap();
        pass(0).await;
        let mine = messages(&core).remove(0);
        assert_eq!(
            (mine.sending, &*mine.from, mine.at),
            (Sending::Going, "AAAAAAAA", None)
        );
        let mark = last_mark(&api);
        assert_eq!(mark.len(), 22);
        if event_first {
            writes(&line, SOFA, "M1", Some(&mark));
            pass(0).await;
            assert_eq!(messages(&core)[0].sending, Sending::Sent);
        }
        pass(2).await;
        if !event_first {
            assert_eq!(messages(&core)[0].sending, Sending::Sent);
            writes(&line, SOFA, "M1", Some(&mark));
            pass(0).await;
        }
        let all = messages(&core);
        assert_eq!((all.len(), all[0].number), (1, mine.number));
    }
}

#[tokio::test(start_paused = true)]
async fn what_cant_be_sent_is_said_before_anything_is_asked() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    assert_eq!(core.say(SOFA.into(), " \n ", None), Err(rules::CHAT_EMPTY));
    assert_eq!(
        core.say(SOFA.into(), &"a".repeat(501), None),
        Err(rules::MESSAGE_LONG)
    );
    assert_eq!(core.say(GAMES.into(), "oi", None), Err(chat::NOT_IN_IT));
    pass(1).await;
    assert!(api.asked("say").is_empty() && messages(&core).is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_that_failed_goes_again_with_the_same_mark() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    will_answer(&api, Problem::TooMany(Some(Duration::from_secs(4))));
    core.say(SOFA.into(), "oi", None).unwrap();
    pass(0).await;
    let Sending::Failed {
        again: Some(again), ..
    } = messages(&core)[0].sending
    else {
        panic!("it says when again");
    };
    assert!(again > Instant::now() + Duration::from_secs(3));
    pass(10).await;
    assert_eq!(api.asked("say").len(), 1, "only when asked to");
    core.say_again(messages(&core)[0].number);
    pass(0).await;
    assert_eq!(messages(&core)[0].sending, Sending::Sent);
    let marks = api.0.lock().unwrap().said_as.clone();
    assert!(marks.len() == 2 && marks[0] == marks[1]);
}

#[tokio::test(start_paused = true)]
async fn they_go_one_at_a_time_and_going_out_isnt_held_by_them() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    takes_to_say(&api, 5);
    for text in ["one", "two", "three"] {
        core.say(SOFA.into(), text, None).unwrap();
    }
    pass(0).await;
    assert_eq!(
        (texts(&core).len(), api.asked("say")),
        (3, vec!["say SOFA one".into()])
    );
    pass(5).await;
    assert_eq!(api.asked("say"), ["say SOFA one", "say SOFA two"]);
    core.go_out(SOFA.into());
    pass(0).await;
    assert_eq!(api.asked("exit").len(), 1);
    assert!(messages(&core).is_empty());
    pass(20).await;
    assert_eq!(api.asked("say").len(), 2, "I'm not there to say the third");
}

#[tokio::test(start_paused = true)]
async fn each_room_begins_with_nothing_and_one_that_says_no_changes_nothing() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "M1", None);
    pass(0).await;
    api.will_seat(Err(Problem::Refused("Full".into())));
    core.enter(GAMES.into());
    pass(0).await;
    assert_eq!(texts(&core), ["text of M1"], "I never left");
    goes_into(&api, &core, GAMES).await;
    let chat = core.chat().borrow().clone();
    assert_eq!((chat.room.as_deref(), chat.messages.len()), (Some(GAMES), 0));
    writes(&line, GAMES, "M2", None);
    pass(0).await;
    assert_eq!(texts(&core), ["text of M2"]);
    core.sign_out();
    pass(1).await;
    let chat = core.chat().borrow().clone();
    assert_eq!((chat.room, chat.messages.len()), (None, 0));
}

#[tokio::test(start_paused = true)]
async fn a_cut_loses_what_was_said_meanwhile_and_shows_nothing_twice() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "M0", None);
    pass(0).await;
    takes_to_say(&api, 3);
    will_answer(&api, Problem::NotReached);
    core.say(SOFA.into(), "got there", None).unwrap();
    pass(0).await;
    let first = last_mark(&api);
    drop(line);
    let back = api.will_connect();
    core.say(SOFA.into(), "written in the cut", None).unwrap();
    pass(0).await;
    assert_eq!(texts(&core).len(), 3, "it shows, connected or not");
    pass(1).await;
    picture(&back, 1, IN);
    // As it can come after a cut: what was said right then, and mine, which got no answer.
    writes(&back, SOFA, "M1", Some(&first));
    writes(&back, SOFA, "M5", None);
    pass(10).await;
    assert_eq!(
        texts(&core),
        ["text of M0", "got there", "written in the cut", "text of M5"]
    );
    assert!(messages(&core).iter().all(|one| one.sending == Sending::Sent));
}

#[tokio::test(start_paused = true)]
async fn a_session_the_api_no_longer_takes_ends_here_too() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    will_answer(&api, Problem::SignedOut);
    core.say(SOFA.into(), "oi", None).unwrap();
    pass(1).await;
    assert_eq!(known(&core), Now::signed_out(true));
    assert!(messages(&core).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_late_no_says_nothing_about_who_signed_in_since() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    takes_to_say(&api, 5);
    will_answer(&api, Problem::SignedOut);
    core.say(SOFA.into(), "oi", None).unwrap();
    pass(0).await;
    core.sign_out();
    pass(1).await;
    api.has_session("second");
    let line = api.will_connect();
    core.signed_in().await;
    picture(&line, 1, "null");
    pass(10).await;
    assert_eq!(link(&core), Link::Live);
}

#[tokio::test(start_paused = true)]
async fn it_ends_with_the_last_one_interested() {
    let api = MadeUp::new();
    let (_line, core, work) = in_the_sofa(&api).await;
    takes_to_say(&api, 60);
    core.say(SOFA.into(), "oi", None).unwrap();
    pass(0).await;
    drop(core);
    pass(0).await;
    assert!(work.is_finished());
}

fn reacted(line: &Line, code: &str, emoji: &str, who: &str) {
    let data = format!(
        r#"{{"room":"{SOFA}","message":"{code}","reactions":[{{"emoji":"{emoji}","people":[{{"code":"{who}","name":"{who}"}}]}}]}}"#
    );
    say(line, "message.reacted", &data);
}

/// The emojis on a message, and how many gave each.
fn given(core: &Core, at: usize) -> Vec<(String, usize)> {
    let me = Who {
        code: "AAAAAAAA".into(),
        name: "Ana".into(),
    };
    let all = messages(core)[at].reactions(&me);
    all.into_iter().map(|one| (one.emoji, one.people.len())).collect()
}

fn takes_to_touch(api: &MadeUp, seconds: u64) {
    api.0.lock().unwrap().touches_in = Duration::from_secs(seconds);
}

fn refuses_to_touch(api: &MadeUp, problem: Problem) {
    api.0.lock().unwrap().touched.push_back(Err(problem));
}

#[tokio::test(start_paused = true)]
async fn an_answer_quotes_at_once_what_it_answers() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "B1", None);
    pass(0).await;
    core.say(SOFA.into(), "yes", Some(1)).unwrap();
    pass(0).await;
    assert_eq!(api.asked("say"), ["say SOFA yes to B1"]);
    let quoted = messages(&core)[1].answers.clone().unwrap();
    assert_eq!(
        (&*quoted.name, quoted.text.as_str(), quoted.gone),
        ("Bia", "text of B1", false)
    );
    assert!(messages(&core)[0].is_of(&quoted));
}

#[tokio::test(start_paused = true)]
async fn a_reaction_shows_at_once_and_stays_or_goes_with_the_answer() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "B1", None);
    reacted(&line, "B1", "🔥", "BIA");
    pass(0).await;
    takes_to_touch(&api, 2);
    let press = |emoji: &'static str, on| {
        let core = core.clone();
        tokio::spawn(async move { core.react(1, emoji, on).await })
    };
    let first = press("🔥", true);
    pass(0).await;
    assert_eq!(given(&core, 0), [("🔥".into(), 2)], "before any answer");
    pass(2).await;
    assert_eq!(first.await.unwrap(), Ok(()));
    assert_eq!(given(&core, 0), [("🔥".into(), 2)], "and before its event");
    refuses_to_touch(&api, Problem::TooMany(None));
    let second = press("👍", true);
    pass(0).await;
    assert_eq!(given(&core, 0).len(), 2);
    pass(2).await;
    assert!(second.await.unwrap().is_err());
    assert_eq!(given(&core, 0), [("🔥".into(), 2)], "it goes again");
    // Pressed twice before the first is answered: the last one counts.
    let (on, off) = (press("👍", true), press("👍", false));
    pass(0).await;
    assert_eq!(given(&core, 0).len(), 1);
    pass(5).await;
    assert!(on.await.unwrap().is_ok() && off.await.unwrap().is_ok());
    assert_eq!(given(&core, 0).len(), 1);
    assert_eq!(api.asked("react").len(), 4);
}

#[tokio::test(start_paused = true)]
async fn a_deleted_message_takes_its_words_with_it_everywhere() {
    for by_event in [false, true] {
        let api = MadeUp::new();
        let (line, core, _work) = in_the_sofa(&api).await;
        writes(&line, SOFA, "B1", None);
        reacted(&line, "B1", "🔥", "BIA");
        pass(0).await;
        core.say(SOFA.into(), "yes", Some(1)).unwrap();
        pass(0).await;
        if by_event {
            say(
                &line,
                "message.deleted",
                &format!(r#"{{"room":"{SOFA}","message":"B1"}}"#),
            );
            pass(0).await;
        } else {
            refuses_to_touch(&api, Problem::Refused("Only who looks after the room.".into()));
            assert_eq!(core.delete(1).await, Err("Only who looks after the room.".into()));
            assert!(messages(&core)[0].is_there());
            assert_eq!(core.delete(1).await, Ok(()));
        }
        let all = messages(&core);
        assert!(all[0].deleted && !all[0].is_there() && all[0].text.as_str().is_empty());
        assert!(given(&core, 0).is_empty());
        let quoted = all[1].answers.clone().unwrap();
        assert!(quoted.gone && quoted.text.as_str().is_empty());
        assert!(core.delete(1).await.is_err() && core.react(1, "🔥", true).await.is_err());
        // A quote that comes after the news.
        let late = format!(
            r#"{{"room":"{SOFA}","message":"M9","code":"LEO","name":"Leo","picture":null,"text":"late","at":"2027-01-01T10:00:00Z","answers":{{"message":"B1","code":"BIA","name":"Bia","text":"text of B1"}}}}"#
        );
        say(&line, "message.sent", &late);
        pass(0).await;
        assert!(messages(&core)[2].answers.as_ref().unwrap().gone);
    }
}

#[tokio::test(start_paused = true)]
async fn only_one_that_failed_is_taken_out_here() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "B1", None);
    will_answer(&api, Problem::NotReached);
    core.say(SOFA.into(), "oi", None).unwrap();
    pass(0).await;
    core.unsay(1);
    core.unsay(2);
    pass(0).await;
    assert_eq!(texts(&core), ["text of B1"]);
}

#[tokio::test(start_paused = true)]
async fn a_slow_message_holds_no_reaction() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "B1", None);
    pass(0).await;
    takes_to_say(&api, 20);
    core.say(SOFA.into(), "oi", None).unwrap();
    pass(0).await;
    assert_eq!(core.react(1, "🔥", true).await, Ok(()));
    assert_eq!(messages(&core)[1].sending, Sending::Going);
}
