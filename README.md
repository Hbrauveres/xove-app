# Xovê for Windows

[Xovê](https://xove.app) is a private place where invited friends share their screens and cameras and watch each other. This is its desktop app: a Windows program written in Rust, with no web page inside.

**It's being built, screen by screen.** You sign in with your own browser, see your rooms, look into one, join it, watch what is shared there and share your own screen.

## The parts

| Folder | Holds |
| --- | --- |
| `core/` | What Xovê does, with no window and no Windows code: the calls to the API, the events it sends, my rooms, the one I'm in and my seat in it, and the connection that keeps all of it current |
| `app/` | The program: its window ([Slint](https://slint.dev)) and the connection to the video server ([LiveKit](https://livekit.io)) |
| `share/` | My screen: capturing a window or a screen, encoding it on the graphics card and sending it. AMD's own headers, under their licence, are in `share/amf/` |
| `design/` | How it looks: the colours, text, icons and small pieces every window uses, and a page that shows them ([How it looks](docs/design.md)). |
| `vendor/` | LiveKit's libraries with our changes ([what they are](vendor/README.md)) |
| `tools/` | A test token for a video server on your own PC, and the server that `./run test-share` starts |
| `run` | Builds the app on Windows and opens it, from WSL |

`core` never depends on `app`, so its rules are tested without a window, on Windows and on Linux.

## How it knows what's happening

Nothing is asked on a timer. `core/src/live.rs` opens the API's event stream, which starts with a full picture and then says each change; the contract is [xove-api's Events](https://github.com/Hbrauveres/xove-api/blob/main/docs/events.md). All of it lands in one place, `Now` (`core/src/now.rs`), which the window reads.

- **A cut** (or a minute of silence) keeps the last picture, marked as out of date, and tries again after 1, 2, 4… seconds, at most 30, for as long as it takes. Each wait is up to half shorter by chance (`core/src/again.rs`), so friends whose server came back don't all ask at once. The next full picture replaces everything. The API's sign of life every 25 seconds is a comment in the stream, and counts as something said; a stream that opens and brings no full picture within 20 seconds is a cut too.
- **When the PC sleeps** every connection counts as dead, both when Windows says it goes to sleep and when it says it woke up (`app/src/sleep.rs`, `Core::slept`), and it all starts again: the events, then my seat, then the video with a new pass. Without that, a dead connection looks open and quiet for up to a minute.
- **An ended session** goes back to signing in and stops asking. A new one starts from nothing, in the same window.
- **"Is this you?"** comes first when the API asks for it. The events aren't followed before the answer, because following them is being here.
- **A seat** is asked for only when the person joins a room, and again only if the API forgot it or let it run out. A person is in one room at a time: joining another leaves the first, and what the first still says is ignored. When another Xovê of theirs goes into a room, this one steps back, also when it only hears of it after a cut or sleep. Joining can be taken back at any moment (`Core::take_back`), and what failed about a seat is said only on that room's page.
- **While it opens** (`Now::opening`), the window says that there's no connection, and when it tries again. Once it has loaded, a cut never brings that screen back.
- **What this version doesn't know** in an event is ignored.

## Signing in

It happens in the person's own browser, where they're already signed in to Google, and never inside the app.

1. The app makes a secret, keeps it in memory, and opens the browser at the API with only the secret's fingerprint (`core/src/sign_in.rs`).
2. The browser ends on a page of the API, which opens a link of the app's own, as in `xove://`, with a code.
3. Windows starts a second Xovê for the link. It hands the link to the one that's open and ends (`app/src/link.rs`).
4. The open one trades the code and the secret for a session of its own. The browser's session is another one, and neither ends the other.

A code without the secret is worth nothing, so it doesn't matter who else sees the link. A sign-in's link is believed only while one is under way, for ten minutes at most. A link doesn't say which tab of the browser it's from, so when more than one was opened, one that fails leaves the newest going. Each time it opens, Xovê tells Windows that it opens these links, for this person only. The browser asks before it opens it, and calls it by the name written in the program (`app/build.rs`): "Open Xovê?".

The session is kept in a small file that Windows encrypts for the person's account (`app/src/saved.rs`): on another PC, or for another person, it can't be read. Signing out, or a session that ended, deletes it. An empty file beside it, `been-here`, only says that someone has signed in on this PC, for the words of the sign-in screen.

## The first time

Someone new asks to join, with a message or none, and waits for an admin's answer, which comes by itself through the events. Once they're let in they set up their profile, one time only (`Now::opening`): a picture, a banner, their name, a line about them, and up to eight accounts somewhere else. Only the name is needed.

- **What can't be sent is said while it's written.** The rules are the API's own, copied in `core/src/rules.rs`; the API still has the last word, and what it says is shown beside what it's about.
- **The name goes last,** because it closes the step (`finish_set_up`, `core/src/profile.rs`). What was already saved isn't sent again.
- **A photo is chosen in Windows' own window** (`app/src/choose_file.rs`), and opened away from Xovê's, with its size checked before it's read (`app/src/photo.rs`). A PNG or a JPEG is sent as it is, and a WebP, which the API doesn't take, is written again whole as one of the two first. With it goes the part to cut from it (`core/src/crop.rs`), which is worked out as the web app does. A picture and a banner go the same way (`app/src/picture.rs`).
- **A banner is colours or an image,** and shows in pixels or not (`app/src/banner.rs`). The colours follow the web app's rules (`design/src/banner/`). The image is sent first, then what shows; when the second fails, only that is sent again.

## My rooms

`app/src/rooms.rs` keeps the bar on the left and Home as `Now` says: favorites first, then the rooms I own, then the rest. Only what changed is redrawn, so a room that stays keeps its place and the keyboard. A picture is read once, away from the window; one that couldn't be read is tried again after 5 seconds, then after longer and longer waits, five times at most, and when the connection comes back. The last 40 that don't show any more stay in memory, for when they show again. `app/src/trail.rs` remembers what showed, for the arrows and the mouse's side buttons: going back never enters or leaves a room, and a room that's gone is skipped.

`app/src/room_settings.rs` makes a room, and has what its Owner changes: the picture and the name, who can ask to join, and its people. It asks the API away from the window and says a no where it was asked, or in a toast. What someone else changes meanwhile shows, except over what's being written. `room_picture.rs` is the square a room's picture is placed in; `placing.rs` is what it shares with my own picture and banner. `rows.rs` keeps a list on the screen as the news say, touching only what changed.

`app/src/invites.rs` is how its Owner and Moderators bring people in: an invite for one person, the room's own link, and who asks to join. `app/src/asks.rs` shows those who ask at any of my rooms on Home, with the answer right there. `app/src/gate.rs` is the other side: a code or a link shows its room first, on a card in Home's place, and then the person goes in, asks, or reads why it can't be used, in the API's own words. What the API says once, that someone asks or that I was answered, is `Now.told`. A code is only read here: what it opens is the API's answer.

Someone new can put an invite in their request for access. After their profile, the room it was for opens by itself.

Choosing a room shows its page without going in; "Join room" there does. Home, or another room, shows over the room I'm in, and doesn't leave it.

**A room from outside** is read from the API (`core/src/look.rs`) when it opens, and again when its `version` changes: who is there, who is live, how many wait, and each stream's cover. A cover is 32 × 18 colours, and the PC that shares makes it (`app/src/sharing/sharer.rs`), so nobody outside gets a stream. `app/src/room/outside.rs` turns that into the same room page.

## Inside a room

What is shown and heard is decided in `core/`, as plain functions: who is where (`people.rs`), what is on the stage or side by side (`view.rs`), how big each tile is (`tiles.rs`), which of a screen's two tracks to ask for (`quality.rs`) and how loud each sound is (`hearing.rs`). `app/src/room.rs` takes the news and the presses there, and fills the window.

- **Only what shows is downloaded,** at the size it shows. The window says how big each place is; `app/src/streams/orders.rs` compares what is wanted with what was asked for. On Home, or minimized, no video comes, and the sound goes on.
- **The others see that I watch someone only once their video plays here,** and no longer when nothing has played for a second.
- **The display stays on while someone's video plays here,** and the PC stays awake while I watch or share (`app/src/awake.rs`). Both end with it. `powercfg /requests` shows what is asked.
- **The sound goes where Windows' does** (`app/src/streams/ears.rs`): once a second it's looked at which output Windows has for conversations, and another one, such as headphones that were plugged in, opens the sound again there.
- **Two Direct3Ds share each picture** (`card.rs`): 11 writes it and 12 draws it. Before 11 writes over one, 12 has read it and given it back in the common state (`take_back`). Direct3D 12 also leaves it to us to keep the counters they wait on until the card is past them (`Counters`).
- **When Windows takes the card away,** from either of the two, the app ends at once and opens again in the same room. 11 can lose it alone, so its side is looked after too (`Lookout`): without that the processor would decode everything from then on.
- **The graphics card decodes the video,** and it never passes through the processor's memory. LiveKit's library hands it over still encoded (`vendor/`), Windows' own decoder opens it on a thread of its own (`decoder.rs`), and `card.rs` brings each picture to the card's device that draws the window. Without a graphics card the processor does both.
- **The video is joined again by itself** (`app/src/video.rs`), with the same growing waits and a new pass each time, only while the API has my seat, and never before the last connection is closed. When another Xovê of mine took it, this one doesn't.
- **A broken video never closes the app:** its decoder starts again and asks for a whole picture. A size over 8192 isn't opened.
- **Too much freezing,** or no picture at all for four seconds, moves the big one to the small track for 30 seconds, when the quality is "Auto". A page where nothing moves isn't frozen: a browser sends it again each second, and Xovê 8 times. Nor is a lost connection.
- **Whoever is on the stage is heard,** and side by side the first one that isn't me. A small one is silent, and its sound isn't downloaded, until it's turned on. These choices last until Xovê closes; the stage's light and the folded column are kept in `settings.json`, and each room's multi-view in `multi-view.json` (`room/chosen.rs`).

### A link to a room

An invite and a room have links on Xovê's site, `/i/<code>` and `/r/<code>`. Their page is the API's, and opens `xove://invite?code=…` or `xove://room?code=…`. Any site can open such a link, so the app takes only a code from it, shows the room on the same card, and waits for a press, also for a room the person is in. It's kept while they sign in, and used once. Someone who isn't a member yet finds an invite's code in their request for access. Any other link only brings the window forward.

## Sharing my screen

Windows captures the picture (`share/src/capture.rs`), the graphics card makes it the right size and encodes it as H.264 (`share/src/encode/`), and LiveKit's library sends it. It stays in the card's memory until it's encoded, unless the processor has to do that. The rules, with no Windows code, are in `core/src/sharing.rs`.

- **Only the qualities the site lists are offered.** One chosen before that isn't there any more gives its place to the nearest.
- **It's two tracks,** `screen` and `screen-low` (720p at 30 pictures a second), for who watches it large and for previews. Each has a thread of its own (`share/src/send.rs`). One that nobody watches isn't encoded.
- **The card is asked in its maker's own way first,** AMD's, then through Windows, which has one way for every card. When neither works, the processor does it, at 720p and 30. One that opens and is too slow for 5 seconds first goes down to 30 pictures a second, and only then is another way tried. It never goes back up by itself: "Change" tries 60 again, but not a way that failed.
- **When Windows takes the card away,** it's opened again with what's captured, and the share goes on in the same tracks and in the same way (`come_back` in `share/src/send.rs`; the rules are `Comeback`, `Reopens` and `Unplugged` in `core/src/sharing.rs`). There are six tries, with waits of 8 seconds in all. A card that goes again within 3 seconds wasn't back, and that's one more try. The fourth loss within ten minutes ends the share. An encoder that fails in the seconds after a return is opened again in the same way, as often, before another way is tried.
- **A screen that misses from Windows' list isn't unplugged** while the card is away, nor for 10 seconds after. It's found again as the same monitor on the same plug, because Windows may give its number and its `DISPLAY1` to another one. When it can't be told from another, the share ends: another screen is never shared in its place.
- **A minimised window has no new picture,** so its last one is copied out of the card once, when it's minimised: 6 ms and 14 MB for 1440p, 10 ms and 33 MB for 4K. That one is sent if the card goes meanwhile. A card that goes in the same moment as the window leaves nothing to send until it's open again.
- **When that card draws the window too,** the app itself ends and opens again, and the share isn't taken up again.
- **A still picture is sent again,** 8 times a second, so nobody's player takes it for a frozen one.
- **The upload has a limit,** the site's own, whatever is shown. When a picture can't be made small enough, fewer of them go. With a poor connection, "Smooth" keeps all the pictures and each has less detail; "Sharp" sends fewer.
- **The window, the quality, the frame rate and the mode change in the same tracks,** so nobody who watches sees a gap.
- **My own picture never leaves the PC:** the video server sends nobody their own. `share/src/mirror.rs` draws what's captured small (1280 × 720 on the stage, 480 × 270 in the row) into textures that the window's side of the card opens, 30 a second, only where it's shown. One is drawn over only once the window has let go of it and the card has read it (`Reads`). The room then takes it as any other stream (`Feeds::mine_wanted`). When the window is drawn by another card, or by none, it only says that the screen is shared.
- **A screen with this window on it isn't shown in it:** it would have itself inside, over and over. The window's place is looked at 5 times a second (`is_seen_on`).
- **`app/src/sharing/sharer.rs` keeps it in the room:** it tells the API, sends it again after a cut, tells the API again if it forgot, and stops when the person leaves the room or the window closes, also one that only hides by the clock. Stop never waits for an answer: nothing more goes at once. After a cut, a try that fails is made again every 3 seconds, and three noes in a row end it. Two noes are different: with every place taken it ends at once, and with no seat of mine yet it waits until I'm back in.
- **It never starts again by itself.** It goes on after a cut of less than two minutes (`Tie` in `core/src/sharing.rs`). It ends when the PC sleeps, when the way back into the room is its queue, and when nobody could receive it for two minutes. Then "Your share ended" says so once the room's video is there, with a button to share again.
- **The picker** shows the open windows, never Xovê's own, and the screens. Their pictures are taken again every second and a half, only while it's open, and stay on this PC. Before a window's picture, or without one, its program's icon is there. A window that is closed, minimised or on another desktop leaves the list, unless it's the one that's shared.
- **What it did is in `sharing.txt`,** beside `crash.txt`: the card, which way it's encoded, the pictures and bits of a second now and then, and why something changed. It has no names, is never sent, and stays under 256 KB. How the person shared the last time is in `sharing.json`.

The sound of what's shared isn't sent yet.

## The window

It's a normal Windows window whose title bar is drawn by Xovê, so moving, snapping and resizing are Windows' own work.

- `app/src/frame.rs` is the only file that talks to Windows about it: which part is the bar, an edge or a button. It's checked by hand on a PC when Slint is updated.
- `app/src/place.rs` has the rules for where it opens, and `app/src/one.rs` keeps it to one at a time for each API.
- `app/src/window.rs` joins them to the screen's drawing, and puts the moving background behind the first screens and Home ([How it looks](docs/design.md#the-first-screens)). It's drawn with Direct3D: Vulkan stretches the picture and stops while the window is resized.
- When an edge is pulled outward, the new size is drawn before the window has it, so nothing empty shows.

## When it crashes

It opens again by itself about a second later, where it was, and says nothing, unless I was sharing my screen: then it says that my share ended, once it's back in the room, with a button to share again. When it was behind another program or in the taskbar, it comes back there. If it crashes again within a minute, opening it once more wouldn't help: then a screen says so, and waits for "Reopen Xovê". That goes back to the room too.

A card that was reset can be away for a moment, and what draws the window is chosen once, when Xovê opens. So after a crash of a Xovê that a card drew, the new one looks for it for about 5 seconds before it leaves the drawing to the processor (`finds_card` in `app/src/window.rs`).

A program that crashed can't do any of that, so a second, hidden copy of Xovê waits for the first one to end (`app/src/watch.rs`). It takes about 4 MB and no processor. When Xovê ended by an error, that copy becomes the new Xovê. It has heard which room I was in, or was on the way back to, whether I was sharing and whether a card drew the window, and keeps that only in its memory. Closing Xovê, or ending it from the Task Manager, brings nothing back, not even when it crashes while it closes.

Each crash is written on the PC, in `crash.txt`, and sent to nobody (`app/src/crash.rs`): the time, the error, and where in the code. The last 20 are kept. An error in any thread ends the program, so there's never a window that looks alive and isn't.

## Run it

```bash
./run          # build it and open the window
./run pieces   # the page with every button, field, icon, menu, dialog and toast
./run test     # the tests
./run test-share   # sharing, for real: a small window of its own, encoded, sent and watched
```

What to install first, and how to run the API and the video server beside it: [Getting started](docs/getting-started.md). How changes are made: [Contributing](CONTRIBUTING.md).

The API is [`xove-api`](https://github.com/Hbrauveres/xove-api), and the web app [`xove-web`](https://github.com/Hbrauveres/xove-web).

Made with [Slint](https://slint.dev).
