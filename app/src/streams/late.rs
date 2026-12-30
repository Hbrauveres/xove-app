//! Who begins to watch just after a whole picture went by. The sender and the one who watches are both here, connected as
//! two friends are, and nothing leaves this PC. By hand, the same goes through a real video server.
use super::{
    Feeds,
    decoder::{Codec, Decoder, tests::sample},
    feed::{decode, decode_as},
};
use livekit::webrtc::{
    MediaType,
    media_stream_track::MediaStreamTrack,
    peer_connection::{AnswerOptions, OfferOptions, PeerConnection},
    peer_connection_factory::{
        PeerConnectionFactory, RtcConfiguration, VideoDecoderBackend, native::PeerConnectionFactoryExt,
    },
    rtp_sender::VideoEncoderBackend as Encoder,
    rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit},
    video_frame::{EncodedFrameType, EncodedVideoCodec, EncodedVideoFrame},
    video_source::{RtcVideoSource, VideoResolution, native::NativeVideoSource},
};
use livekit::{
    Room, RoomEvent, RoomOptions,
    options::{TrackPublishOptions, VideoCodec, VideoEncoderBackend},
    track::{LocalTrack, LocalVideoTrack, RemoteTrack, TrackSource},
};
use std::time::Duration;
use tokio::{
    sync::mpsc::unbounded_channel,
    time::{Instant, sleep, timeout},
};
use xove_core::{room::Kind, view::Which};

const SIZE: VideoResolution = VideoResolution {
    width: 320,
    height: 180,
};
const BETWEEN: Duration = Duration::from_millis(33);
const LONG: Duration = Duration::from_secs(10);

/// Each one hears where the other can be reached.
async fn connect(sends: &PeerConnection, watches: &PeerConnection) {
    for (from, to) in [(sends, watches), (watches, sends)] {
        let (tell, mut told) = unbounded_channel();
        from.on_ice_candidate(Some(Box::new(move |way| {
            let _ = tell.send(way);
        })));
        let to = to.clone();
        tokio::spawn(async move {
            while let Some(way) = told.recv().await {
                let _ = to.add_ice_candidate(way).await;
            }
        });
    }
    let options = OfferOptions {
        offer_to_receive_video: Some(true),
        ..Default::default()
    };
    let offer = sends.create_offer(options).await.unwrap();
    sends.set_local_description(offer.clone()).await.unwrap();
    watches.set_remote_description(offer).await.unwrap();
    let answer = watches.create_answer(AnswerOptions::default()).await.unwrap();
    watches.set_local_description(answer.clone()).await.unwrap();
    sends.set_remote_description(answer).await.unwrap();
}

