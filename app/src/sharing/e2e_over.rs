//! My controls in both windows, Xovê's own and the one over the other programs: the same state, and the same desks.
use super::*;
use crate::{
    MicStand, MyCamera, OverWindow, Voice,
    made_up::{self, until},
};
use std::cell::Cell;
use xove_core::sharing::Choice;
use xove_share::testing::camera::MadeUp;

/// Run by `made_up`, with the windows alive.
pub fn both_windows_say_the_same_and_ask_the_same_desks() {
    let work = tokio::runtime::Runtime::new().unwrap();
    let window = AppWindow::new().unwrap();
    let over = OverWindow::new().unwrap();
    let gate = Rc::new(Gate::of_a_test());
    let voice::MadeUp {
        buttons,
        stands: speaks,
        asked: mut voice_asked,
        kept: _kept,
    } = voice::MadeUp::new(work.handle(), gate.clone());
    let (films, filmed) = watch::channel(Stand::Not);
    let (shares, shared) = watch::channel(Stand::Not);
    let (_joined, joined) = watch::channel(None);
    let (asks, mut film_asked) = mpsc::unbounded_channel();
    let cameras = MadeUp::with(&["Desk camera"]);
    let camera = Rc::new(camera::Desk {
        gate: gate.clone(),
        news: watch::channel(Now::default()).1,
        asks,
        file: None,
        cameras: cameras.clone(),
        work: work.handle().clone(),
        on: Cell::default(),
        sends: watch::channel(Sending::default()).0,
    });
    let (asks, mut share_asked) = mpsc::unbounded_channel();
    let screen = Rc::new(Desk::new(
        gate,
        watch::channel(Now::default()).1,
        asks,
        None,
        Arc::new(|| None),
    ));
    // Xovê's own, as `connect` does it.
    buttons.are_also_in(&window);
    camera.listen(&window);
    let here = window.as_weak();
    follow(filmed.clone(), move |stand| {
        camera::says(&here.unwrap(), stand);
    });
    screen.listen(&window);
    let here = window.as_weak();
    follow(shared.clone(), move |stand| show(&here.unwrap(), stand));
    Sharing::get(&window).on_opened(|| panic!("that one is Xovê's own, for a press in Xovê"));
    let controls = Controls {
        preview: super::Preview::kept_in(None),
        window: window.as_weak(),
        voice: buttons,
        camera,
        films: filmed,
        screen: screen.clone(),
        shares: shared,
        joined,
    };
    controls.are_also_in(&over, || true);
    // A test never looks at this PC's windows, which the real one would.
    thread_local!(static OPENED: Cell<u32> = const { Cell::new(0) });
    let there = Rc::new(Cell::new(false));
    let is_there = there.clone();
    screen.listen_over(
        &over,
        window.as_weak(),
        move || is_there.get(),
        |_, _| {
            OPENED.set(OPENED.get() + 1);
        },
    );

    made_up::run(async move {
        let _kept = (work, controls);
        let (mine, its) = (Voice::get(&window), Voice::get(&over));
        for stand in [voice::Stand::Starting, voice::Stand::On, voice::Stand::Off] {
            speaks.send_replace(stand);
            let is = match stand {
                voice::Stand::Off => MicStand::Off,
                voice::Stand::Starting => MicStand::Starting,
                voice::Stand::On => MicStand::On,
            };
            until("both microphones", || mine.get_mic() == is && its.get_mic() == is).await;
        }
        let live = Stand::Live(
            Source::Camera(xove_share::CameraId(1)),
            Choice::default(),
            Sound::off(),
        );
        let (my_camera, its_camera) = (MyCamera::get(&window), MyCamera::get(&over));
        let (my_share, its_share) = (Sharing::get(&window), Sharing::get(&over));
        for (stand, is) in [
            (Stand::Starting, SharingStand::Starting),
            (live, SharingStand::Live),
            (Stand::Not, SharingStand::None),
        ] {
            films.send_replace(stand.clone());
            until("both cameras", || {
                my_camera.get_stand() == is && its_camera.get_stand() == is
            })
            .await;
            shares.send_replace(stand);
            until("both shares", || {
                my_share.get_stand() == is && its_share.get_stand() == is
            })
            .await;
        }

        // Each window's button asks the same desk for the same thing.
        for voice in [&mine, &its] {
            voice.invoke_speak(true);
            assert!(matches!(voice_asked.try_recv(), Ok(voice::Ask::On(_))));
            voice.invoke_speak(false);
            assert!(matches!(voice_asked.try_recv(), Ok(voice::Ask::Off)));
        }
        for camera in [&my_camera, &its_camera] {
            camera.invoke_turn_on();
            assert!(matches!(film_asked.try_recv(), Ok(Ask::Film(..))));
            camera.invoke_turn_off();
            assert!(matches!(film_asked.try_recv(), Ok(Ask::Stop)));
        }
        for sharing in [&my_share, &its_share] {
            sharing.invoke_stop();
            assert!(matches!(share_asked.try_recv(), Ok(Ask::Stop)));
        }
        assert_eq!(cameras.opened(), 0, "that's the other side's");

        // The picker is Xovê's own: with Xovê not on its room there's none.
        its_share.invoke_choose();
        made_up::pause().await;
        assert_eq!((OPENED.get(), my_share.get_brought()), (0, 0));
        there.set(true);
        its_share.invoke_choose();
        until("the picker was asked for", || my_share.get_brought() == 1).await;
        assert_eq!((OPENED.get(), my_share.get_asked()), (1, 0));
        assert!(share_asked.try_recv().is_err(), "nothing is shared by that");
        // Nor is the page of its sound there without a share, or without Xovê.
        its_share.invoke_open_sound();
        made_up::pause().await;
        assert_eq!(my_share.get_sound_page(), 0);
        let source = Source::Screen(ScreenId(1));
        screen.shows(&window, &Stand::Live(source, Choice::default(), Sound::default()));
        there.set(false);
        its_share.invoke_open_sound();
        made_up::pause().await;
        assert_eq!(my_share.get_sound_page(), 0);
        there.set(true);
        its_share.invoke_open_sound();
        until("its page was asked for", || my_share.get_sound_page() == 1).await;
        assert_eq!((OPENED.get(), my_share.get_brought()), (1, 1), "not the picker");
        assert!(share_asked.try_recv().is_err(), "and it changes nothing");
    });
}
