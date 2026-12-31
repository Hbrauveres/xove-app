//! The microphones of this PC, and how a voice is sent. Nothing here opens one: that's in `capture.rs`, behind a press.
use livekit::{
    PlatformAudio, RecordingDeviceId, RecordingDeviceInfo,
    options::{AudioEncoding, TrackPublishOptions},
    track::TrackSource,
};
use windows::{
    Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus},
    core::h,
};
use xove_core::voice::Speaks;

/// The track's name. Whoever gets it knows it by its kind, a microphone.
pub const VOICE: &str = "voice";
/// Clear speech in one channel. Silence takes almost nothing.
const BITS: u64 = 48_000;

/// One of this PC's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub name: String,
}

/// Why the microphone isn't open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotOpen {
    NoneThere,
    /// In Windows' own settings.
    Blocked,
    /// In Windows' words, for the log.
    Failed(String),
}

/// All there are, and the one that `chosen` comes to now. They're only named.
pub fn microphones(chosen: Option<&str>) -> (Vec<Listed>, Option<String>) {
    let Ok(audio) = PlatformAudio::new() else {
        return (Vec::new(), None);
    };
    let all = listed(&audio);
    let default = audio.default_recording_device();
    let now = which(&all, default.as_ref().map(RecordingDeviceId::as_str), chosen).map(str::to_owned);
    (all, now)
}

fn listed(audio: &PlatformAudio) -> Vec<Listed> {
    let one = |one: RecordingDeviceInfo| Listed {
        id: one.id.as_str().into(),
        name: one.name,
    };
    audio.recording_devices().map(one).collect()
}

pub(crate) fn wanted(audio: &PlatformAudio, speaks: &Speaks) -> Option<RecordingDeviceId> {
    let (all, default) = (listed(audio), audio.default_recording_device());
    let default = default.as_ref().map(RecordingDeviceId::as_str);
    let now = which(&all, default, speaks.microphone.as_deref())?;
    let mut ids = audio.recording_devices().map(|one| one.id);
    ids.find(|id| id.as_str() == now)
}

/// The chosen one while it's there, and otherwise the one Windows has for conversations.
fn which<'a>(all: &'a [Listed], default: Option<&str>, chosen: Option<&str>) -> Option<&'a str> {
    let there = |id: Option<&str>| all.iter().find(|one| Some(one.id.as_str()) == id);
    let now = there(chosen).or_else(|| there(default)).or(all.first());
    now.map(|one| one.id.as_str())
}

/// The person, or whoever looks after this PC, keeps programs away from the microphone. A Windows that can't tell doesn't.
pub(crate) fn is_blocked() -> bool {
    let status = AppCapability::Create(h!("microphone")).and_then(|microphone| microphone.CheckAccess());
    matches!(
        status,
        Ok(AppCapabilityAccessStatus::DeniedByUser | AppCapabilityAccessStatus::DeniedBySystem)
    )
}

/// As a voice, which every Xovê plays as one.
pub fn options() -> TrackPublishOptions {
    TrackPublishOptions {
        source: TrackSource::Microphone,
        audio_encoding: Some(AudioEncoding { max_bitrate: BITS }),
        // Nothing is sent while I'm quiet, and each part goes twice, so one that's lost isn't missed.
        dtx: true,
        red: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_one_is_used_while_its_there_and_then_the_one_windows_has() {
        let all = ["desk", "headset"].map(|id| Listed {
            id: id.into(),
            name: id.to_uppercase(),
        });
        for (chosen, default, now) in [
            (None, Some("headset"), Some("headset")),
            (Some("desk"), Some("headset"), Some("desk")),
            (Some("unplugged"), Some("headset"), Some("headset")),
            (None, None, Some("desk")),
        ] {
            assert_eq!(which(&all, default, chosen), now, "{chosen:?} {default:?}");
        }
        assert_eq!(which(&[], Some("desk"), None), None);
    }

    #[test]
    fn a_voice_is_sent_as_the_microphone_every_viewer_plays() {
        let options = options();
        assert_eq!(options.source, TrackSource::Microphone);
        assert!(options.dtx && options.red);
    }
}
