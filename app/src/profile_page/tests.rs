//! What the page does with the API's answers and with what's pressed.
use super::{
    staged::{DAVI, LEO, ME, NINA, Stage, comments, did, on_leos, on_mine, outside, own, said, seated},
    *,
};
use crate::{
    PageTool, RoomSettings,
    clock::ahead,
    made_up::{Answer, pause, run, until},
    rooms::tests::press,
};
use i_slint_backend_testing::ElementHandle;
use serde_json::{Value, json};
use slint::{Model, platform::WindowEvent};
use std::collections::HashSet;

fn stage() -> Stage {
    let window = AppWindow::new().unwrap();
    window.show().unwrap();
    Stage::new(window, None)
}

fn sent(stage: &Stage) -> Vec<(String, Value)> {
    let asked = stage.asked.lock().unwrap();
    // One with pictures in it has the rest in a part of its own.
    let read = |body: &str| {
        let said = body.lines().find(|line| line.starts_with(['{', '[']));
        said.map_or(Value::Null, |said| serde_json::from_str(said).unwrap())
    };
    asked
        .iter()
        .map(|one| (one.what.clone(), read(&one.body)))
        .collect()
}

fn words(stage: &Stage) -> Vec<String> {
    stage
        .page()
        .get_comments()
        .iter()
        .map(|one| one.text.into())
        .collect()
}

async fn here(stage: &Stage, code: &str) {
    stage.opens(code);
    let page = stage.page();
    until("all of it", || {
        page.get_stand() == PageStand::Here && page.get_comments_known() && page.get_rooms_known()
    })
    .await;
}

pub fn it_opens_with_whats_known_and_the_rest_comes() {
    run(async {
        let stage = stage();
        let page = stage.page();
        stage.opens(LEO);
        // Leo is in a room of mine, so his name is there at once.
        assert_eq!(
            (page.get_stand(), page.get_name().as_str()),
            (PageStand::Loading, "Leo")
        );
        assert!(!page.get_mine() && !page.get_slow() && !page.get_whole());
        until("all of it", || {
            page.get_whole() && page.get_rooms_known() && page.get_comments_known()
        })
        .await;
        assert!(page.get_about().starts_with("Racing"));
        assert_eq!(page.get_tag(), "LE0X-9T4M");
        assert_eq!(page.get_joined(), "3 September 2026");
        assert!(!page.get_admin() && page.get_banner().size().width > 0);
        let before: Vec<_> = page.get_before().iter().map(|one| one.name).collect();
        assert_eq!(before, ["Leozin", "leo_77", "Captain Leo"]);
        let accounts: Vec<_> = page.get_accounts().iter().collect();
        assert_eq!(
            (accounts.len(), accounts[0].handle.as_str(), accounts[0].has_page),
            (6, "leoplays", true)
        );
        assert!(!accounts[3].has_page, "a name alone is only copied");
        let rooms: Vec<_> = page
            .get_rooms()
            .iter()
            .map(|room| (room.code, room.role))
            .collect();
        assert_eq!(
            rooms,
            [
                ("SOFA".into(), RoomRole::Moderator),
                ("FRI".into(), RoomRole::Owner)
            ]
        );
        // The newest comment first, and under each its answers in their order.
        let all: Vec<_> = page
            .get_comments()
            .iter()
            .map(|one| (one.name, one.under, one.last))
            .collect();
        assert_eq!(
            all[..3],
            [
                ("Nina".into(), false, true),
                ("Hugo".into(), false, false),
                ("Leo".into(), true, true)
            ]
        );
        let mine: Vec<_> = page.get_comments().iter().map(|one| one.can_delete).collect();
        assert_eq!(mine[..3], [false, true, false]);
        assert_eq!(page.get_count(), 6);
        // Someone else's page has nothing of his, and his is whole at once the next time.
        here(&stage, NINA).await;
        assert!(page.get_about().is_empty() && page.get_accounts().row_count() == 0);
        assert_eq!((page.get_count(), page.get_before().row_count()), (0, 0));
        stage.opens(LEO);
        assert!(page.get_whole() && page.get_about().starts_with("Racing"));
        // Mine has my own rooms.
        stage.window.invoke_go_mine();
        until("mine", || page.get_mine() && page.get_whole()).await;
        assert!(page.get_admin() && page.get_rooms().row_count() == 3);
    });
}