/// The first of the pictures is whole.
fn send(source: &NativeVideoSource, pictures: &[Vec<u8>], at: usize) {
    source.capture_encoded_frame(&EncodedVideoFrame {
        codec: EncodedVideoCodec::VP9,
        payload: &pictures[at],
        timestamp_us: 0,
        frame_type: if at == 0 {
            EncodedFrameType::Key
        } else {
            EncodedFrameType::Delta
        },
        resolution: SIZE,
        frame_metadata: None,
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_picture_is_asked_for_again_when_the_first_time_is_lost() {
    // It's the Store's, and not on every computer.
    if let Err(error) = Decoder::new(None, Codec::Vp9, [SIZE.width, SIZE.height]) {
        println!("no VP9 here: {error}");
        return;
    }
    let sending = PeerConnectionFactory::default();
    let watching = PeerConnectionFactory::with_video_decoder_backend(VideoDecoderBackend::PassThrough);
    let sends = sending
        .create_peer_connection(RtcConfiguration::default())
        .unwrap();
    let watches = watching
        .create_peer_connection(RtcConfiguration::default())
        .unwrap();
    let source = NativeVideoSource::new_encoded(SIZE);
    let track = sending.create_video_track("screen", source.clone());
    let way = sends
        .add_transceiver(
            MediaStreamTrack::Video(track),
            RtpTransceiverInit {
                direction: RtpTransceiverDirection::SendOnly,
                stream_ids: vec!["screen".into()],
                send_encodings: vec![],
            },
        )
        .unwrap();
    way.sender().set_video_encoder_backend(Encoder::PreEncoded);
    let mut kinds = sending.get_rtp_sender_capabilities(MediaType::Video).codecs;
    kinds.retain(|kind| kind.mime_type.eq_ignore_ascii_case("video/VP9"));
    way.set_codec_preferences(kinds).unwrap();
    let (tell, mut told) = unbounded_channel();
    watches.on_track(Some(Box::new(move |event| {
        let _ = tell.send(event.track);
    })));
    connect(&sends, &watches).await;
    let Ok(Some(MediaStreamTrack::Video(track))) = timeout(LONG, told.recv()).await else {
        panic!("it never came");
    };

    let pictures = sample(Codec::Vp9);
    let send = |at: usize| send(&source, &pictures, at);
    // Whole ones go by until the two are connected, with nobody here listening yet.
    // How many came, and how many of them went through the decoder.
    let received = async || {
        let stats = watches.get_stats().await.unwrap();
        let videos = stats.iter().filter_map(|one| match one {
            livekit::webrtc::stats::RtcStats::InboundRtp(video) => Some(&video.inbound),
            _ => None,
        });
        videos.fold([0, 0], |[came, decoded], one| {
            let through = u64::from(one.frames_decoded + one.frames_dropped);
            [came + one.frames_received, decoded + through]
        })
    };
    let end = Instant::now() + LONG;
    while received().await[1] == 0 {
        assert!(Instant::now() < end, "they never connected");
        send(0);
        sleep(BETWEEN).await;
    }
    // One of them may still be on its way, however busy the PC is.
    // A picture that isn't whole yet isn't counted, so only a long silence says that the last one came.
    let (mut before, mut silent) = ([0, 0], 0);
    while silent < 6 {
        assert!(Instant::now() < end, "they never stop coming");
        sleep(Duration::from_millis(250)).await;
        let now = received().await;
        silent = if now == before && now[1] == now[0] {
            silent + 1
        } else {
            0
        };
        before = now;
    }
    while source.take_keyframe_request() {}

    let feeds = Feeds::default();
    let bia = Which::new("BIA", Kind::Screen);
    let _decoding = decode_as(&feeds, bia.clone(), "screen".into(), track, true).unwrap();
    let mut asked = 0;
    let end = Instant::now() + LONG;
    let mut at = 1;
    while !feeds.has_new(&bia) {
        assert!(
            Instant::now() < end,
            "nothing shows, and it was asked for {asked} times"
        );
        if source.take_keyframe_request() {
            asked += 1;
            // The video server loses the first one.
            if asked > 1 {
                at = 0;
            }
        }
        send(at);
        at = at % (pictures.len() - 1) + 1;
        sleep(BETWEEN).await;
    }
    assert!(asked > 1, "it showed before it was asked for again");
    assert_eq!(feeds.size(&bia), Some([SIZE.width, SIZE.height]));
    for one in [&sends, &watches] {
        one.on_ice_candidate(None);
        one.on_track(None);
        one.close();
    }
}

/// Someone shares with `XOVE_LIVEKIT_SENDER`, and sends a whole picture only when the server asks for one. With
/// `XOVE_LIVEKIT_TOKEN` I join again and again, and begin to look a little after the stream came.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a video server"]
async fn whoever_looks_late_sees_the_stream_of_a_real_video_server() {
    let setting = |name| crate::setting(name).expect(name);
    let address = setting("XOVE_LIVEKIT_URL");
    let (sends, _news) = Room::connect(&address, &setting("XOVE_LIVEKIT_SENDER"), RoomOptions::default())
        .await
        .unwrap();
    let source = NativeVideoSource::new_encoded(SIZE);
    let track = LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source.clone()));
    let options = TrackPublishOptions {
        video_codec: VideoCodec::VP9,
        video_encoder: VideoEncoderBackend::PreEncoded,
        simulcast: false,
        source: TrackSource::Screenshare,
        ..Default::default()
    };
    let me = sends.local_participant();
    me.publish_track(LocalTrack::Video(track), options).await.unwrap();
    let sharing = tokio::spawn(async move {
        let pictures = sample(Codec::Vp9);
        let mut at = 0;
        loop {
            if source.take_keyframe_request() {
                at = 0;
            }
            send(&source, &pictures, at);
            at = at % (pictures.len() - 1) + 1;
            sleep(BETWEEN).await;
        }
    });
    let mut longest = Duration::ZERO;
    for late in (0..10).map(|times| Duration::from_millis(100 * times)) {
        let (watches, mut news) =
            Room::connect(&address, &setting("XOVE_LIVEKIT_TOKEN"), RoomOptions::default())
                .await
                .unwrap();
        let track = loop {
            if let RoomEvent::TrackSubscribed {
                track: RemoteTrack::Video(track),
                ..
            } = timeout(LONG, news.recv()).await.unwrap().unwrap()
            {
                break track;
            }
        };
        sleep(late).await;
        let (feeds, bia) = (Feeds::default(), Which::new("BIA", Kind::Screen));
        let from = Instant::now();
        let _decoding = decode(&feeds, bia.clone(), track, true).unwrap();
        while !feeds.has_new(&bia) && from.elapsed() < LONG {
            sleep(Duration::from_millis(10)).await;
        }
        let took = from.elapsed();
        println!(
            "{} ms late: it showed after {} ms",
            late.as_millis(),
            took.as_millis()
        );
        longest = longest.max(took);
        watches.close().await.unwrap();
    }
    sharing.abort();
    sends.close().await.unwrap();
    assert!(longest < LONG, "it never showed");
}
