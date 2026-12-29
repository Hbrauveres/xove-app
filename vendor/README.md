# LiveKit's libraries, with our changes

Three of [LiveKit's Rust libraries](https://github.com/livekit/rust-sdks), as published, with these changes. Their licence is Apache 2.0, as they came.

| Library | Version |
| --- | --- |
| `livekit` | 0.15.0 |
| `libwebrtc` | 0.5.2 |
| `webrtc-sys` | 0.4.2 |

- **Received video is handed over still encoded**, so the graphics card decodes it (`libwebrtc`, `webrtc-sys`): LiveKit's open change [1515](https://github.com/livekit/rust-sdks/pull/1515) at `f9a4ee1`, brought onto these versions. Its own tests are left out: they don't link on Windows. LiveKit's quicker connection stays on.
- **How loud each sound is played** (`libwebrtc`, `webrtc-sys`): `RtcAudioTrack::set_volume`. WebRTC has it, and the Rust side didn't show it.
- **The first one is always on** (`livekit`): `src/rtc_engine/lk_runtime.rs`.

Their `Cargo.toml` files also have `warnings = "allow"`: what the compiler thinks of them isn't ours to fix.

`Cargo.toml` at the top uses these instead of the published ones. When LiveKit publishes the first change, this folder can go, once the volume has a way of its own.