pub fn someone_who_left_is_said_to_be_gone_also_while_their_page_is_read() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, LEO).await;
        for code in [LEO, DAVI] {
            stage.tells(&format!("GET /api/people/{code}"), Answer::no(404));
        }
        stage.news(|now| now.members_news += 1);
        until("he left", || page.get_stand() == PageStand::Gone).await;
        assert_eq!(page.get_name(), "Leo", "who it was is still known");
        // From what they wrote to someone it's known who that was.
        stage.news(|now| now.rooms.clear());
        here(&stage, ME).await;
        stage.opens(DAVI);
        until("he left", || page.get_stand() == PageStand::Gone).await;
        assert_eq!(page.get_name(), "Davi");
        stage.opens("NOB0DY00");
        until("nobody", || page.get_stand() == PageStand::Gone).await;
        assert_eq!(page.get_name(), "");
    });
}

pub fn what_cant_be_read_is_said_apart_and_tried_again() {
    run(async {
        let stage = stage();
        let page = stage.page();
        let person = format!("GET /api/people/{LEO}");
        let whole = stage.says.lock().unwrap().remove(&person).unwrap();
        stage.tells(&person, Answer::no(500));
        stage.tells(&format!("{person}/comments"), Answer::no(500));
        stage.opens(LEO);
        until("it's said", || page.get_stand() == PageStand::Failed).await;
        stage.tells(&person, whole);
        page.invoke_try_again();
        assert!(page.get_trying());
        until("he's there", || {
            page.get_stand() == PageStand::Here && !page.get_trying()
        })
        .await;
        // Only the comments are still missing.
        until("they failed", || page.get_comments_failed()).await;
        stage.tells(
            &format!("{person}/comments"),
            Answer::ok(comments(true, &on_leos(), false, false)),
        );
        page.invoke_comments_again();
        until("they're there", || {
            page.get_comments_known() && !page.get_comments_failed()
        })
        .await;
        // What was read stays when it can't be read again.
        stage.tells(&person, Answer::no(500));
        stage.news(|now| now.profile_news += 1);
        pause().await;
        assert_eq!(page.get_stand(), PageStand::Here);
    });
}

pub fn an_older_api_has_no_rooms_and_no_comments_and_the_page_is_there() {
    run(async {
        let stage = stage();
        let page = stage.page();
        stage.tells(&format!("GET /api/people/{LEO}/rooms"), Answer::no(404));
        stage.tells(&format!("GET /api/people/{LEO}/comments"), Answer::no(404));
        stage.opens(LEO);
        until("he's there", || {
            page.get_stand() == PageStand::Here && page.get_comments_failed()
        })
        .await;
        assert!(!page.get_rooms_known());
    });
}

