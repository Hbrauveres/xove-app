# Xovê for Windows

[Xovê](https://xove.app) is a private place where invited friends share their screens and cameras and watch each other. This is its desktop app: a Windows program written in Rust, with no web page inside.

**It's just starting.** For now it opens, says when there's no connection, and then its window says, in plain text, what it knows: who is signed in, who is in the room and what is live, as it changes. Signing in from the app, and its real screens, come next.

## The parts

| Folder | Holds |
| --- | --- |
| `core/` | What Xovê does, with no window and no Windows code: the calls to the API, the events it sends, the room they describe, my seat in it, and the connection that keeps all of it current |
| `app/` | The program: its window ([Slint](https://slint.dev)) and the connection to the video server ([LiveKit](https://livekit.io)) |
| `design/` | How it looks: the colours, text, icons and small pieces every window uses, and a page that shows them ([How it looks](docs/design.md)). |
| `tools/` | A test token for a video server on your own PC |
| `run` | Builds the app on Windows and opens it, from WSL |

`core` never depends on `app`, so its rules are tested without a window, on Windows and on Linux.

## How it knows what's happening

Nothing is asked on a timer. `core/src/live.rs` opens the API's event stream, which starts with a full picture and then says each change; the contract is [xove-api's Events](https://github.com/Hbrauveres/xove-api/blob/main/docs/events.md). All of it lands in one place, `Now` (`core/src/now.rs`), which the window reads.

- **A cut** (or a minute of silence) keeps the last picture, marked as out of date, and tries again after 1, 2, 4… seconds, at most 30. The next full picture replaces everything.
- **An ended session** says "signed out" and stops asking.
- **A seat** is asked for only when the person enters, and again only if the API forgot it.
- **While it opens** (`Now::opening`), the window says that there's no connection, and when it tries again. Once it has loaded, a cut never brings that screen back.
- **What this version doesn't know** in an event is ignored.

## The window

It's a normal Windows window whose title bar is drawn by Xovê, so moving, snapping and resizing are Windows' own work.

- `app/src/frame.rs` is the only file that talks to Windows about it: which part is the bar, an edge or a button. It's checked by hand on a PC when Slint is updated.
- `app/src/place.rs` has the rules for where it opens, and `app/src/one.rs` keeps it to one at a time for each API.
- `app/src/window.rs` joins them to the screen's drawing. It's drawn with Direct3D: Vulkan stretches the picture and stops while the window is resized.
- When an edge is pulled outward, the new size is drawn before the window has it, so nothing empty shows.

## When it crashes

It opens again by itself about a second later, where it was, and says nothing. When it was behind another program or in the taskbar, it comes back there. If it crashes again within a minute, opening it once more wouldn't help: then a screen says so, and waits for "Reopen Xovê".

A program that crashed can't do any of that, so a second, hidden copy of Xovê waits for the first one to end (`app/src/watch.rs`). It takes about 4 MB and no processor. When Xovê ended by an error, that copy becomes the new Xovê. Closing Xovê, or ending it from the Task Manager, brings nothing back, not even when it crashes while it closes.

Each crash is written on the PC, in `crash.txt`, and sent to nobody (`app/src/crash.rs`): the time, the error, and where in the code. The last 20 are kept. An error in any thread ends the program, so there's never a window that looks alive and isn't.

## Run it

```bash
./run          # build it and open the window
./run pieces   # the page with every button, field, icon, menu, dialog and toast
./run test     # the tests
```

What to install first, and how to run the API and the video server beside it: [Getting started](docs/getting-started.md). How changes are made: [Contributing](CONTRIBUTING.md).

The API is [`xove-api`](https://github.com/Hbrauveres/xove-api), and the web app [`xove-web`](https://github.com/Hbrauveres/xove-web).

Made with [Slint](https://slint.dev).
