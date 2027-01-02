//! Looking after a room as it's really drawn, with made-up people. It needs a screen, so it only runs by hand. The window
//! stays under every other one.
use super::*;
use crate::{
    Gate, GateStep, Sharing, Voice, gate,
    room::{
        chat::drawn::{Stage, sized, stage, talks, wait},
        tests::{now, place},
    },
    rooms::tests::press,
};
use serde_json::json;
use slint::{
    Image, LogicalPosition,
    platform::{PointerEventButton, WindowEvent},
};
use xove_core::moderation::{Banned, TimeOut};

const PEOPLE: &[&str] = &["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
/// They belong to the room and aren't in it.
const AWAY: &[&str] = &["JOAO", "HANA", "IRIS", "TEO"];
/// On the clock of whoever looks at the pictures.
const NOW: &str = "2027-01-01T21:13:00Z";

fn name(code: &str) -> String {
    format!("{}{}", &code[..1], code[1..].to_lowercase())
}

/// What the API says of the made-up room: its people, and who is timed out or banned.
pub fn known(what: &str) -> Option<String> {
    let person = |code: &str| json!({ "code": code, "name": name(code) });
    let face = |code: &str| format!("/api/made-up/{code}");
    let sanction = |code: &str, by: &str, at: &str, reason: Option<&str>, until: Option<&str>| {
        json!({
            "code": code, "name": name(code), "picture": face(code), "by": person(by), "at": at, "reason": reason,
            "until": until,
        })
    };
    let all = match what {
        "GET /api/rooms/SOFA/members" => {
            let role = |code: &str| match code {
                "HUGO" => "OWNER",
                "LEO" | "HANA" => "MODERATOR",
                _ => "MEMBER",
            };
            let all = ["HUGO"].iter().chain(PEOPLE).chain(AWAY).map(|code| {
                json!({
                    "code": code, "name": name(code), "picture": face(code), "role": role(code),
                    "since": "2026-10-01T10:00:00Z",
                })
            });
            json!(all.collect::<Vec<_>>())
        }
        "GET /api/rooms/SOFA/bans" => {
            let why = Some("Spoilers about the ending, after being asked twice");
            json!({
                "timeOuts": [
                    sanction("NINA", "HUGO", "2027-01-01T21:00:00Z", why, Some("2027-01-02T02:13:00Z")),
                    sanction("JOAO", "LEO", "2027-01-01T20:10:00Z", None, Some("2027-01-01T23:10:00Z")),
                    sanction("DAVI", "LEO", "2027-01-01T20:40:00Z", None, Some("2027-01-01T21:58:00Z")),
                ],
                "bans": [
                    sanction("CAIO", "HUGO", "2027-01-01T18:00:00Z", Some("Ads in the chat"), None),
                    sanction("LIA", "LEO", "2026-12-10T18:00:00Z", None, None),
                ],
            })
        }
        _ => return None,
    };
    Some(all.to_string())
}

fn right_click(window: &AppWindow, what: &str) {
    let [x, y, wide, tall] = place(window, what);
    let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    let button = PointerEventButton::Right;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        window.window().dispatch_event(event);
    }
}

fn is_mine(window: &AppWindow, stage: &Stage, role: Role) {
    window.set_may_settings(role == Role::Owner);
    window.set_may_invite(role != Role::Member);
    stage.now.send_modify(|now| now.rooms[0].role = role);
}

/// To the end of the people's list.
fn scrolls(window: &AppWindow) {
    let [x, y, wide, tall] = place(window, "Gil");
    let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    window.window().dispatch_event(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -900.0,
    });
    window.window().dispatch_event(WindowEvent::PointerExited);
}

fn who(code: &str) -> Moderated {
    Moderated {
        code: code.into(),
        name: name(code).into(),
        initials: initials(&name(code)).into(),
        picture: Image::default(),
    }
}