pub fn a_comment_is_written_answered_and_deleted() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, LEO).await;
        page.invoke_write();
        assert!(page.get_writes() && !page.get_can_post());
        // An emoji counts as one, whatever it's made of, and goes where the writing is.
        page.set_text("Race".into());
        assert_eq!(page.invoke_put(2, 2, "👨‍👩‍👧".into()), 2 + "👨‍👩‍👧".len() as i32);
        assert_eq!((page.get_text().as_str(), page.get_letters()), ("Ra👨‍👩‍👧ce", 5));
        assert!(page.get_can_post());
        page.set_text("x".repeat(501).into());
        page.invoke_written();
        assert!(!page.get_can_post() && page.get_letters() == 501);
        page.set_text("  Save me a seat.  ".into());
        page.invoke_written();
        let mut all = on_leos();
        all.insert(0, (ME, 0, "Save me a seat.", vec![]));
        let path = format!("/api/people/{LEO}/comments");
        stage.tells(
            &format!("POST {path}"),
            Answer::ok(comments(true, &all, false, false)),
        );
        stage.tells(
            &format!("GET {path}"),
            Answer::ok(comments(true, &all, false, false)),
        );
        page.invoke_post();
        assert!(page.get_posting());
        until("it's there", || words(&stage)[0] == "Save me a seat.").await;
        assert!(!page.get_writes() && !page.get_posting() && page.get_count() == 7);
        let first = sent(&stage).remove(0);
        assert_eq!(
            first,
            (
                format!("POST {path}"),
                json!({ "text": "Save me a seat.", "replyTo": null })
            )
        );
        // An answer says to which.
        page.invoke_answer("C2".into(), "Hugo".into());
        assert_eq!(
            (page.get_answers().as_str(), page.get_text().as_str()),
            ("C2", "")
        );
        page.set_text("Good dog.".into());
        page.invoke_written();
        page.invoke_post();
        until("it's sent", || page.get_answers().is_empty()).await;
        assert_eq!(sent(&stage)[1].1["replyTo"], "C2");
        // One goes only once the API has it gone, with its answers.
        stage.tells("DELETE /api/comments/C2", Answer::no(500));
        page.invoke_delete("C2".into());
        until("it's said", || stage.toast() == "Couldn't reach Xovê. Try again.").await;
        assert!(words(&stage).contains(&"How is the dog?".to_owned()));
        all.remove(2);
        stage.tells(
            "DELETE /api/comments/C2",
            Answer {
                status: 204,
                body: vec![],
            },
        );
        stage.tells(
            &format!("GET {path}"),
            Answer::ok(comments(true, &all, false, false)),
        );
        page.invoke_delete("C2".into());
        let gone = ["How is the dog?", "Asleep on my keyboard."];
        until("they're gone", || {
            !words(&stage).iter().any(|one| gone.contains(&one.as_str()))
        })
        .await;
        assert_eq!(page.get_count(), 5);
    });
}

pub fn turned_off_while_i_write_my_words_stay_and_it_says_so() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, LEO).await;
        let path = format!("/api/people/{LEO}/comments");
        page.invoke_write();
        page.set_text("Save me a seat.".into());
        page.invoke_written();
        stage.tells(
            &format!("GET {path}"),
            Answer::ok(comments(false, &[], false, false)),
        );
        stage.news(|now| now.comments_news += 1);
        pause().await;
        assert!(
            page.get_takes_comments() && words(&stage).len() == 6,
            "what there was stays meanwhile"
        );
        let no = Answer {
            status: 409,
            body: r#"{"message":"Comments are off."}"#.into(),
        };
        stage.tells(&format!("POST {path}"), no);
        page.invoke_post();
        until("it's said", || {
            page.get_wrong() == "Leo turned comments off. This wasn't posted."
        })
        .await;
        assert!(page.get_writes() && page.get_text() == "Save me a seat." && !page.get_can_post());
        page.invoke_shut();
        until("they're off", || !page.get_takes_comments()).await;
        assert!(words(&stage).is_empty());
    });
}

pub fn my_comments_are_turned_off_and_on() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, ME).await;
        assert_eq!(page.get_count(), 8);
        stage.tells(
            "PUT /api/me/comments",
            Answer::ok(comments(false, &[], true, false)),
        );
        page.invoke_take_comments(false);
        assert!(page.get_taking());
        until("they're off", || !page.get_takes_comments() && !page.get_taking()).await;
        stage.tells(
            "PUT /api/me/comments",
            Answer::ok(comments(true, &on_mine(), true, false)),
        );
        page.invoke_take_comments(true);
        until("they're back", || {
            page.get_takes_comments() && page.get_count() == 8
        })
        .await;
        let on: Vec<_> = sent(&stage).into_iter().map(|one| one.1["on"].clone()).collect();
        assert_eq!(on, [json!(false), json!(true)]);
    });
}

