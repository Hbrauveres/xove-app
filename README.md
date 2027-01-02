# Xovê for Windows

[Xovê](https://xove.app) is a private place where invited friends share their screens and cameras and watch each other. This is its desktop app: a Windows program written in Rust, with no web page inside.

**It's being built, screen by screen.** You sign in with your own browser, see your rooms, look into one, join it, watch what is shared there, share your own screen and camera, and read and write on people's pages.

## The parts

| Folder | Holds |
| --- | --- |
| `core/` | What Xovê does, with no window and no Windows code: the calls to the API, the events it sends, my rooms, the one I'm in and my seat in it, and the connection that keeps all of it current |
| `app/` | The program: its window ([Slint](https://slint.dev)) and the connection to the video server ([LiveKit](https://livekit.io)) |
| `share/` | My screen and my camera: capturing a window, a screen or a camera, encoding it on the graphics card and sending it. AMD's own headers, under their licence, are in `share/amf/` |
| `design/` | How it looks: the colours, text, icons and small pieces every window uses, and a page that shows them ([How it looks](docs/design.md)). |
| `vendor/` | LiveKit's libraries with our changes ([what they are](vendor/README.md)) |
| `tools/` | A test token for a video server on your own PC, and the server that `./run test-share` starts |
| `run` | Builds the app on Windows and opens it, from WSL |

`core` never depends on `app`, so its rules are tested without a window, on Windows and on Linux.

## How it knows what's happening

Nothing is asked on a timer. `core/src/live.rs` opens the API's event stream, which starts with a full picture and then says each change; the contract is [xove-api's Events](https://github.com/Hbrauveres/xove-api/blob/main/docs/events.md). All of it lands in one place, `Now` (`core/src/now.rs`), which the window reads.

- **A cut** (or a minute of silence) keeps the last picture, marked as out of date, and tries again after 1, 2, 4… seconds, at most 30, for as long as it takes. Each wait is up to half shorter by chance (`core/src/again.rs`), so friends whose server came back don't all ask at once. Each try says which run of the app it is, a random word made when it starts and never saved, so that the API replaces the stream this run had instead of counting both. The next full picture replaces everything. The API's sign of life every 25 seconds is a comment in the stream, and counts as something said; a stream that opens and brings no full picture within 20 seconds is a cut too.
- **When the PC sleeps** every connection counts as dead, both when Windows says it goes to sleep and when it says it woke up (`app/src/sleep.rs`, `Core::slept`), and it all starts again: the events, then my seat, then the video with a new pass. Without that, a dead connection looks open and quiet for up to a minute.
- **An ended session** goes back to signing in and stops asking. A new one starts from nothing, in the same window.
- **"Is this you?"** comes first when the API asks for it. The events aren't followed before the answer, because following them is being here.
- **A seat** is asked for only when the person joins a room, and again only if the API forgot it or let it run out. A person is in one room at a time: joining another leaves the first, and what the first still says is ignored. When another Xovê of theirs goes into a room, this one steps back, also when it only hears of it after a cut or sleep. Joining can be taken back at any moment (`Core::take_back`), and what failed about a seat is said only on that room's page.
- **While it opens** (`Now::opening`), the window says that there's no connection, and when it tries again. Once it has loaded, a cut never brings that screen back.
- **The chat of the room I'm in** (`core/src/chat.rs`, `Core::chat`) is apart from `Now`, so a message redraws nothing else. `app/src/room/chat.rs` shows it beside the streams, sixty at first and more as they're scrolled to. It holds the last 500 messages, only in memory, and begins with nothing each time I go into a room or sign in. What was written while the connection was cut never comes. Mine is there at once, goes with a random mark, and is sent when its answer or its event comes, whichever is first; when it fails it says why, and goes again with the same mark (`Core::say_again`), which the API takes as the same message for a minute. Its limits are in `core/src/rules.rs`. A message's words are never printed: not in an error, a log or what's saved of a crash.
- **Answers, reactions, deleting and who is typing** are the same chat (`core/src/chat.rs`, `core/src/typing.rs`). A reaction of mine shows at once and goes back if the API refuses; a message I delete stays until it says yes. Each message has its reactions from the API, all of them each time. The app says that I'm writing once, again each 4 seconds, and when I stop; someone who isn't heard of for 7 seconds isn't writing any more. With an API that doesn't know them yet the rest of the chat works.
- **What this version doesn't know** in an event is ignored.
- **Whether this version is still allowed** is `Standing` in `core/src/version.rs`. The site names the oldest one in `/config.json` (`desktopMinVersion`, as in `"1.4.0"`). It's asked when the app starts, when the PC slept, and when the API is there again after a cut, signed in or not. A version equal to the oldest or newer is allowed. Without a clear answer, every version is, whatever was said before. One that isn't is stopped by the "Update Xovê" screen, which waits until my screen and my camera are off, and leaves the room first.
- **Updating** is `core/src/update.rs`: what the window shows of it (`Update`), and where what updates Xovê plugs in (`Updates`). It's told to start, and says how far it is, that it failed or that it's done. Nothing does that yet, so `main` gives it nothing and the screen has no button: it only says which version is needed. `app/src/update.rs` shows it, and takes a finished one to Home.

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

`app/src/rooms.rs` keeps the bar on the left and Home as `Now` says: favorites first, then the rooms I own, then the rest. Each room says who is in it and what each one shares, and what it's for; the room I'm in is read from inside it, where it's known sooner. Only what changed is redrawn, so a room that stays keeps its place and the keyboard, and the faces and streams on its card can move. Only the faces a card shows are read. A picture is read once, away from the window; one that couldn't be read is tried again after 5 seconds, then after longer and longer waits, five times at most, and when the connection comes back. The last 40 that don't show any more stay in memory, for when they show again. `app/src/trail.rs` remembers what showed, for the arrows and the mouse's side buttons: going back never enters or leaves a room, and a room that's gone is skipped.

`app/src/room_settings.rs` makes a room, and has what is changed in it: the picture, the description, who can ask to join and who speaks, by its Owner and Moderators; its name and its people's roles, by its Owner alone. A change never sends the name unless the Owner wrote another one. It asks the API away from the window and says a no where it was asked, or in a toast. What someone else changes meanwhile shows, except over what's being written. `room_picture.rs` is the square a room's picture is placed in; `placing.rs` is what it shares with my own picture and banner. `rows.rs` keeps a list on the screen as the news say, touching only what changed.

`app/src/admin.rs` is the page of Xovê's admins, with every room: whose it is, how many people and streams are in it and never who, and what it's kept from. A whole room is restricted, emptied, given to someone else or deleted from there (`core/src/admin.rs`). The list is read when the page opens, after everything that's done or refused, and every 30 seconds while it's looked at. The API says who is an admin; whoever stops being one is taken to Home, and what was read is forgotten.

`app/src/invites.rs` is how its Owner and Moderators bring people in: an invite for one person, the room's own link, and who asks to join. `app/src/asks.rs` shows those who ask at any of my rooms on Home, with the answer right there. `app/src/earlier.rs` shows what happened in them, who was live and who joined: what it asks for, and when, is `core/src/earlier.rs`. It asks only while Home shows: the newest ones when it opens and after a change, at most once every 2 seconds, and older ones while it's scrolled. What was read stays until something newer comes. `app/src/gate.rs` is the other side: a code or a link shows its room first, on a card in Home's place, and then the person goes in, asks, or reads why it can't be used, in the API's own words. What the API says once, that someone asks or that I was answered, is `Now.told`. A code is only read here: what it opens is the API's answer.
`app/src/moderate.rs` is how they keep it in order: a microphone turned off, a stream muted or stopped, a time-out, out of the room, or banned, from a person's menu or from a message of theirs, and the page with who is timed out or banned. In the page of a room's members it's about that room, and elsewhere about the one I'm in. `app/src/moderate/several.rs` is several people at once, from the room's menu: only those who show as chosen are sent, and who comes in meanwhile isn't chosen. `core/src/moderation.rs` has who may act on whom, the calls and the words for a time. What's offered follows my role and theirs, and the API has the last word: after every answer, a no included, the room is read again.

- **A time-out counts down by this PC's clock** and ends by itself, mine too. The API says when one is given or ended early; of one that runs out it says nothing.
- **Being timed out ends what goes out of this PC, and never starts anything.** My microphone, my camera and my share end, every press from before it is dead (`core/src/press.rs`), and nothing comes back by itself when it's over.
- **Someone else can only ever turn off what goes out of this PC.** The API says that my microphone is off, my stream is muted or it was stopped (`Now.silenced`), and this PC ends it itself too, whatever the video server did. Only its person turns it on again, with a press.
- **Put out of a room, the app doesn't go back in by itself.** I see it from outside, and may.
- **A ban from while Xovê was closed is told once,** when it opens: a card for each, one at a time. The API says each one again until it hears that it was shown.

`app/src/restricted.rs` has the words of a whole room that Xovê restricts: no sharing, no new people, or closed. They come with the room itself (`MyRoom::restriction`), with until when and why, and everything that follows is asked of `Now`: whether I may share, whether anyone may be in it. It ends by this PC's clock too. A share or a wait that it ended needs a new press, and nobody is taken back into a room that opens again. Someone outside who uses its code, its link or an invite reads that it takes nobody, and until when, never why (`gate.rs`); the card asks again when that time comes and when the window is looked at again. Who restricted, gave away or deleted a room is only ever "a Xovê admin".

Someone new can put an invite in their request for access. After their profile, the room it was for opens by itself.

**The pictures of streams on Home** (`core/src/stills.rs`, `app/src/stills.rs`) are asked for only while Home is on the screen, each stream's at its own moment, and asking is what makes whoever shares send them. Closed, hidden or in the taskbar, the API is told, and they're forgotten. They're only ever in memory. A stream without one shows its cover, read from outside when its room's `version` changes, at most once every 5 seconds.

- **Whoever shares makes them** (`app/src/sharing/sharer.rs`, `still.rs`): from the picture that's being sent, made small on the graphics card, and only after the API says that someone looks. It never starts a share nor a look at the screen. At most 640 px and 200 KB.
- **"Home preview" off** (`app/src/sharing/preview.rs`), none is made. The API is told with each stream, also when it's registered again because the API started again, which would otherwise show it.

Choosing a room shows its page without going in; "Join room" there does. Home, or another room, shows over the room I'm in, and doesn't leave it.

**A room from outside** is read from the API (`core/src/look.rs`) when it opens, and again when its `version` changes: who is there, who is live, how many wait, and each stream's cover. A cover is 32 × 18 colours, and the PC that shares makes it (`app/src/sharing/sharer.rs`), so nobody outside gets a stream. `app/src/room/outside.rs` turns that into the same room page.

## Inside a room

What is shown and heard is decided in `core/`, as plain functions: who is where (`people.rs`), what is on the stage or side by side (`view.rs`), how big each tile is (`tiles.rs`), which of a screen's two tracks to ask for (`quality.rs`) and how loud each sound is (`hearing.rs`). `app/src/room.rs` takes the news and the presses there, and fills the window.

- **Only what shows is downloaded,** at the size it shows. The window says how big each place is; `app/src/streams/orders.rs` compares what is wanted with what was asked for. On any page but the room's, only the small picture's video comes, at its own size, and its row's while the mouse or the keyboard is on it. Minimized, none does. The sound goes on.
- **What I was watching goes along to the other pages,** in a small picture. Whether there's one, of whom, who is in its row and where its box goes are in `core/src/pip.rs`, which knows nothing of windows; `app/src/room/pip.rs` brings it to the window and takes it back. It's the same choice as on the stage: what's chosen in it is on the stage when I'm back.
- **Over other programs it has a window of its own** (`app/src/over.rs`), with the same piece in it. It goes out by itself when another program is in use and Xovê is out of sight, in the taskbar or mostly covered (`Sight`, in `app/src/place.rs`), and by its button on the stage. The stream's settings turn the first off. That window is as big as the free part of one screen and see-through: only the picture moves in it, so nothing is resized or lags behind the mouse. The mouse goes past it wherever nothing is drawn: `takes` in `app/ui/over.slint` says where something is, my controls, their menus and hints too. It never takes the keyboard, isn't in the taskbar, and is made when I begin to watch, hidden, so that it's ready. `over/pane.rs` is all it asks of Windows. Without a graphics card there's none, and the small picture stays in Xovê.
- **What I share never has the small picture in it.** Its window is left out of what's captured, only while I share a whole screen.
- **The others see that I watch someone only once their video plays here,** and no longer when nothing has played for a second.
- **What a profile's numbers count is said too,** and told to nobody (`Playing` in `core/src/view.rs`): which other streams play side by side with that one, whether the room is in full screen, and whether the small picture is over another program. Only what really plays here is said, never the small ones, and again when any of it changes. Going into a room says how far this PC's clock is from UTC, for which day or night it is. An API that doesn't know these ignores them.
- **The display stays on while someone's video plays here,** and the PC stays awake while I watch or share (`app/src/awake.rs`). Both end with it. `powercfg /requests` shows what is asked.
- **The sound goes where Windows' does** (`app/src/streams/ears.rs`): once a second it's looked at which output Windows has for conversations, and another one, such as headphones that were plugged in, goes on there. My microphone stays as it is.
- **Who speaks is what the room's Owner or a Moderator chose** (`core/src/voice.rs`): "everyone" is heard whatever I watch, "streams" goes with what I watch, and in "nobody" no voice is played. An API that says nothing means "streams". The headphones silence it all, and it stays ready to be heard.
- **The voices of a whole room come at once,** when everyone speaks: each is one more track, with no video, that sends almost nothing while its person is quiet. WebRTC mixes them all.
- **Who has the green ring** is what the video server says of who speaks (`Feeds::speak`), for those whose voice comes here, and for me.
- **Two Direct3Ds share each picture** (`card.rs`): 11 writes it and 12 draws it. Before 11 writes over one, 12 has read it and given it back in the common state (`take_back`). Direct3D 12 also leaves it to us to keep the counters they wait on until the card is past them (`Counters`).
- **When Windows takes the card away,** from either of the two, the app ends at once and opens again in the same room. 11 can lose it alone, so its side is looked after too (`Lookout`): without that the processor would decode everything from then on.
- **The graphics card decodes the video,** and it never passes through the processor's memory. LiveKit's library hands it over still encoded (`vendor/`), Windows' own decoder opens it on a thread of its own (`decoder.rs`), and `card.rs` brings each picture to the card's device that draws the window. Without a graphics card the processor does both.
- **The video is joined again by itself** (`app/src/video.rs`), with the same growing waits and a new pass each time, only while the API has my seat, and never before the last connection is closed. When another Xovê of mine took it, this one doesn't.
- **A broken video never closes the app:** its decoder starts again and asks for a whole picture. A size over 8192 isn't opened.
- **Too much freezing,** or no picture at all for four seconds, moves the big one to the small track for 30 seconds, when the quality is "Auto". A page where nothing moves isn't frozen: a browser sends it again each second, and Xovê 8 times. Nor is a lost connection.
- **Whoever is on the stage is heard,** and side by side the first one that isn't me. A small one is silent, and its sound isn't downloaded, until it's turned on. These choices last until Xovê closes; the stage's light, the folded column, and the small picture's place and size are kept in `settings.json`, and each room's multi-view in `multi-view.json` (`room/chosen.rs`).

### A link to a room

An invite and a room have links on Xovê's site, `/i/<code>` and `/r/<code>`. Their page is the API's, and opens `xove://invite?code=…` or `xove://room?code=…`. Any site can open such a link, so the app takes only a code from it, shows the room on the same card, and waits for a press, also for a room the person is in. It's kept while they sign in, and used once. Someone who isn't a member yet finds an invite's code in their request for access. Any other link only brings the window forward.

## Someone's page

`app/src/profile_page.rs` is anyone's page, mine too: opened from my face, a person's card, their menu or their name over a comment, and a place to go back to like a room or Home.

- **What's known shows at once,** the name and the picture from a room, or all of it when a card has read it, and the rest is asked for. An answer that comes late for another page changes nothing. Everything a card or a page reads is kept in one place (`Read`, `app/src/card.rs`).
- **What they did is asked for apart too** (`profile_page/does.rs`, `core/src/statistics.rs`), when the page opens and again after someone came or went, because only who shares a room with them may see it. The API answers the same whatever the reason, and the page doesn't say one. Achievements' names, rules and order are here, and one that this version doesn't know is left out.
- **The comments are asked for apart** (`profile_page/comments.rs`, `core/src/comments.rs`), again when an event says they changed. They can fail alone, and what was read stays. The first 40 are made, and a few more each time the end is near, so a long list scrolls evenly. One that's turned off while I write keeps my words.
- **Changing mine is one save** (`profile_page/edit.rs`, `core/src/whole_profile.rs`): only what's different goes, the picture and the banner in the same call, so it's all saved or nothing is. When it isn't, everything written stays. A previous name is taken away at once, as it can't come back.
- **Live is only said from rooms of mine.** Nobody else's page says it. Its card has what anyone outside that room sees of the stream, its colours and since when, asked for when the page opens and then once a minute. It takes me to the room as anyone outside sees it, or to the stream when I have a seat there.
- **An API without the rooms in common or the comments** leaves the page without the first, and says the second couldn't be read.

## Sharing my screen

Windows captures the picture (`share/src/capture.rs`), the graphics card makes it the right size and encodes it as H.264 (`share/src/encode/`), and LiveKit's library sends it. It stays in the card's memory until it's encoded, unless the processor has to do that. The rules, with no Windows code, are in `core/src/sharing.rs`.

- **Only a press in one of Xovê's own windows captures** (`core/src/press.rs`). They have the program's one `Gate`, which makes a `Press`: for one window or screen, with its sound or without, and for one stay in one room of one person. `share` captures nothing without one, and nor do the picker's small pictures. A link, a word Xovê was opened with, the API and the video server have no way to one. Another room, going out and back in, a lost seat, another sign-in, the PC's sleep, a crash or a restart need a new press. My camera and my microphone ask for one too.
- **The window over the other programs and the menu of the icon in the tray have the same way, and none of their own.** `Controls` (`app/src/sharing/mod.rs`) joins their buttons to the desks of Xovê's own window: the same gate and the same state in all of them, whichever was pressed. The picker is only in Xovê's window, which comes to the front with it open (`Sharing.brought`).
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
- **`app/src/sharing/sharer.rs` keeps it in the room:** it tells the API, sends it again after a cut, tells the API again if it forgot, and stops when the person leaves the room, Xovê ends, or the shared window closes, also one that only hides by the clock. Stop never waits for an answer: nothing more goes at once. After a cut, a try that fails is made again every 3 seconds, and three noes in a row end it. Two noes are different: with every place taken it ends at once, and with no seat of mine yet it waits until I'm back in. When the video server takes the connection to another room, Xovê leaves the room, and that ends it too.
- **It never starts again by itself.** One rule says when it's over (`Tie` in `core/src/sharing.rs`, with the press that began it). It goes on after a cut of less than a minute, and while an API that restarted hasn't given my seat back yet. It ends when the PC sleeps, however briefly, when the API says that I lost my seat, also if I get it back at once, and when nobody could receive it for a minute. Then "Your share ended" says so once the room's video is there, with a button to share again. Going out by choice, or signing out, says nothing.
- **The picker** shows the open windows, never Xovê's own, and the screens. Their pictures are taken again every second and a half, only while it's open, and stay on this PC. Before a window's picture, or without one, its program's icon is there. A window that is closed, minimised or on another desktop leaves the list, unless it's the one that's shared.
- **What it did is in [the log](#the-log),** in `sharing.txt`: the card, which way it's encoded, the pictures and bits of a second now and then, and why something changed. How the person shared the last time is in `sharing.json`.

### My camera

It goes the same way as my screen, with its own copy of `sharer.rs`, so each one starts and ends by itself.

- **What opens a camera is behind `Cameras`** (`share/src/camera.rs`), which takes an `Allowed`, and only a press gives one. Windows' own, through Media Foundation, is in `share/src/capture.rs`, and the tests have one that's made up. Listing the cameras opens none.
- **It's one track,** `camera`: 720p at 30 pictures a second, within the limit the site gives (`cameraQualities`). Its pictures come to the computer's memory, and are put on the card from there, so the camera stays on when Windows takes the card away.
- **It's opened to be shared** with other programs. From Windows 11 24H2 on, Xovê never keeps another program from the camera, and takes its pictures in the shape that one asked for. Before that, Windows gives a camera to one program at a time: when another one has it, that's said, and everything that was opened is closed.
- **It has 5 seconds to give its first picture.** Going out of the room, or the PC's sleep, ends that wait too. One that was on and gives nothing for 10 seconds is over.
- **Off closes it at once,** before the API and the room are told, so its light doesn't wait for them.
- **It never turns on by itself,** by the same rule as a share. When it ends with nobody pressing, a line says so.
- **What it did is in `camera.txt`,** another part of [the log](#the-log). The one I used the last time is in `camera.json`, as a number.

### My microphone

`Microphone` in `share/src/capture.rs` opens it, for a `Press`, and closes it when it's let go of. `app/src/sharing/speaker.rs` keeps it in the room, and `voice.rs` beside it is its button. Who may speak is in `core/src/voice.rs`.

- **Off is closed:** Windows doesn't show it in use, and nothing is sent. Where nobody may speak it can't be opened at all.
- **The video server has to let me too.** The API tells it who may speak. Xovê waits up to 5 seconds for that before it opens anything, and when it's taken back the microphone closes and stays closed.
- **It ends as a share does,** with the same `Tie`: another room, signing out, the PC's sleep, a lost seat, a cut of a minute. It's closed during a shorter cut, and goes on after it. Only a press opens it again.
- **The owner's choice closes it at once,** and a toast says so. In a room where only who streams speaks, it also closes with my last stream.
- **It's LiveKit's own recording,** through WebRTC, which takes out the echo and the noise and evens how loud I am. That's done to our copy. How loud the microphone is in Windows is never changed, and other programs can use it at the same time.
- **The one Windows has for conversations is used,** unless I chose another, which is kept in `voice.json`. Once a second it's looked at again: one that's unplugged gives its place to the next.
- **It's sent as a microphone,** as the site sends it, at up to 48 kbit/s in one channel, twice over so that a lost part isn't missed, and almost nothing while I'm quiet.
- **For how long I talked is said in whole seconds** (`core/src/talk.rs`), for the same numbers: once a minute, only if I talked, and before I go out, which waits for it a second at most. Nothing here listens to a sound for that. The video server says who speaks, which is what lights the ring round my face, and it counts while that's me and my microphone is on with the room getting it (`heard_in` in `speaker.rs`). It opens nothing, and only the seconds are kept, in memory, until they're said.
- **Its tests have a microphone that's made up** (`speaker/tests.rs`). None opens this PC's.

### The screen's sound

A window sends its own program's sound, with that of the programs it opened. A screen sends everyone's but Xovê's and the apps that were turned off (`core/src/apps.rs`). It's recorded by Windows (from build 20348 on), in stereo, and sent as a third track, `screen-sound`, that goes and ends with the picture, and stays the same one when the apps change.

**With an app turned off, each of the others is recorded by itself and they're added up** (`share/src/sound/desk.rs`): Windows leaves out only one program, and that's Xovê. With none turned off it's one recording.

- **What's turned off is never recorded.** Windows records a program with everything it opened, so one that opened a blocked app stays out too. Who opens a sound, or a program, is looked at 5 times a second.
- **After a change nothing more goes of what was turned off,** not even what was on its way. The others stop for some hundredths of a second then, because they were added up with it. Turning one on stops nobody.
- **One app that can't be recorded is only that app.** Each has a thread of its own. One that fails is tried again after half a second and after 2 more; one that Windows doesn't answer isn't asked again while it waits. `sharing.txt` says why, and not which one. Only when none can be recorded there's no sound.
- **Together they can be louder than a sound can be:** then all of it gets quieter for a moment (`Mix` in `core/src/sound.rs`), and nothing crackles.
- **An app is its program's file,** whatever folder it's in. Apps that play through the same helper, as some do through Edge's WebView2, are one. The desktop can't be chosen: it opened nearly everything.

**Another program records it: Xovê again, opened with `--record`** (`share/src/sound/recorder.rs`), because a call that asks Windows for a sound may never come back.

- **There, a thread for each recording asks Windows** (`listen.rs`): it waits for Windows' signal, at most 200 ms at a time, and holds nothing that anyone else needs. The first thread never asks, so it always sees when it's time to end, and ends them all.
- **In Xovê, a thread tells it what to record and hears it, without ever waiting** (`mod.rs`, `opened.rs`). What's said both ways is in `core/src/recording.rs`, and is checked by whoever reads it. It has 5 seconds to be ready, and then 2 to say anything: it does so 5 times a second, however quiet it is. One that's late, that dies or that says something else is ended, the picture goes on, the sound's track is taken away, and the person is told. `sharing.txt` says why.
- **Only a press on Share begins to record.** After a failure nothing is tried again until the next one, and a cut or the site never starts it.
- **It ends with Xovê, however Xovê ends:** it was given Xovê itself to watch. It has a second to let go of the sound, and then it ends itself. Xovê never waits for that.
- **What's late is left out.** What waits between the two programs has a limit, less than half a second, and so does what waits to be sent, a tenth: after that only the newest goes. So the sound stays with the picture.
- **Nobody else can come in.** The ways between the two have no name; the new program gets its ends of them, and nothing else that Xovê has open, nor its settings. It refuses when it wasn't opened by the same program as itself.
- **It never records Xovê,** nor a program that opened it, such as a terminal. A folder's window has no sound for the same reason: it's the desktop's, which opened nearly everything.
- **A program that Xovê opened counts as Xovê's own.** A browser that wasn't open before Xovê opened it to sign in may be missing from a screen's sound while all apps go.
- **Its tests record nothing and play nothing** (`share/src/tests/sound.rs`): what records is the test program itself, with made-up ears that behave, hang, die, flood or start late. `who_has_a_sound_here` only reads this PC's list of sounds, and only when it's asked for by its name.

## The window

It's a normal Windows window whose title bar is drawn by Xovê, so moving, snapping and resizing are Windows' own work.

- `app/src/frame.rs` is the only file that talks to Windows about it: which part is the bar, an edge or a button. It's checked by hand on a PC when Slint is updated.
- `app/src/place.rs` has the rules for where it opens, and `app/src/one.rs` keeps it to one at a time for each API.
- `app/src/window.rs` joins them to the screen's drawing, and puts the moving background behind the first screens and Home ([How it looks](docs/design.md#the-first-screens)). It's drawn with Direct3D: Vulkan stretches the picture and stops while the window is resized.
- Every window is drawn with one graphics device (`app/src/drawing.rs`), so a stream's picture can be in two of them at once, and the second one opens sooner. It's lost for all of them together, and the app that opens again makes a new one.
- When an edge is pulled outward, the new size is drawn before the window has it, so nothing empty shows.

## In the tray

The window's × leaves Xovê in Windows' tray. What the icon says, what closing means and what Windows says for it are rules in `core/src/tray.rs`; `app/src/tray.rs` carries them out.

- **The icon has six signs,** and shows the first that's true: I'm sharing, an update is needed, I'm signed out, something important about me, I'm in a room, I'm in none. They're drawn for each size and for a light or a dark taskbar (`design/src/tray.rs`). While I share, Xovê's button in the taskbar has the first one too.
- **A press on it opens Xovê, and the other button opens its menu** (`app/ui/tray.slint`), a window of Xovê's own that's made ahead and hidden. It has only what can be done now, is used with the mouse or the keyboard, and closes when another window is used. That's all the icon itself does: what's in the menu takes a real press in its window, and the microphone goes through [the same gate](#sharing-my-screen).
- **Closing the window when I only watch leaves the room,** and the seat is free at once. With my microphone, my camera or my screen on, I stay. The seat is also free when my last share ends while the window is closed. Windows says each once, and every time while I share (`closing`).
- **What's important is what changes what I may do in a room:** for now a new role. `Notice` is the one place to add to.
- **Exit ends everything,** and takes the icon away. Without an icon, as when Windows gives none, the × exits too.
- **"This computer", in Settings (`app/ui/my-settings.slint`), has two choices.** "Start with Windows" is Windows' own list of what it starts, read again each time the page opens, so it says what's true also when it was turned off in Windows. It starts with `--tray`, which opens no window and isn't a visit: after 3 days without one, Xovê asks who's there before it goes on. "Close to tray" is in `tray.json`, beside what Windows has said already. Once Xovê crashed, a third row is there, ["Crash logs"](#when-it-crashes).
- **What Windows says comes from the icon,** with a title, a line and a picture. `Icon::says` is its only way out. Buttons in it, and Xovê's own name and sign over it, need a program that's installed.
- **Out of sight, it also says what happens in my rooms:** someone is live, a seat is mine, someone asks to join, my request was accepted. `core/src/notify.rs` decides what is said, its words, what a press does and until when it's true; `app/src/tray/notify.rs` finds the picture and carries it out. The same person live again within 10 minutes isn't said. What's no longer true is taken away, and a press on it only opens Xovê.
- **A press on one does what the same press in the window would,** and never turns on my microphone, my camera or a share: `no_door_from_outside_starts_a_share` tries each. Windows doesn't say which one was pressed, so it's taken as the last.
- **"Notifications", in Settings, chooses them,** kept in `notifications.json`. Windows' own switch for every program is only read.
- **With the window closed nothing is drawn,** and nothing of the chat is made until the window is there again. `a_closed_window_rests` in `app/src/rooms/drawn.rs` measures it, by hand.

## When it crashes

It opens again by itself about a second later, where it was, and says nothing, unless I was sharing my screen: then it says that my share ended, once it's back in the room, with a button to share again. When it was behind another program, in the taskbar or only in the tray, it comes back there; in the tray it doesn't go back to the room, and Windows says it when a share ended. If it crashes again within a minute, opening it once more wouldn't help: then a screen says so, and waits for "Reopen Xovê". That goes back to the room too. Under it, "Copy the crash log" copies that crash and what the log says around it, and nothing else (`Crash::copied`).

A card that was reset can be away for a moment, and what draws the window is chosen once, when Xovê opens. So after a crash of a Xovê that a card drew, the new one looks for it for about 5 seconds before it leaves the drawing to the processor (`finds_card` in `app/src/window.rs`).

A program that crashed can't do any of that, so a second, hidden copy of Xovê waits for the first one to end (`app/src/watch.rs`). It takes about 4 MB and no processor. When Xovê ended by an error, that copy becomes the new Xovê. It has heard which room I was in, or was on the way back to, whether I was sharing and whether a card drew the window, and keeps that only in its memory. Closing Xovê, or ending it from the Task Manager, brings nothing back, not even when it crashes while it closes.

Each crash is written on the PC, in `crash.txt`, and sent to nobody (`app/src/crash.rs`): the time, the error, and where in the code. The last 20 are kept. In Settings, under "This computer", "Crash logs" says when the last one was, copies it with what the log says around it, and opens the folder. The row is there only once there was a crash. What's copied, there and on the crash screen, has no name, message or window's title: of an error, only the words of `Why` are in it (`to_hand_over`). The file keeps the error's own text. That it crashed, with what's known of why, is in [the log](#the-log) too. An error in any thread ends the program, so there's never a window that looks alive and isn't.

## The log

What Xovê did is written on the PC, for whoever helps with a problem, in `%LOCALAPPDATA%\Xove\<the API's name>\`. It's sent to nobody: Xovê only writes it, and a person decides who reads it.

| File | Says |
| --- | --- |
| `xove.txt` | Xovê's version, Windows' version, each graphics card with its driver, what draws the window, crashes, sleep, the connections to the API and to the video server with each cut, where the room's sound plays, and videos that can't be decoded |
| `sharing.txt` | My screen's share, its sound and my microphone: what encodes it, the pictures captured and sent in a second, why it fell back, and why it stopped |
| `camera.txt` | The same of my camera |

- **It can't say who, where or what.** No token, address, folder, window's title, program's name, person's name or code, room, chat or Windows user is ever in it. Each line is one of the kinds in `core/src/log.rs`, which hold numbers and words that are in the code already. A text made while Xovê runs doesn't compile there. Only a card's model and a place in the code are read from outside, word by word.
- **An error's text is never kept.** Windows, the video server and the API can put anything in theirs. `Why` looks in it for the words in its list, and for Windows' number for the error, and only those are written. A new error of ours goes in that list, and a test says when it's missing.
- **It never grows.** Each part is two files of 64 KB at most, such as `xove.txt` and `xove.old.txt`: a full one takes the older one's place. Nothing that was written is written again, so a crash or a power cut can only break the last line, which is then left out. The last lines before a power cut may be missing.
- **Nobody waits for it.** One thread writes (`app/src/log.rs`), and whoever says something only hands it over. Nothing is written for each picture: a share writes its first five seconds, then one every 30, and up to three more in between while it falls behind.
- **`log::text` gives all of it in order.** The crash screen and "Crash logs", in Settings, copy the part around the crash.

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
