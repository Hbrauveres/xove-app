# Xovê for Windows

[Xovê](https://xove.app) is a private place where invited friends share their screens and cameras and watch each other. This is its desktop app: a Windows program written in Rust, with no web page inside.

**It's just starting.** For now it opens one plain window that says whether it reaches Xovê's API and its video server, and over which route.

## The parts

| Folder | Holds |
| --- | --- |
| `core/` | What Xovê does, with no window and no Windows code: the API's address and health, the session cookie, what the window says |
| `app/` | The program: its window ([Slint](https://slint.dev)) and the connection to the video server ([LiveKit](https://livekit.io)) |
| `tools/` | A test token for a video server on your own PC |
| `run` | Builds the app on Windows and opens it, from WSL |

`core` never depends on `app`, so its rules are tested without a window.

## Run it

```bash
./run          # build it and open the window
./run test     # the tests
```

What to install first, and how to run the API and the video server beside it: [Getting started](docs/getting-started.md). How changes are made: [Contributing](CONTRIBUTING.md).

The API is [`xove-api`](https://github.com/Hbrauveres/xove-api), and the web app [`xove-web`](https://github.com/Hbrauveres/xove-web).

Made with [Slint](https://slint.dev).