pub fn many_comments_come_as_they_are_read() {
    run(async {
        let stage = stage();
        let page = stage.page();
        let many: Vec<_> = (0..50).map(|at| (NINA, at, "Hello", vec![])).collect();
        stage.tells(
            &format!("GET /api/people/{LEO}/comments"),
            Answer::ok(comments(true, &many, false, false)),
        );
        here(&stage, LEO).await;
        assert_eq!((page.get_comments().row_count(), page.get_count()), (40, 50));
        for there in [46, 50, 50] {
            page.invoke_near_the_end();
            assert_eq!(page.get_comments().row_count(), there);
        }
    });
}

pub fn only_what_i_changed_is_saved_at_once_and_then_its_everywhere() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, LEO).await;
        page.invoke_edit();
        assert!(!page.get_edits(), "only mine");
        here(&stage, ME).await;
        page.invoke_edit();
        assert!(page.get_edits() && !page.get_changed_it() && !page.get_can_save());
        assert_eq!(
            (page.get_new_name().as_str(), page.get_name_letters()),
            ("Hugo", 4)
        );
        let writes = |name: &str, about: &str| {
            page.set_new_name(name.into());
            page.set_new_about(about.into());
            page.invoke_edited();
        };
        for (name, wrong) in [
            ("H", "At least 2 characters."),
            (&"x".repeat(33), "Up to 32 characters."),
        ] {
            writes(name, "");
            assert_eq!(page.get_name_wrong(), wrong);
            assert!(!page.get_can_save());
        }
        writes("Hugo", &"x".repeat(161));
        assert_eq!(page.get_about_wrong(), "Up to 160 characters.");
        writes("Hugo Rocha", "Old films.");
        assert!(page.get_can_save());
        // One of them is open, so it isn't over yet.
        page.set_account(4);
        assert!(!page.get_can_save());
        page.set_account(-1);
        // Another name of one there, a new one, one taken away, and another order.
        page.invoke_set_account(
            place(xove_core::networks::Network::Steam),
            " hugo ".into(),
            "".into(),
        );
        page.invoke_set_account(
            place(xove_core::networks::Network::Twitch),
            "hugoplays".into(),
            "https://twitch.tv/hugoplays".into(),
        );
        page.invoke_remove_account(place(xove_core::networks::Network::Discord));
        until("it's out of sight", || page.get_new_accounts().row_count() == 4).await;
        page.invoke_move_account(3, 0);
        let order: Vec<_> = page.get_new_accounts().iter().map(|one| one.handle).collect();
        assert_eq!(order, ["hugoplays", "hugo", "hugo-r", "Hugo plays"]);
        // A no keeps all of it.
        stage.tells("PATCH /api/me/profile", Answer::no(500));
        page.invoke_save();
        assert!(page.get_saving() && !page.get_can_save());
        until("it's said", || {
            stage.toast() == "Couldn't save your profile. Try again."
        })
        .await;
        assert!(page.get_edits() && page.get_can_save() && page.get_new_name() == "Hugo Rocha");
        let saved = own(|mine| {
            mine["name"] = json!("Hugo Rocha");
            mine["about"] = json!("Old films.");
        });
        stage.tells("PATCH /api/me/profile", saved);
        page.invoke_save();
        until("it's saved", || !page.get_edits()).await;
        assert!(stage.says("Profile saved"));
        assert_eq!(
            (page.get_name().as_str(), page.get_about().as_str()),
            ("Hugo Rocha", "Old films.")
        );
        let (what, body) = sent(&stage).pop().unwrap();
        assert_eq!(what, "PATCH /api/me/profile");
        assert_eq!(body["name"], "Hugo Rocha");
        assert_eq!(body["accounts"][0]["network"], "TWITCH");
        assert!(
            body.get("bannerLook").is_none() && body.get("picture").is_none(),
            "{body}"
        );
    });
}

