//! What the same piece does, and is called, in different screens of the app. Nothing is drawn.
use crate::{
    AppWindow, HomeAsk, RailRoom, RoomSettings, SettingsPage, Watching,
    rooms::tests::{press, window},
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery, mock_elapsed_time};
use slint::{ComponentHandle, Global, LogicalSize, ModelRc, VecModel, platform::WindowEvent};
use std::{collections::HashMap, time::Duration};
use xove_core::status::Video;

fn of(wide: f32, tall: f32) -> AppWindow {
    let window = window();
    window.set_me("Hugo".into());
    window.set_my_initials("HU".into());
    window.set_rooms(ModelRc::new(VecModel::from(vec![RailRoom {
        code: "SOFA".into(),
        name: "Sofá".into(),
        letters: "So".into(),
        ..RailRoom::default()
    }])));
    resize(&window, wide, tall);
    window
}

fn resize(window: &AppWindow, wide: f32, tall: f32) {
    let size = LogicalSize::new(wide, tall);
    window.window().set_size(size);
    window.window().dispatch_event(WindowEvent::Resized { size });
    settle();
}

fn settle() {
    (0..8).for_each(|_| mock_elapsed_time(Duration::from_millis(100)));
}

fn piece(window: &AppWindow, name: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(window, name)
        .next()
        .expect(name)
}

#[test]
#[ignore = "to fix: DESIGN-F1"]
fn a_slider_is_as_big_as_the_buttons_beside_it_at_the_smallest_window() {
    let window = of(1280.0, 720.0);
    press(&window, "Create a room");
    let shares = [(1280.0, 720.0), (1920.0, 1080.0)].map(|(wide, tall)| {
        resize(&window, wide, tall);
        piece(&window, "Zoom").size().height / piece(&window, "Zoom in").size().height
    });
    assert!((shares[0] - shares[1]).abs() < 0.05, "{shares:?}");
}

#[test]
#[ignore = "to fix: DESIGN-F17"]
fn no_two_buttons_of_home_have_the_same_spoken_name() {
    let window = of(1280.0, 720.0);
    let ask = |id: &str, name: &str| HomeAsk {
        id: id.into(),
        name: name.into(),
        room: "Sofá".into(),
        ..HomeAsk::default()
    };
    window.set_home_asks(ModelRc::new(VecModel::from(vec![
        ask("1", "Bia"),
        ask("2", "Leo"),
    ])));
    settle();
    let mut names: HashMap<String, usize> = HashMap::new();
    let buttons = ElementQuery::from_root(&window)
        .match_accessible_role(AccessibleRole::Button)
        .find_all();
    for button in buttons {
        *names
            .entry(button.accessible_label().unwrap_or_default().into())
            .or_default() += 1;
    }
    assert!(names.keys().any(|name| name.contains("Let in")), "{names:?}");
    let shared: Vec<_> = names.into_iter().filter(|(_, times)| *times > 1).collect();
    assert!(shared.is_empty(), "{shared:?}");
}

#[test]
fn every_button_of_home_has_a_spoken_name() {
    let window = of(1280.0, 720.0);
    let buttons = ElementQuery::from_root(&window)
        .match_accessible_role(AccessibleRole::Button)
        .find_all();
    assert!(buttons.len() > 5);
    let nameless: Vec<_> = buttons
        .iter()
        .filter(|button| button.accessible_label().unwrap_or_default().is_empty())
        .map(|button| (button.id(), button.absolute_position(), button.size()))
        .collect();
    assert!(nameless.is_empty(), "{nameless:?}");
}

#[test]
#[ignore = "to fix: DESIGN-F4"]
fn the_buttons_of_a_page_grow_with_the_window_as_its_words_do() {
    let window = of(1280.0, 720.0);
    window.set_open("SOFA".into());
    window.set_may_settings(true);
    window.set_may_invite(true);
    RoomSettings::get(&window).set_page(SettingsPage::Invites);
    let [small, large] = [(1280.0, 720.0), (1920.0, 1080.0)].map(|(wide, tall)| {
        resize(&window, wide, tall);
        piece(&window, "Create invite").size().height
    });
    assert!((large / small - 1.2).abs() < 0.03, "{small} {large}");
}

#[test]
#[ignore = "to fix: DESIGN-F7"]
fn a_video_that_cant_be_reached_is_said_without_the_programs_own_error() {
    let window = of(1280.0, 720.0);
    let why = "signal failure: ws failure: HTTP error: 503";
    crate::room::say_video(&window, &Video::NotReached(why.into()));
    let said = Watching::get(&window).get_problem();
    assert!(!said.is_empty() && !said.contains("signal failure"), "{said}");
}