#[test]
#[ignore = "needs a screen, and folders for the pictures and the faces"]
fn pictures_of_moderation() {
    stage(async |stage| {
        let only = crate::setting("XOVE_ONLY").unwrap_or_default();
        let window = stage.window.clone_strong();
        let hears = watch::channel(
            [("BIA", Part::Voice), ("BIA", Part::Screen), ("GIL", Part::Voice)]
                .map(|(code, part)| Sound::new(code, part))
                .into(),
        );
        let at = || (NOW.parse().unwrap(), 0);
        listen(
            &window,
            &stage.work,
            &stage.api,
            (stage.now.subscribe(), hears.1),
            &stage.toasts,
            Rc::new(at),
        );
        stage.answers();
        crate::room_settings::tests::listen(
            &window,
            &stage.work,
            &stage.api,
            stage.now.subscribe(),
            &stage.toasts,
        );
        window.set_mine(window.get_open_room());
        let goes = window.as_weak();
        window.on_go_home(move || goes.unwrap().set_open("".into()));
        let everyone = || now("BIA screen,LEO camera,RAFA screen", PEOPLE);
        for (size, wide, tall) in [("full-hd", 1920.0, 1080.0), ("smallest", 1280.0, 720.0)] {
            sized(&window, wide, tall);
            stage.begins(talks());
            for name in [
                "list",
                "hint",
                "away-pointed",
                "away-scrolled",
                "away-menu",
                "away-folded",
                "away-gliding",
                "menu",
                "menu-two",
                "menu-timed-out",
                "room-menu",
                "room-menu-admin",
                "stop-streams",
                "stop-some",
                "stop-none",
                "disconnect-people",
                "mic-off",
                "refused",
                "chat-menu",
                "time-out",
                "custom",
                "units",
                "wrong",
                "ban",
                "page",
                "mine",
                "mine-empty",
                "banned",
                "outside",
                "room-menu-member",
                "members-member",
                "members-moderator",
                "members-owner",
                "members-roles",
                "members-menu",
                "general-moderator",
                "general-owner",
            ] {
                if !only.is_empty() && !only.split(',').any(|one| one == name) {
                    continue;
                }
                window.window().dispatch_event(WindowEvent::PointerExited);
                wait(1100).await;
                let (asks, settings) = (Moderates::get(&window), RoomSettings::get(&window));
                let is_timed_out = |words: &str| {
                    Sharing::get(&window).set_timed_out(words.into());
                    Voice::get(&window).set_timed_out(words.into());
                };
                match name {
                    "hint" => stage.point("Nina"),
                    "away-pointed" => stage.point("Hana"),
                    "away-scrolled" => scrolls(&window),
                    "away-menu" => {
                        scrolls(&window);
                        wait(300).await;
                        right_click(&window, "Iris");
                    }
                    "away-folded" => press(&window, "Not here"),
                    "away-gliding" => {
                        let more: Vec<_> = PEOPLE.iter().copied().chain(["IRIS"]).collect();
                        let more = now("BIA screen,LEO camera,RAFA screen", &more);
                        stage.inside.show(&window, &more, &Pictures::default());
                        wait(90).await;
                        stage.save(&format!("{name}-{size}"));
                        stage.inside.show(&window, &everyone(), &Pictures::default());
                        continue;
                    }
                    "menu" => right_click(&window, "Bia, live"),
                    "menu-two" => {
                        let both = || now("BIA screen,BIA camera,LEO camera,RAFA screen", PEOPLE);
                        stage.now.send_modify(|now| now.room = both().room);
                        stage.inside.show(&window, &both(), &Pictures::default());
                        wait(300).await;
                        right_click(&window, "Bia, live");
                    }
                    "room-menu" => press(&window, "Sofá, room menu"),
                    "room-menu-admin" => {
                        let mut room = window.get_open_room();
                        room.admin = true;
                        window.set_open_room(room);
                        wait(300).await;
                        press(&window, "Sofá, room menu");
                    }
                    "stop-streams" | "stop-some" | "stop-none" | "disconnect-people" => {
                        let several = crate::Several::get(&window);
                        several.invoke_ask(name != "disconnect-people");
                        match name {
                            "stop-some" => several.invoke_turn("LEO".into()),
                            "stop-none" => several.invoke_turn_all(),
                            _ => {}
                        }
                    }
                    "mic-off" => stage.toasts.good("Gil's microphone is off for everyone"),
                    "refused" => {
                        stage.toasts.good("2 streams were stopped");
                        stage.toasts.bad("You can't stop the streams of Leo");
                    }
                    name if name.starts_with("members-") || name.starts_with("general-") => {
                        let role = match name {
                            "members-member" => Role::Member,
                            "members-moderator" | "general-moderator" => Role::Moderator,
                            _ => Role::Owner,
                        };
                        is_mine(&window, &stage, role);
                        window.invoke_open_settings();
                        settings.set_page(if name.starts_with("g") {
                            SettingsPage::General
                        } else {
                            SettingsPage::Members
                        });
                        wait(1200).await;
                        if name == "members-roles" {
                            press(&window, "Nina's role: Member");
                        } else if name == "members-menu" {
                            right_click(&window, "Nina");
                        }
                    }
                    "room-menu-member" => {
                        is_mine(&window, &stage, Role::Member);
                        wait(300).await;
                        press(&window, "Sofá, room menu");
                    }
                    "menu-timed-out" => right_click(&window, "Nina"),
                    "chat-menu" => {
                        stage.point("Gil: me");
                        wait(200).await;
                        press(&window, "More");
                    }
                    "ban" => asks.invoke_ask(crate::ModerateAsks::Ban, who("GIL")),
                    "time-out" | "custom" | "units" | "wrong" => {
                        asks.invoke_ask(crate::ModerateAsks::TimeOut, who("GIL"));
                        wait(500).await;
                        asks.set_ready(if name == "time-out" { 1 } else { 4 });
                        wait(400).await;
                        if name == "units" {
                            press(&window, "Of what");
                        } else if name == "wrong" {
                            asks.set_many(0);
                            asks.set_reason("a".repeat(201).into());
                        }
                    }
                    "page" => {
                        settings.set_page(SettingsPage::Bans);
                        Page::get(&window).invoke_read();
                    }
                    "mine" | "mine-empty" => {
                        stage.now.send_modify(|now| {
                            now.rooms[0].role = Role::Member;
                            now.rooms[0].time_out = Some(TimeOut {
                                until: "2027-01-01T22:13:00Z".parse().unwrap(),
                                reason: Some("Spoilers".into()),
                            });
                        });
                        is_timed_out(&mine(&stage.now.borrow(), at()));
                        if name == "mine-empty" {
                            stage.inside.show(&window, &now("", PEOPLE), &Pictures::default());
                        }
                    }
                    "banned" => {
                        let why = Banned {
                            reason: Some("Ads in the chat".into()),
                        };
                        gate::show_banned(&window, "SOFA", "Sofá", Image::default(), &why);
                    }
                    "outside" => {
                        let out = Now {
                            seat: xove_core::now::Seat::Out,
                            at: None,
                            wants: None,
                            ..everyone()
                        };
                        window.set_seated(false);
                        stage.inside.show(&window, &out, &Pictures::default());
                        stage.toasts.note("A moderator disconnected you");
                    }
                    _ => {}
                }
                wait(1200).await;
                stage.save(&format!("{name}-{size}"));
                asks.set_closes(asks.get_closes() + 1);
                let several = crate::Several::get(&window);
                several.set_closes(several.get_closes() + 1);
                let floating = crate::Floating::get(&window);
                floating.set_close_menu(floating.get_close_menu() + 1);
                settings.set_page(SettingsPage::None);
                Gate::get(&window).set_step(GateStep::None);
                window.set_open("SOFA".into());
                crate::Watching::get(&window).set_away_folded(false);
                window.set_seated(true);
                is_mine(&window, &stage, Role::Owner);
                is_timed_out("");
                stage.inside.show(&window, &everyone(), &Pictures::default());
                stage.now.send_modify(|now| {
                    now.rooms[0].time_out = None;
                    now.room = everyone().room;
                    now.rooms[0].role = Role::Owner;
                });
            }
        }
    });
}