pub fn a_new_name_too_soon_says_when_the_next_can_be() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, ME).await;
        page.invoke_edit();
        page.set_new_name("Hugo Rocha".into());
        page.invoke_edited();
        let next = Timestamp::from_second(Timestamp::now().as_second() + 600).unwrap();
        let no = json!({ "field": "name", "message": "No.", "retryAt": next.to_string() });
        stage.tells(
            "PATCH /api/me/profile",
            Answer {
                status: 429,
                body: no.to_string().into(),
            },
        );
        page.invoke_save();
        until("it's said", || !page.get_name_wrong().is_empty()).await;
        let at = since::clock(next, ahead());
        let says = format!("You've changed your name 3 times in 30 minutes. Next change at {at}.");
        assert_eq!(page.get_name_wrong(), says);
        assert!(!page.get_can_save() && page.get_edits());
        page.set_new_name("Hugo".into());
        page.invoke_edited();
        assert!(page.get_name_wrong().is_empty(), "the one I have is always fine");
    });
}

pub fn a_previous_name_is_hidden_right_away() {
    run(async {
        let stage = stage();
        let page = stage.page();
        here(&stage, ME).await;
        page.invoke_edit();
        page.set_new_about("Old films.".into());
        page.invoke_edited();
        let left = own(|mine| mine["previousNames"] = json!(["hugo_r"]));
        stage.tells("POST /api/me/previous-names/hide", left);
        page.invoke_hide_name("Huguinho".into());
        until("it's gone", || page.get_before().row_count() == 1).await;
        assert_eq!(sent(&stage)[0].1, json!({ "name": "Huguinho" }));
        assert!(
            page.get_edits() && page.get_new_about() == "Old films.",
            "nothing else is lost"
        );
    });
}

pub fn my_banner_is_changed_on_the_page_and_saved_with_the_rest() {
    run(async {
        let stage = stage();
        let page = stage.page();
        let banner = crate::BannerEditor::get(&stage.window);
        let pixels = || {
            banner.set_pixels(true);
            banner.invoke_pixels_changed();
        };
        here(&stage, ME).await;
        page.invoke_edit();
        let was = page.get_new_banner();
        page.invoke_change_banner();
        assert_eq!(page.get_tool(), PageTool::Banner);
        pixels();
        assert!(page.get_new_pixels(), "it's seen on the page itself");
        page.invoke_tool_cancel();
        assert!(!page.get_new_pixels() && !page.get_changed_it() && page.get_new_banner() == was);
        page.invoke_change_banner();
        pixels();
        assert!(!page.get_can_save(), "the tool is still open");
        page.invoke_tool_done();
        assert!(page.get_new_pixels() && page.get_can_save());
        // Open again, it goes on from there.
        page.invoke_change_banner();
        assert!(banner.get_pixels());
        page.invoke_tool_cancel();
        assert!(page.get_new_pixels() && page.get_can_save());
        stage.tells(
            "PATCH /api/me/profile",
            own(|mine| mine["bannerPixels"] = json!(true)),
        );
        page.invoke_save();
        until("it's saved", || !page.get_edits()).await;
        let body = sent(&stage).pop().unwrap().1;
        assert_eq!(body, json!({ "bannerLook": { "pixels": true } }));
        assert!(page.get_pixels());
    });
}

pub fn leaving_with_changes_asks_and_back_is_cancel_meanwhile() {
    run(async {
        let stage = stage();
        let (window, page) = (&stage.window, stage.page());
        here(&stage, ME).await;
        page.invoke_edit();
        page.set_account(-2);
        assert!(page.invoke_escape() && page.get_account() == -1 && page.get_edits());
        page.set_new_about("Old films.".into());
        page.invoke_edited();
        let asked = page.get_asks_to_discard();
        assert!(page.invoke_escape() && page.get_asks_to_discard() == asked + 1 && page.get_edits());
        pause().await;
        press(window, "Discard");
        until("out of it", || !page.get_edits()).await;
        assert!(!page.invoke_escape(), "nothing is open");
        page.invoke_edit();
        assert_eq!(page.get_new_about(), page.get_about(), "nothing of it was kept");
        page.set_new_about("Old films.".into());
        page.invoke_edited();
        window.invoke_go("".into(), SettingsPage::None);
        let asks = || {
            ElementHandle::find_by_accessible_label(window, "Leave")
                .next()
                .is_some()
        };
        until("it asks", asks).await;
        assert_eq!(page.get_open(), ME, "it asks first");
        press(window, "Leave");
        until("Home", || page.get_open().is_empty()).await;
        assert!(!page.get_edits());
    });
}

