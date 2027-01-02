//! A restricted room as it's really drawn, for each of its people and for someone outside. It needs a screen, so it only
//! runs by hand. The window stays under every other one.
use super::{
    tests::{at, kept},
    *,
};
use crate::{
    AppWindow, Gate, GateStep, HomeAsk, Invites, RoomSettings, SettingsPage, Sharing, gate,
    pictures::Pictures,
    room::{
        chat::drawn::{Stage, sized, stage, talks, wait},
        tests::now as room_of,
    },
    rooms::tests::press,
};
use slint::{ComponentHandle, Global, Image, ModelRc, VecModel};
use xove_core::{now::Seat, rooms::Role};

const PEOPLE: &[&str] = &["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
const WHY: &str = "Streaming a film that isn't theirs";
const UNTIL: &str = "2027-01-08T21:13:00Z";

/// What of it, and whose eyes.
const ALL: &[(&str, &str)] = &[
    ("sharing", "member"),
    ("sharing", "owner"),
    ("people", "member"),
    ("people", "moderator"),
    ("people", "owner"),
    ("people", "folded"),
    ("people", "outside"),
    ("closed", "member"),
    ("closed", "moderator"),
    ("closed", "owner"),
    ("closed", "admin"),
    ("people", "menu"),
    ("closed", "menu"),
    ("people", "invites"),
    ("people", "link"),
    ("closed", "link"),
    ("deleted", "card"),
    ("given", "others"),
    ("given", "owner"),
    ("restricted", "toast"),
];

fn is_kept(stage: &Stage, what: &str, who: &str) {
    let window = &stage.window;
    let owner = ["owner", "menu", "invites", "admin"].contains(&who);
    window.set_may_settings(owner);
    window.set_may_invite(owner || who == "moderator");
    let one = ["sharing", "people", "closed"]
        .contains(&what)
        .then(|| kept(what, Some(UNTIL), Some(WHY)));
    let plain = RailRoom {
        code: "SOFA".into(),
        name: "Sofá".into(),
        letters: "So".into(),
        admin: who == "admin",
        live: what != "closed",
        people: if what == "closed" { 0 } else { 7 },
        ..RailRoom::default()
    };
    let row = shown(plain, one.as_ref(), at());
    window.set_open_room(row.clone());
    window.set_rooms(ModelRc::new(VecModel::from(vec![row.clone()])));
    let mut now = room_of(
        if what == "sharing" {
            ""
        } else {
            "BIA screen,LEO camera,RAFA screen"
        },
        PEOPLE,
    );
    now.rooms[0].role = if owner { Role::Owner } else { Role::Member };
    now.rooms[0].restriction = one.clone();
    let is_out = ["link", "card"].contains(&who);
    if is_out {
        // It isn't one of mine.
        let others = ["Friday games", "Movies"].map(|name| RailRoom {
            code: name.into(),
            name: name.into(),
            letters: name[..2].into(),
            ..RailRoom::default()
        });
        window.set_rooms(ModelRc::new(VecModel::from(others.to_vec())));
    }
    if what == "closed" || who == "outside" || is_out {
        (now.seat, now.at, now.wants, now.room) = (Seat::Out, None, None, None);
    }
    let seated = now.seat == Seat::In;
    window.set_seated(seated);
    window.set_in_room(if seated { "SOFA" } else { "" }.into());
    let says = if what == "sharing" {
        row.kept_says
    } else {
        "".into()
    };
    Sharing::get(window).set_no_sharing(says);
    stage.inside.show(window, &now, &Pictures::default());
}

fn goes(window: &AppWindow, page: SettingsPage) {
    window.set_open("SOFA".into());
    RoomSettings::get(window).set_page(page);
}

#[test]
#[ignore = "needs a screen, and folders for the pictures and the faces"]
fn pictures_of_a_restricted_room() {
    stage(async |stage| {
        let only = crate::setting("XOVE_ONLY").unwrap_or_default();
        let window = stage.window.clone_strong();
        stage.answers();
        let gate = Gate::get(&window);
        let home = window.as_weak();
        window.on_go_home(move || home.unwrap().set_open("".into()));
        for (size, wide, tall) in [("1080", 1920.0, 1080.0), ("720", 1280.0, 720.0)] {
            sized(&window, wide, tall);
            stage.begins(talks());
            for (what, who) in ALL {
                let name = format!("{what}-{who}");
                if !only.is_empty() && !only.split(',').any(|one| one == name) {
                    continue;
                }
                is_kept(&stage, what, who);
                wait(900).await;
                match *who {
                    "menu" | "admin" => press(&window, "Sofá, room menu"),
                    "folded" => press(&window, "Hide the names"),
                    "invites" => {
                        crate::invites::tests::sample(&window, true, None);
                        Invites::get(&window).set_known(true);
                        let ask = HomeAsk {
                            id: "1".into(),
                            name: "Júlia Prado".into(),
                            initials: "JP".into(),
                            room: "Sofá".into(),
                            shut: true,
                            ..Default::default()
                        };
                        window.set_home_asks(ModelRc::new(VecModel::from(vec![ask])));
                        goes(&window, SettingsPage::Invites);
                    }
                    "link" => {
                        gate.set_name("Sofá".into());
                        gate.set_letters("So".into());
                        gate.set_closed(*what == "closed");
                        gate.set_why(until(&kept(what, Some(UNTIL), None), at()).into());
                        window.invoke_go_to_gate(GateStep::Restricted);
                    }
                    "card" => gate::show_deleted(&window, "SOFA", "Sofá", Image::default()),
                    "others" => stage.toasts.warning("A Xovê admin made Leo the owner of Sofá"),
                    "owner" if *what == "given" => {
                        stage
                            .toasts
                            .warning("A Xovê admin transferred Sofá to Leo. You are now a member");
                    }
                    "toast" => stage.toasts.warning("A Xovê admin restricted Sofá"),
                    _ => {}
                }
                wait(1300).await;
                stage.save(&format!("{name}-{size}"));
                if *who == "folded" {
                    press(&window, "Show the names");
                }
                crate::Toasts::get(&window).invoke_dismiss();
                let floats = crate::Floating::get(&window);
                floats.set_close_menu(floats.get_close_menu() + 1);
                gate.set_step(GateStep::None);
                window.set_home_asks(ModelRc::default());
                goes(&window, SettingsPage::None);
                wait(500).await;
            }
        }
    });
}
