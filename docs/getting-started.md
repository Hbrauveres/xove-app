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

`run` copies the source to `%LOCALAPPDATA%\xove-app-build` on Windows and builds it there, because Windows is slow on WSL's disk. The first build downloads LiveKit's video library and takes several minutes; later ones take seconds. What `./run` opens is built with fast libraries (the `look` profile in `Cargo.toml`), or what moves would stutter; the tests and checks use the usual build, so the first time each takes its own few minutes. Close the window before running it again: Windows can't replace a program that's open, and a second Xovê for the same API only brings the first one to the front.

The window opens where it was closed. That's remembered in `%LOCALAPPDATA%\Xove\<the API's name>\window.json`; delete it to open as the first time. **F11** fills the screen, and F11 or Escape goes back.

It says "Connection lost", and tries again by itself. The terminal prints the same lines as they change. Next, give it something to reach.

## See the buttons, fields and icons

```bash
./run pieces
```

It opens a page with every piece the app's screens are made of. It needs no API, no video server and no internet. What they are and their rules: [How it looks](design.md).

## The API and the video server

Run both as [`xove-api`'s Getting started](https://github.com/Hbrauveres/xove-api/blob/main/docs/getting-started.md) says: steps 1 to 3 for the API, step 4 for the video server. The window finds the API by itself, within 30 seconds or when you press **Try now**, and says "Signed out".

## Your session

Signing in from the app isn't built yet. Until then, it can borrow the session of a browser on the same PC:

1. Run [`xove-web`](https://github.com/Hbrauveres/xove-web) against the same API, and sign in there.
2. In the browser's developer tools, under Application, Cookies, copy the value of `XOVE_SESSION`.
3. In the terminal, `read -rs` takes it without showing it or leaving it in the history:

   ```bash
   read -rs XOVE_SESSION && export XOVE_SESSION     # paste, then Enter
   ./run
   ```

The window then shows who you are and what is live. **Enter the room** takes a seat, joins the video room without sending or watching anything, and shows who is here. One account is in the video room once: entering here takes the place of your browser's tab, and the other way around. Whoever was pushed out can enter again. Use a second account to see someone else arrive.

The session is who you are to the API: never share it. The app takes it only for an API on this PC. `unset XOVE_SESSION` when you're done.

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

What went wrong is in `%LOCALAPPDATA%\Xove\<the API's name>\crash.txt`, which holds the last 20 crashes. After one, the app has no borrowed session and no test token: those are never handed on, so run it again from the terminal.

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
| `XOVE_SESSION` | A session copied from a browser, for an API on this PC only | none: signed out |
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