pub fn back_and_forward_go_over_people_rooms_and_home() {
    run(async {
        let stage = stage();
        let (window, page) = (&stage.window, stage.page());
        let at = || (window.get_open().to_string(), page.get_open().to_string());
        let is = |room: &str, person: &str| (room.to_owned(), person.to_owned());
        let goes = async |to: (String, String)| {
            until("there", || at() == to).await;
            // The arrows hear of it after the page does.
            pause().await;
        };
        window.invoke_go("FRI".into(), SettingsPage::None);
        goes(is("FRI", "")).await;
        stage.opens(LEO);
        goes(is("", LEO)).await;
        stage.opens(NINA);
        goes(is("", NINA)).await;
        window.invoke_go("".into(), SettingsPage::None);
        goes(is("", "")).await;
        for to in [is("", NINA), is("", LEO), is("FRI", "")] {
            assert!(window.get_can_go_back());
            window.invoke_back();
            goes(to).await;
        }
        window.invoke_forward();
        goes(is("", LEO)).await;
        // A room that's gone isn't somewhere to go back to, and nobody is sent Home from someone's page.
        stage.news(|now| now.rooms.retain(|room| room.code != "FRI"));
        pause().await;
        assert_eq!(at(), is("", LEO));
        assert_eq!(RoomSettings::get(window).get_page(), SettingsPage::None);
    });
}

pub fn live_is_only_from_my_rooms_and_goes_there() {
    run(async {
        let stage = stage();
        let (window, page) = (&stage.window, stage.page());
        here(&stage, NINA).await;
        assert!(!page.get_is_live());
        here(&stage, LEO).await;
        let live = page.get_live();
        assert!(page.get_is_live());
        assert_eq!(
            (live.name.as_str(), live.people, live.faces.row_count()),
            ("Sofá", 7, 4)
        );
        let stream = live.streams.row_data(0).unwrap();
        assert!(
            stream.camera && stream.time.is_empty(),
            "how long isn't known from outside"
        );
        let picked = Rc::new(RefCell::new(String::new()));
        let pick = picked.clone();
        Watching::get(window).on_pick(move |id| *pick.borrow_mut() = id.into());
        page.invoke_goes_live();
        until("the room", || window.get_open() == "SOFA").await;
        assert!(picked.borrow().is_empty(), "it's only looked at");
        pause().await;
        window.invoke_back();
        until("his page", || page.get_open() == LEO).await;
        // From inside it's known since when, and his stream goes on the stage.
        stage.news(|now| *now = seated(now));
        until("how long", || {
            let live = page.get_live();
            live.streams
                .row_data(0)
                .is_some_and(|stream| stream.time == "1 h 12 min")
        })
        .await;
        page.invoke_goes_live();
        until("the room", || window.get_open() == "SOFA").await;
        assert_eq!(*picked.borrow(), format!("{LEO} camera"));
        // No longer in a room of mine, nothing says he's live.
        stage.news(|now| {
            now.rooms.retain(|room| room.code != "SOFA");
            now.room = None;
            now.at = None;
            now.wants = None;
        });
        stage.opens(LEO);
        until("his page", || page.get_open() == LEO && page.get_whole()).await;
        assert!(!page.get_is_live());
    });
}

pub fn lives_card_has_the_streams_colours_and_since_when_from_outside() {
    run(async {
        let stage = stage();
        let page = stage.page();
        stage.tells("GET /api/rooms/SOFA/outside", Answer::ok(outside(LEO, 72)));
        here(&stage, LEO).await;
        let stream = || page.get_live().streams.row_data(0).unwrap();
        until("how long", || stream().time == "1 h 12 min").await;
        assert_eq!(page.get_live().time, "1 h 12 min");
        assert!(stream().camera && stream().still.size().width > 0);
        // Asked once for what he streams, and not with everything that happens.
        stage.tells("GET /api/rooms/SOFA/outside", Answer::ok(outside(LEO, 5)));
        stage.news(|now| now.comments_news += 1);
        pause().await;
        pause().await;
        assert_eq!(page.get_live().time, "1 h 12 min");
        // Another page has nothing of his.
        here(&stage, NINA).await;
        assert!(!page.get_is_live());
    });
}

