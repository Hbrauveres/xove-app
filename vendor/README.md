# LiveKit's libraries, with our changes

Three of [LiveKit's Rust libraries](https://github.com/livekit/rust-sdks), as published, with these changes.

| Library | Version |
| --- | --- |
| `livekit` | 0.15.0 |
| `libwebrtc` | 0.5.2 |
| `webrtc-sys` | 0.4.2 |

- **Received video is handed over still encoded**, so the graphics card decodes it (`libwebrtc`, `webrtc-sys`): LiveKit's open change [1515](https://github.com/livekit/rust-sdks/pull/1515) at `f9a4ee1`, brought onto these versions. Its own tests are left out: they don't link on Windows. LiveKit's quicker connection stays on.
- **How loud each sound is played** (`libwebrtc`, `webrtc-sys`): `RtcAudioTrack::set_volume`. WebRTC has it, and the Rust side didn't show it.
- **A stereo sound is sent as stereo** (`livekit`): `src/room/participant/local_participant.rs` says so to the server, as the JavaScript library does.
- **A size is worked out as a size** (`webrtc-sys`): `src/vaapi/vaapi_h264_encoder_wrapper.cpp`, which only Linux builds. CodeQL found it.
- **Hearing a room never opens the microphone** (`livekit`): `src/platform_audio/mod.rs` leaves recording off until `allow_recording` says otherwise. The same file names the microphone Windows has for conversations, and moves what's heard to another output without touching the microphone.
- **Other programs stay as loud as they are** (`webrtc-sys`): `src/adm_proxy.cpp` opens the output of conversations by its place in the list. Windows lowers the others for one that's opened as a conversation.
- **Echo is taken out by WebRTC** (`webrtc-sys`): the same file leaves Windows' own way out.
- **The first one is always on** (`livekit`): `src/rtc_engine/lk_runtime.rs`.

Their `Cargo.toml` files also have `warnings = "allow"`: what the compiler thinks of them isn't ours to fix.

**Licence:** Apache 2.0, LiveKit's. Each folder has its `LICENSE` and `NOTICE`, from LiveKit's repository at the commit these versions were published from ([`3e9c6ef`](https://github.com/livekit/rust-sdks/tree/3e9c6ef26537d11623a56729ffb56f42cccfe2a0)): the published packages come without them. What others wrote keeps its own notices, in `webrtc-sys/NOTICE.md` and in the files themselves. Every file we changed or added says so in its first line.

- **WebRTC's own files** (`webrtc-sys/test/`) point to a `LICENSE` and a `PATENTS` that the published package leaves out. They're beside them, as `WEBRTC-…`, from the version it's built with (`m150_release`).
- **Eight of NVIDIA's sample files are left out** (of `webrtc-sys/src/nvidia/NvCodec`): they have NVIDIA's own terms, and not Apache 2.0. Only a Linux build with NVIDIA's CUDA uses them, and Xovê is built on Windows. The three headers that stay have an open licence, written in each.

`Cargo.toml` at the top uses these instead of the published ones. When LiveKit publishes the first change, this folder can go, once the volume has a way of its own.
