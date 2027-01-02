# Getting started

The app runs on Windows, and everything else (this source, the API, the video server) sits in WSL on the same PC. You work in a WSL terminal; `run` does the Windows side.

## Prerequisites

| Where | What | Why |
| --- | --- | --- |
| Windows 11 with WSL 2 | A Linux distribution, with `git`, `rsync` and Python 3 | The source, `run` and the test token |
| Windows | [Visual Studio's Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), with "Desktop development with C++" | LiveKit's video library is linked with them |
| Windows | [Rust](https://rustup.rs), the default `x86_64-pc-windows-msvc` | Builds the app. The version is in `rust-toolchain.toml`; the first `./run` installs it by itself |
| Windows | Docker Desktop, with its WSL integration on | The video server, and the API's database |

## Open the app

```bash
git clone https://github.com/Hbrauveres/xove-app.git
cd xove-app
./run
```

`run` copies the source to `%LOCALAPPDATA%\xove-app-build` on Windows and builds it there, because Windows is slow on WSL's disk. The first build downloads LiveKit's video library and takes several minutes; later ones take seconds. What `./run` opens is built with fast libraries (the `look` profile in `Cargo.toml`), or what moves would stutter; the tests and checks use the usual build, so the first time each takes its own few minutes. Exit Xovê from its icon in the tray before running it again, as its × only hides it: Windows can't replace a program that's open, and a second Xovê for the same API only brings the first one to the front.

The window opens where it was closed. That's remembered in `%LOCALAPPDATA%\Xove\<the API's name>\window.json`; delete it to open as the first time. What the cog at the top sets is in `settings.json` beside it, the multi-view chosen in each room in `multi-view.json`, what "This computer" sets in `tray.json`, and what "Notifications" sets in `notifications.json`. **F11** fills the screen, and F11 or Escape goes back.

It says "Connection lost", and tries again by itself. The terminal prints the same lines as they change. Next, give it something to reach.

## See the buttons, fields and icons

```bash
./run pieces
```

It opens a page with every piece the app's screens are made of. It needs no API, no video server and no internet. `./run pieces --measure` fills the screen for about 12 seconds and says how fast the first screens' background is drawn. What they are and their rules: [How it looks](design.md).

## The API and the video server

Run both as [`xove-api`'s Getting started](https://github.com/Hbrauveres/xove-api/blob/main/docs/getting-started.md) says: steps 1 to 3 for the API, step 4 for the video server. Give the API one more setting, `XOVE_APP_LINK=xove-dev`: the link that its last page opens, which is this app's when the API is on this PC. The window finds the API by itself, within 30 seconds or when you press **Retry now**, and asks you to sign in.

## Sign in

Press **Continue with Google**. Your browser opens; sign in there, and allow it to open Xovê. The app stays signed in, also after you close it, until you sign out.

The browser goes straight to the API, so the API's Google client must allow `http://localhost:8080/api/login/oauth2/code/google` as a redirect address. Without it, Google says `redirect_uri_mismatch`.

To use the API of another place, say where it is: `XOVE_API_URL=https://… ./run`. The app keeps its session and settings apart for each one, and answers to that API's own link: `xove-dev` for this PC, `xove-stage` for a name that starts with `stage.`, `xove` for any other.

A link to an invite or a room opens this app too, from the API's own address: `http://localhost:8080/i/K7Q2-PX9M`.

Nothing opens at the end? The API has another link: check `XOVE_APP_LINK`. The app that opens is the last one you ran.

The window then shows your rooms. Choosing one takes a seat, joins its video, and shows who is here and what they share. These rooms are the app's: the web app doesn't show them. One account is in one room once, so another Xovê of yours that enters takes this one's place. Use a second account to see someone else arrive.

### A second account

The app keeps one session for each API. To try another account beside it, borrow the session of a browser on the same PC: sign in to [`xove-web`](https://github.com/Hbrauveres/xove-web) there, and copy the value of the `XOVE_SESSION` cookie from the developer tools. `read -rs` takes it without showing it or leaving it in the history:

```bash
read -rs XOVE_SESSION && export XOVE_SESSION     # paste, then Enter
./run
```

The session is who you are to the API: never share it. The app takes a borrowed one only for an API on this PC, and never saves it. `unset XOVE_SESSION` when you're done.

## Try sharing without a room

```bash
./run test-share
```

It needs a graphics card, and Docker for a video server, which it starts and stops. It opens a small window with pictures of its own (and, for a few seconds, 30 tiny ones for the picker's list), shares it through each way of encoding, and compares what a friend's end shows with what the window drew: the colours, the shape, and that no picture is missing or late. It also changes the quality and the window while it's live, cuts the connection, and gives it the hardest picture there is, to see that the upload stays within its limit. Nothing else on the screen is ever captured. It takes about three minutes.

What sharing did in the real app is in `%LOCALAPPDATA%\Xove\<the API's name>\sharing.txt`, a part of [the log](../README.md#the-log). The terminal shows the same lines, after `Log:`.

## Crash it on purpose

`XOVE_CRASH` crashes the app 5 seconds after it opens, to see what it does then. It exists only in what `./run` builds and in the tests, never in a release:

```bash
XOVE_CRASH=code ./run
```

| Value | What happens |
| --- | --- |
| `code` | An error in our own code. The app opens again by itself |
| `memory` | The same, for a write to memory that isn't the app's |
| `sudden` | The same, when Windows ends it at once and the app can't write a word |
| `twice` | The app that opened by itself crashes too, so the screen for a crash comes |
| `screen` | That screen crashes too: nothing stays open |

What went wrong is in `%LOCALAPPDATA%\Xove\<the API's name>\crash.txt`, which holds the last 20 crashes. Settings, under "This computer", then has "Crash logs", to copy the last one or open that folder. After one, the app is still signed in and back in the room it was in, but has no borrowed session and no test token: those are never handed on, so run it again from the terminal.

## The video server alone

To try only the video server, with no session, make a test token in a terminal with the settings the API runs with (`LIVEKIT_URL`, `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET`):

```bash
XOVE_LIVEKIT_TOKEN=$(tools/dev-token) ./run
```

It lasts an hour and can only join, not send or watch. One window at a time: a second one with a test token takes the first one's place. `dev-token` refuses to sign when `LIVEKIT_URL` isn't this PC, so a real server's keys are never used by mistake.

The window then says "Connected over UDP". To see it over TCP, start the video server as "Video over TCP" in the same page says.

## Settings

| Name | Meaning | Default |
| --- | --- | --- |
| `XOVE_API_URL` | The API's address, `http://` or `https://` | `http://localhost:8080` |
| `XOVE_LIVEKIT_URL` | The video server's address for a test token (with a seat, the API gives it), `ws://` or `wss://` | `ws://localhost:7880` |
| `XOVE_LIVEKIT_TOKEN` | A test token for the video server | none: it's joined with your seat |
| `XOVE_SESSION` | A session copied from a browser, for an API on this PC only | none: the one the app keeps |
| `XOVE_CRASH` | Crashes it on purpose, to see what it does then | none |

`run` hands these five from the WSL terminal to the app.

**A proxy.** With `HTTP_PROXY` set on Windows, the API on this PC is still reached directly, but the video library goes through the proxy, even to this PC. Unset it to try the video.

**The session cookie.** The API marks it `Secure`. As browsers do, the app accepts it over plain `http` only from this PC (`localhost`, `127.0.0.1`, `::1`); from anywhere else it takes `https`.

## Tests

```bash
./run test                             # the app's
./run check                            # formatting and lints
python3 -m unittest discover tools     # the test token's
```

To look at the sign-in screens without signing in, this saves a picture of each in a folder on Windows that exists. It opens a window for a few seconds:

```bash
export XOVE_PICTURES='C:\Users\you\Pictures\xove' WSLENV=XOVE_PICTURES
./run test -p xove pictures -- --ignored
```

The room has pictures of its own, with made-up people. The videos are `1.h264` to `6.h264` in a folder: 1920 × 1080, the last one 720 × 1280, with an access unit delimiter before each picture (`aud=1` in x264). The window stays under the others:

```bash
export XOVE_VIDEOS='C:\Users\you\Videos\xove' WSLENV=XOVE_PICTURES:XOVE_VIDEOS
./run test -p xove pictures_of_the_room -- --ignored --nocapture
```

The states that begin with `voice`, my controls and who speaks, need no videos.

The icon in the tray and its menu have theirs too, and nothing of them is put in the tray: `./run test -p xove-design pictures_of_the_tray_icon -- --ignored` and `./run test -p xove pictures_of_the_menu -- --ignored`. The pictures of what Windows says for Xovê are written in the same way, and nothing is said: `./run test -p xove-design pictures_of_what_windows_says -- --ignored`.

The states that begin with `away-`, `goes-`, `exits-` and `over-` have the small picture over other programs. Its window isn't shown then: what it would draw is laid over the room's picture.

To try the room by hand with the same videos, run `demo_of_the_room` in place of `pictures_of_the_room`. A small window beside it has someone start or stop.

After a change to how pictures get from the decoders to the window (`streams/card.rs`), run `streams_that_change_their_size` the same way, with the same videos. It works the graphics card for a minute, with eleven streams whose size changes all the time, and fails if the card stops.

To see video come from a real server, share from it with [LiveKit's own tool](https://github.com/livekit/livekit-cli), `lk perf load-test --video-publishers 6 --video-codec h264 --identity-prefix cam`, and make a token that may watch in the same room. The test counts the pictures and says where they were decoded. It plays no sound:

```bash
export XOVE_LIVEKIT_URL=ws://127.0.0.1:7880 XOVE_LIVEKIT_TOKEN=… XOVE_CAMERAS=cam_pub_0,cam_pub_1
export WSLENV=XOVE_LIVEKIT_URL:XOVE_LIVEKIT_TOKEN:XOVE_CAMERAS
./run test -p xove cameras_come -- --ignored --nocapture
```

To measure how evenly Home and a room's page move, this does everything a person does there, for half a minute, and says how long it took between two frames. After a change to either, compare it with `main`:

```bash
XOVE_ONLY=full-hd WSLENV=XOVE_ONLY ./run test --profile look -p xove pace -- --ignored --nocapture
```

With what I'm watching going along, it's the room's own pictures that say it, as they're made: `leaves-900` and `comes-1200`, with `--profile look` too.

With `WGPU_ADAPTER_NAME="Microsoft Basic Render Driver"`, named in `WSLENV` too, it's as on a computer without a graphics card.