/// Tab goes to each of these, and its outline is around it.
async fn reaches(window: &AppWindow, wanted: &[&str]) {
    let mut left: HashSet<&str> = wanted.iter().copied().collect();
    for _ in 0..90 {
        let text: slint::SharedString = slint::platform::Key::Tab.into();
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.window().dispatch_event(WindowEvent::KeyReleased { text });
        let rings: Vec<_> = ElementHandle::find_by_element_type_name(window, "Ring")
            .map(|ring| (ring.absolute_position(), ring.size()))
            .map(|(at, size)| [at.x + size.width / 2.0, at.y + size.height / 2.0])
            .collect();
        left.retain(|label| {
            !ElementHandle::find_by_accessible_label(window, label).any(|one| {
                let (at, size) = (one.absolute_position(), one.size());
                let middle = [at.x + size.width / 2.0, at.y + size.height / 2.0];
                rings
                    .iter()
                    .any(|ring| (ring[0] - middle[0]).abs() < 2.0 && (ring[1] - middle[1]).abs() < 2.0)
            })
        });
        if left.is_empty() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the keyboard never came to {left:?}");
}

pub fn the_keyboard_comes_to_everything_on_a_page() {
    run(async {
        let stage = stage();
        let window = &stage.window;
        window
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        here(&stage, LEO).await;
        pause().await;
        let theirs = [
            "Leo's previous names",
            "Live in Sofá. Go there",
            "Copy Leo's code LE0X-9T4M",
            "Twitch: leoplays",
            "Sofá, Moderator",
            "Leave a comment",
            "Nina's profile",
            "Reply to Nina",
        ];
        reaches(window, &theirs).await;
        here(&stage, ME).await;
        pause().await;
        reaches(
            window,
            &["Edit profile", "Comment options", "Delete Gil's comment"],
        )
        .await;
        stage.page().invoke_edit();
        pause().await;
        let mine = [
            "Change your picture",
            "Change your banner",
            "Your previous names",
            "Move Steam, 1 of 4",
            "Change Steam",
            "Remove Steam",
            "Add an account",
            "Cancel",
        ];
        reaches(window, &mine).await;
    });
}

/// The longest thing that's said of a name, under the longest name, in each size and with a room's bar at the foot.
pub fn the_name_never_touches_the_top_of_the_banner() {
    run(async {
        // The title bar, and what the design leaves over the field.
        const TITLE: f32 = 36.0;
        const OVER: f32 = 33.0;
        let stage = stage();
        let (window, page) = (&stage.window, stage.page());
        let top = |label: &str| {
            let one = ElementHandle::find_by_accessible_label(window, label).next();
            one.unwrap_or_else(|| panic!("{label}")).absolute_position().y
        };
        here(&stage, ME).await;
        let sizes = [(1280.0, 720.0, 1.0), (1920.0, 1080.0, 1.2), (1280.0, 720.0, 1.0)];
        for (turn, (wide, tall, part)) in sizes.into_iter().enumerate() {
            window.window().set_size(slint::LogicalSize::new(wide, tall));
            if turn == 2 {
                stage.news(|now| *now = seated(now));
                window.set_in_room("SOFA".into());
            }
            page.invoke_edit();
            page.set_new_name("Hugo Rocha".into());
            page.invoke_edited();
            pause().await;
            let before = top("Accounts");
            let next = Timestamp::from_second(Timestamp::now().as_second() + 600).unwrap();
            let no = json!({ "field": "name", "message": "No.", "retryAt": next.to_string() });
            let answer = Answer {
                status: 429,
                body: no.to_string().into(),
            };
            page.set_new_name("M".repeat(32).into());
            page.invoke_edited();
            stage.tells("PATCH /api/me/profile", answer);
            page.invoke_save();
            until("it's said", || !page.get_name_wrong().is_empty()).await;
            let far = || top("Name") - TITLE;
            until("its distance", || far() > OVER * part - 1.0).await;
            pause().await;
            pause().await;
            assert!(far() > OVER * part - 1.0, "{wide} by {tall}: {}", far());
            if part == 1.0 {
                assert!(top("Accounts") > before + 20.0, "what's under it goes down");
            }
            page.invoke_stop();
            pause().await;
        }
    });
}

/// Whether something with this name is on the page.
fn is_there(window: &AppWindow, name: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, name)
        .next()
        .is_some()
}

