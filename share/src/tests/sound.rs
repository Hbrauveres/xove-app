//! What's recorded here is only this test's own programs, and they play only silence. The one sound that isn't, is made up,
//! goes from one end of a video server on this PC to the other, and is never played.
use super::{OTHERS, PLAYS, wait};
use crate::{
    Share,
    sound::{SOUND, listen::Listener, options, programs, with_com},
    sources::{Source, windows},
    testing::{
        friend::{Friend, join},
        quiet::Quiet,
    },
};
use futures_util::StreamExt;
use livekit::{
    track::{LocalAudioTrack, LocalTrack, TrackSource},
    webrtc::{
        audio_source::{AudioSourceOptions, RtcAudioSource, native::NativeAudioSource},
        audio_stream::native::NativeAudioStream,
    },
};
use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use xove_core::{
    sharing::{Choice, Limits, MAIN, Note},
    sound::{Beat, PART, RATE, Sound, Voice, mix},
};

#[test]
#[ignore = "needs a digital output, and plays silence"]
fn a_program_is_recorded_at_an_even_pace_and_one_that_ended_is_silent() {
    with_com();
    let own = std::process::id();
    let quiet = Quiet::play().expect("a digital output");
    wait("Windows knows that it plays", || {
        programs::playing().unwrap().contains(&own)
    });
    let from = Instant::now();
    let listener = Listener::start(own).unwrap();
    println!("it began in {:?}", from.elapsed());
    let came = |time: Duration| {
        let (from, mut all, mut voice) = (Instant::now(), 0, Voice::default());
        while from.elapsed() < time {
            std::thread::sleep(Duration::from_millis(5));
            let mut some = Voice::default();
            listener.read(&mut some).unwrap();
            all += some.waits();
            listener.read(&mut voice).unwrap();
            assert!(mix([&mut some]).iter().all(|one| *one == 0));
        }
        all
    };
    came(Duration::from_millis(500));
    let in_two = came(Duration::from_secs(2));
    println!("{in_two} moments in 2 s");
    assert!(
        in_two.abs_diff(2 * RATE as usize) < RATE as usize / 20,
        "{in_two}"
    );
    drop(quiet);
    came(Duration::from_millis(300));
    println!(
        "{} moments in 1 s, with nothing playing",
        came(Duration::from_secs(1))
    );
}

#[test]
fn every_program_is_known_with_who_opened_it() {
    let all = programs::all().unwrap();
    let own = all
        .iter()
        .find(|one| one.process.id == std::process::id())
        .unwrap();
    assert!(
        own.file.starts_with("xove_share") && own.process.parent != 0,
        "{own:?}"
    );
    assert_eq!(programs::apart().own, own.process.id);
}

/// How loud each side is, from the next second and a half on.
async fn loud(stream: &mut NativeAudioStream) -> [f64; 2] {
    let (from, mut sums, mut all) = (Instant::now(), [0.0; 2], 0.0);
    while from.elapsed() < Duration::from_millis(1500) {
        let frame = tokio::time::timeout(Duration::from_secs(10), stream.next());
        let frame = frame.await.expect("sound in ten seconds").expect("it ended");
        assert_eq!((frame.num_channels, frame.sample_rate), (2, RATE));
        for pair in frame.data.as_chunks::<2>().0 {
            (0..2).for_each(|side| sums[side] += f64::from(pair[side]).powi(2));
            all += 1.0;
        }
    }
    sums.map(|sum| (sum / all).sqrt())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a video server"]
async fn each_side_stays_on_its_side_all_the_way() {
    let (me, mut friend) = (join("ME", "I").await, join("FRIEND", "I").await);
    let out = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 2, 0);
    let track = LocalAudioTrack::create_audio_track(SOUND, RtcAudioSource::Native(out.clone()));
    let local = me.room.local_participant();
    let sent = local
        .publish_track(LocalTrack::Audio(track), options())
        .await
        .unwrap();
    assert_eq!(sent.source(), TrackSource::ScreenshareAudio);
    // A note at the left, and nothing at the right.
    std::thread::spawn(move || {
        let (from, mut beat, mut voice, mut at) = (Instant::now(), Beat::default(), Voice::default(), 0);
        while from.elapsed() < Duration::from_secs(20) {
            for _ in 0..beat.due(from.elapsed()) {
                voice.came((at..at + PART).map(|at| {
                    let turn = at as f32 * 440.0 / RATE as f32;
                    [(turn.fract() * std::f32::consts::TAU).sin() / 4.0, 0.0]
                }));
                at += PART;
                crate::sound::send(&out, mix([&mut voice]));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let mut stream = friend.listen(SOUND).await;
    loud(&mut stream).await;
    let [left, right] = loud(&mut stream).await;
    println!("left {left:.0}, right {right:.0}");
    // A quarter of the most, as the mean of a wave.
    assert!((left - 5792.0).abs() < 600.0, "{left}");
    assert!(right < left / 20.0, "{right}: both sides are the same");
}

/// Another program, with a window, that plays silence until it's let go of.
struct Other(Child);

impl Drop for Other {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk, a video server and a digital output, and plays silence"]
async fn a_windows_sound_goes_with_it_and_can_be_turned_off_and_on() {
    // This very test, started again by itself: nothing is trusted because of its path.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let mut other = Command::new(std::env::current_exe().unwrap());
    other
        .args(["--exact", "tests::other_program", "--ignored"])
        .env(OTHERS, "Xovê's test that plays silence")
        .env(PLAYS, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    let other = Other(other.spawn().unwrap());
    let process = other.0.id();
    let its = || {
        windows(None)
            .into_iter()
            .find(|one| one.id.process() == Some(process))
    };
    wait("its window", || its().is_some());
    let source = Source::Window(its().unwrap().id);

    let (me, mut friend) = (join("ME", "I").await, join("FRIEND", "I").await);
    let share = Share::start(source, Choice::default(), Limits::default())
        .await
        .unwrap();
    let sound = Sound::default();
    share.hear(sound);
    share.publish(&me.room).await.unwrap();
    let mut stream = friend.listen(SOUND).await;
    assert_eq!(loud(&mut stream).await, [0.0; 2]);
    let report = share.report();
    println!("{}", report.line());
    assert_eq!((report.sound, &report.notes[..]), (Some(1), &[][..]));

    let is_there = |friend: &Friend| {
        let people = friend.room.remote_participants();
        let names = people
            .values()
            .flat_map(|one| one.track_publications().into_values());
        let names: Vec<_> = names.map(|one| one.name()).collect();
        (
            names.contains(&MAIN.to_owned()),
            names.contains(&SOUND.to_owned()),
        )
    };
    share.hear(Sound { on: false, ..sound });
    share.publish_sound(&me.room).await.unwrap();
    wait("only the picture is left", || is_there(&friend) == (true, false));
    assert_eq!(share.report().sound, None);
    share.hear(sound);
    share.publish_sound(&me.room).await.unwrap();
    wait("both are there again", || is_there(&friend) == (true, true));
    assert_eq!(loud(&mut friend.listen(SOUND).await).await, [0.0; 2]);
    assert_eq!(share.report().sound, Some(1));

    // A window of this program: as Xovê's own, it's never recorded.
    let own = crate::testing::window::TestWindow::open(300, 200);
    share.show(own.source()).await.unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let report = share.report();
    assert_eq!(report.sound, Some(0));
    assert!(
        !report
            .notes
            .iter()
            .any(|note| matches!(note, Note::NoSound { .. }))
    );
    share.unpublish(&me.room).await;
    wait("nothing is left", || is_there(&friend) == (false, false));
}