/// Where the comments start, across.
fn comments_at(window: &AppWindow) -> f32 {
    let title = ElementHandle::find_by_accessible_label(window, "Comments").next();
    title.expect("the comments").absolute_position().x
}

pub fn what_they_did_is_between_the_accounts_and_the_comments() {
    run(async {
        let stage = stage();
        let (window, page) = (&stage.window, stage.page());
        here(&stage, LEO).await;
        until("what he did", || page.get_does()).await;
        pause().await;
        for name in [
            "Streamed for friends: 231 h",
            "Watched: 96 h",
            "Streams: 164",
            "Messages: 870",
            "11 of 24",
            "First stream, 4 September 2026",
            "Night owl, not yet: Stream past 3 in the morning, five times",
            "Chatterbox, 870 of 1,000",
            "Regular, 26 of 30",
            "Founder",
        ] {
            assert!(is_there(window, name), "{name}");
        }
        assert!(!is_there(window, "Admin"));
        let numbers = ElementHandle::find_by_accessible_label(window, "Statistics").next();
        assert!(comments_at(window) > numbers.unwrap().absolute_position().x + 300.0);
        // It's all asked again once someone came or went, and what's earned now lights where it is.
        let before = page.get_achievements().row_data(15).unwrap();
        let mut earned = vec![("FIRST_STREAM", "2026-09-04")];
        earned.push(("EARLY_BIRD", "2027-01-02"));
        stage.tells(
            &format!("GET /api/people/{LEO}/statistics"),
            said([3600, 120, 1, 0], &earned, &[]),
        );
        stage.news(|now| now.members_news += 1);
        until("the new ones", || page.get_earned() == 2).await;
        assert_eq!(page.get_watched().unit, "min");
        let after = page.get_achievements();
        let after: Vec<_> = after.iter().collect();
        assert_eq!(after[15].name, before.name, "nothing moved");
        assert!(page.get_closest().row_count() == 0);
    });
}

pub fn with_nothing_to_show_the_page_is_as_it_was_and_says_nothing() {
    run(async {
        let stage = stage();
        let (window, page) = (&stage.window, stage.page());
        let what = format!("GET /api/people/{LEO}/statistics");
        // No room in common, which the API doesn't say; one that failed; and one that doesn't know the question.
        for status in [204, 500, 404] {
            stage.tells(&what, Answer::no(status));
            here(&stage, LEO).await;
            until("the answer", || !page.get_may_do()).await;
            let beside = page.get_accounts().row_count();
            assert!(beside > 0 && !page.get_does());
            until("no panel", || {
                !is_there(window, "Statistics") && !is_there(window, "Achievements")
            })
            .await;
            until("the comments are beside them", || comments_at(window) < 520.0).await;
            stage.tells(&what, did(LEO));
            page.invoke_try_again();
            until("what he did", || page.get_does()).await;
            until("the comments make room", || comments_at(window) > 700.0).await;
            stage.opens(NINA);
            until("Nina", || page.get_name() == "Nina" && page.get_does()).await;
        }
        // Only this page's is there, and not the last one's too.
        let runs = page.get_does_runs();
        here(&stage, LEO).await;
        until("what he did", || page.get_does()).await;
        assert_eq!(runs.row_count(), 1);
        // The last room we shared has ended while I look.
        here(&stage, LEO).await;
        until("what he did", || page.get_does()).await;
        stage.tells(&what, Answer::no(204));
        stage.news(|now| now.members_news += 1);
        until("nothing of it", || !page.get_does()).await;
        until("the comments are beside them", || comments_at(window) < 520.0).await;
    });
}
