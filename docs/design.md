# How it looks

Every colour, text style, icon and small piece of the app is made once, in `design/`. A window imports what it needs from `design/ui/design.slint` and draws none of its own.

```bash
./run pieces                       # opens a page with every piece, in every state
./run pieces --pictures <folder>   # saves that page as pictures in a folder that exists; add a name for only those
```

## Where things are

| In `design/ui/` | Holds |
| --- | --- |
| `tokens.slint` | The named values: `Colours`, `Type`, `Space`, `Sizes`, and `Motion`, how long everything that moves takes. The only file where a piece's colour, text style, size or time may be written. The room's own sizes and times are in `RoomSizes`, in `app/ui/room/watching.slint` |
| `words.slint` | Text in one of those styles, and the small label above a group |
| `icons.slint`, `icon.slint` | Every icon as lines on a 24 × 24 grid, and what draws them |
| `press.slint` | What anything pressable does with the mouse and the keyboard, a right-click and a drag too, and the shape that dips under a press |
| `motion.slint` | What fades in and out, the rows of a list that come and go, and the highlight that glides |
| `button.slint`, `field.slint`, `code.slint`, `dropdown.slint`, `switches.slint`, `slider.slint` | The pieces to press, fill in, choose and drag |
| `floating.slint`, `popover.slint` | What everything that floats shares: the panel, `Above`, and how a menu or a list opens, stays inside the window and leaves |
| `menu.slint`, `dialog.slint`, `toast.slint` | The three pieces that float. The line of toasts, and how long each stays, is in `design/src/toasts.rs` |
| `title-bar.slint` | The top of the window, with its cog and its three buttons, and what leaves full screen with Escape |
| `column.slint`, `column-field.slint`, `scene.slint` | The screens before Xovê is open: their column, what's written in it, and what's drawn behind and in it. The drawing itself is in `design/src/scene/` |
| `waits.slint`, `says.slint` | The logo when it says something, a wait's bar with its number and its funny line, and the words and the buttons that go under them. What's drawn is in `design/src/scene/` (`faces.rs`, `built.rs`, `bar.rs`), what moves it in `waits.rs` and the lines in `lines.rs`. None of it needs a graphics card or the app |
| `tile.slint`, `chips.slint`, `crop.slint` | A profile's pieces: the tiles of a picture and a banner, the accounts, and the photo to place: in its circle (`Crop`), or over what already shows it (`Placer`) |
| `tabs.slint` | Two or more parts of a screen, one at a time (`Tabs`), and a place that opens and closes (`Opens`) |
| `colours.slint`, `colour-picker.slint` | A banner's colours: the row of each, its dot on the banner, their locks, and the picker |
| `brands.slint` | The marks of the other networks, in the order of `Network::ALL` in `core/` |
| `neon.slint` | Small neon signs: where else someone is (`NeonAccount`, and only its tile, `NeonTile`), and what they are in a room (`RoleLight`, `RoleSign`). Their drawings are in `ui/neon/`, each with its light in it |
| `achievements.slint` | `AchievementSign`: an achievement as a neon sign, off, lit, or with its frame filled as far as it is |
| `long-name.slint` | Someone's name, cut at about 20 characters or at its place (`LongName`), or only at its place for an email or a window's title (`whole-place`). A cut one says itself whole over it, with the mouse or the keyboard on what it's in, or with the mouse on it when it's in nothing (`alone`) |
| `fitted-name.slint` | How wide a name is once it's cut, for what comes right after it (`FittedName`). Slint doesn't say |
| `passing-name.slint` | A name with little room that goes by once, to its end and back (`PassingName`) |
| `loading.slint` | What a list says while it's on its way, once half a second has passed (`Loading`) |
| `scroll.slint` | What scrolls inside its own piece, and rows that stop only at whole ones, with a slim bar (`WholeRows`, `SlimBar`) |
| `marks.slint`, `faces.slint`, `typing.slint`, `logo.slint` | Chips, counts, badges and tags; people and rooms; "is typing"; the logo, its sign alone, and Xovê's name |
| `copy.slint` | A button, or a line to press, that copies some words and says it did (`CopyButton`, `CopyLink`). What's long or slow to read is asked for at the press (`asks-first`) |
| `openers.slint` | Words that open a menu: the name at the top of a room, and someone's role in it |
| `app.slint`, `rail.slint`, `home.slint`, `light.slint` | Xovê once it's open: how big everything is, the bar on the left with the names beside it, Home with a room's card, and the light a room's picture gives |
| `page.slint`, `bench.slint`, `floats.slint` | The page above, and the windows the tests use. Not for the app |

The fonts are in `design/fonts/`, with their licences, and go inside the program: Wix Madefor Text for everything that is read, and IBM Plex Mono for numbers that change in place and for codes being typed, where every digit has the same width.

## The rules

- **Words look solid.** On a dark background thin or tiny letters look jagged, most of all on a small screen.
  - Nothing is lighter than medium (500). What's pressed and what names something, as a menu's rows, buttons, people, sections and titles, is semibold (600), and a page's or a dialog's title is bold (700).
  - No words are under 12 px, and they grow with the window. Only a number in a dot and the letters in a small face are smaller.
  - Quieter words are quieter by their colour, never by being faded or thin: `text`, then `text-mid`, then `text-muted`.
  - The name of a page or of a section has capitals, "Live Now". Buttons, menus and dialogs are sentences, "Create a room".
  - Somebody's letters are the same everywhere: the first of their first name and of their last. Someone with one name has one.
  - A name that doesn't fit is cut with "…" and says itself whole over it, under the mouse or the keyboard. One that fits says nothing more.
  - Where it's clear whose something is, no word says it: no "you" beside me at the foot of the people.
  - `design/tests/names.rs` checks the weights and sizes. How they look is checked at 1280 × 720, up close, before a change of words is shown to anyone.
- **One state, one look, everywhere.**

  | State | Look |
  | --- | --- |
  | Pointed at | It lights up: its fill, its edge and its quieter words. White pieces get darker |
  | Pressed | Darker. A button, a check or a tag also dips and springs back, and a toggle's knob stretches. Words stay still: Slint cuts letters while they change size |
  | Reached with the keyboard | A 2 px white outline. **Only the keyboard brings it:** a click never does, not even in a field, and it goes when the mouse gets to a piece |
  | Being written in | A field stays lit |
  | Off | Faded, and it doesn't react. Its hint still shows, with what it waits for when nothing else on the screen says it (`why`): "Already added". In a menu only its colour is quieter, so it and its "Soon" are still read |

- **Red means live,** and only that. The keyboard's outline is never red. Errors, a button that takes something away or stops it, the badge that counts what's waiting, and the window's × when pointed at have their own red, `bad`: dark enough for white words on it. Words and thin lines in red are `bad-words`, lighter, because `bad` is too dim to read over the dark.
- **Nothing lags or stretches.** What's on screen keeps its size and its place while the window is resized. A window that falls behind has something to fix, not to hide.
- **Icons have one line, 1.8 on their grid,** with round ends; 1.5 in the left bar, where they're bigger. The coffee cup has so much detail that it brings its own.
- **A sign is drawn, not written.** The × is an icon: as a letter it sits below the middle.
- **Things that overlap don't cross.** What's behind stops before what's in front, as in the `people` icon.
- **Something inside a round end is round too,** at the same distance all around, as the × in a tag.
- **Nothing is joined with "·".** Each value has its own place.
- **Nothing appears, leaves or changes from one moment to the next.** What opens arrives from what opened it, and leaves the same way: `Fades` keeps its place, `Stays` holds what is made only when it is needed until it has faded out, `Opens` and `Problem` open and close theirs. A row that's gone from a list fades out where it is, and then the ones under it take its place (`ListRow`, `and_who_leaves` in `app/src/rows.rs`): it can't be pressed meanwhile, and one that's back by then stays. What belongs to another room, or to whoever signed out, is gone at once. A highlight glides to its next place. What's turned on grows in. The times are in `Motion`.
- **A row that has more opens in place** (`more` of `ListRow`, `Asked` in `app/ui/invites.slint`). What someone wrote to join is on one line; only one that's cut has an arrow and opens, by a click or the keyboard, and Escape closes it. Its cut line goes, and the whole message comes in its place, already as wide as it will be: the row only uncovers it. The rows under it go down with it, its buttons stay where they are, and the page scrolls just enough to show it all (`brings` of `Scrolls`). A row that goes while it's open closes on its way.
- **Motion never makes anyone wait.** A choice acts at once, while its menu leaves.
- **The second click of two is never for the page that just came.** For half a second a new page doesn't take one right where the first was; the rest of it can be used at once. A step back or forward isn't a click, so the next press counts.
- **What doesn't fit scrolls inside its own piece,** with no bar to see (`Scrolls`). The piece stays where it is, and the window never scrolls. A page and the bar's rooms aren't cut at an edge with more past it: they fade into what's behind them (`fades`), and are whole at their end. They don't fade while the keyboard is in use: what it's on is seen whole. What the keyboard reaches always comes into sight.
- **Where nothing is cut to say there's more, a slim bar does** (`WholeRows`). Its rows are all as tall and it stops only at a whole one, as the cards and the apps do in the window to share. The bar is in the margin, so the rows keep their width, and it's there only when there's more. It can be dragged, and a press on it goes there.
- **Only "is typing", the sleeping logo and the cloth behind the first screens, Home and an empty room move by themselves.** The window is drawn again for as long as they do, so don't add another lightly. The cloth moves only while its window is the one in use, and otherwise costs nothing, once a screen that's coming has come.
- **What drifts slowly is drawn as lines, or on the graphics card.** Slint moves a picture by whole pixels, and those two by parts of one.
- **Nothing moves when Windows shows no animations.** Slint skips `animate` by itself. What repeats for ever has to look right standing still.
- **Quieter words can be read wherever they are:** at least 4.5 to 1. Muted ones (`text-muted`) are only for what's at rest; on a lit row or a lit field they become `text-mid`. A test counts it.
- **Something slow fades in its colour, not with `opacity`.** Slint moves what's half see-through by whole pixels, and slowly that stutters.
- **Flat.** What floats is one solid colour with a thin edge and a soft shadow, but a toast, which gives light and has none. Nothing is shaded to look raised. Only neon gives light of its own: a toast, LIVE, the red dot of a live room, and the light beside Home's logo.
- **Any other light comes from a picture that's on the screen,** never from chosen colours: a stream's (`ambilight.rs`), or a person's banner, which colours the cloth behind the first screens.
- **No panel blurs what's behind it,** for now.

## What floats

A window that uses any of these ends with `Above { }`, its last piece. It tells the others how big the window is, and shows the toasts.

- **The window** needs room for the biggest of them: they don't scroll, but for what's inside a dialog that says so, as the cards to share. The app's is never smaller than 1280 × 720, or than the screen's free space.
- **A menu** (`PopMenu`) goes inside what opens it, and takes its rows as a list. `open()` opens it beside that, with an arrow to its middle, or under it, `open-at(x, y)` at the pointer. It flips to stay inside the window, and says what was chosen by its `id`. One is open at a time. Where rows come and go by themselves, as people do in a room, one menu outside the list serves them all (`PersonMenu`, asked for through `PersonAt`): one inside a row would go with the row while it gives the keyboard back, and Slint stops the program there.
- **A list that opens under the mouse** (`HoverMenu`) has a menu's rows, and keeps no press from what's around it. What it does has another way for the keyboard.
- **A dialog** (`Dialog`) goes straight inside the window, never in a row or behind an `if`. It says what will happen before it does, and its question is always whole, on two lines when one is too short. One about a room or a person shows their picture, or their letters when there is none. `confirmed` is the only way anything changes: Cancel, the × and Escape close it. So does a click outside, unless something was typed. When it can't be undone, the keyboard starts on Cancel. What's written inside it, such as a field, goes under its title. One that shows pictures can be `wide`. It stays 24 px away from the window's edges, also while the window changes size: what can be smaller inside it is, down to its `min-height`, and scrolls in its own place. One that `waits` stays open after it's confirmed, `busy` until there's an answer: a no is said inside it, with what was written still there. One can have a second page (`page`, `on-page`): its title and its content come from the right while the first ones leave, with Back before the title, and Escape goes back first. One whose content changes height says by how much (`grows`): its top stays where it is, and its foot glides.
- **A toast** says one line, without taking the keyboard. It comes from Rust, through the window's `ToastLine`:

  | | Its colour and icon | It stays |
  | --- | --- | --- |
  | `note` | White, a circle with an i: neither good nor bad | 3 seconds |
  | `good` | Green, a circle with a check | 3 seconds |
  | `warning` | Yellow, a triangle: it went on, but there's something to know | 6 seconds |
  | `bad` | Red, a circle with a ×: it didn't work | 6 seconds |

  It's neon: its edge is a lit tube, almost white, and its colour shines out and in, the same all around. The words are in the middle. The icon is small and white, and says the kind to who can't tell the colours apart. The ones waiting are lit too, less the further back they are. One shows at a time, and up to two of the ones waiting are piled behind it. It stays while the mouse or the keyboard is on it.

## The top of the window

`TitleBar` is 36 px high, in the window's own colour, which is also every screen's background (`Colours.ground`), with no line under it, no logo and no app name.

- **In its middle, where the person is:** a room with its tile, or a page's name. It's centred on the window, takes at most 40% of it, and a longer name ends in "…". Before they're anywhere, it's empty.
- **At the left, back and forward,** in the app only, right over the bar on the left and as wide as it (`arrows`). They change what shows, as in a browser, and never the room I'm in. A page of a room's settings is a place too, and what isn't saved is asked about first. With nowhere to go they're dim. A press nudges the arrow the way it points. The mouse's own side buttons do the same.
- **At the right, minimize, maximize and close,** each 46 px wide like Windows' own, with signs in lines of whole pixels at any display scale. × turns red when pointed at.
- **Left of them, a cog when there's something to set** (`settings`): on the first screens, only the mouse's effect on the background. It opens a menu under it, which ends where the cog does. Without anything to set there's no cog.
- **In the app, Windows has the mouse over the bar,** or it couldn't show its layouts over maximize. So the window says which button is pointed at and pressed (`pointed`, `pressed`), and a press on the bar closes an open menu.
- **`FillsScreen` goes around everything in the window.** Escape leaves full screen, after closing whatever is open. When the piece that had the keyboard goes, `takes-the-keyboard` gives it back here, or Escape would reach nobody. Going to any other page leaves full screen too.

## The icon in the tray, and its menu

- **The icon is the logo, with its state in its colours** (`tray_icon`, `design/src/tray.rs`). White, or dark on a light taskbar, with the eye and the top right corner in the state's colour: red out of rooms, green in one, blue with two arrows around the eye when an update is needed, yellow with an exclamation in place of the corner for something important. All of it is red while I share, and grey with an empty eye signed out.
- **It's drawn for each size,** 16, 20, 24 and 32 px, and never made smaller from a bigger one: up to 24 px its corners end at the picture's edges, so their lines are whole pixels, and the exclamation stands apart from the eye.
- **Its menu is a menu of ours** (`app/ui/tray.slint`): 268 px wide, rows of 40 px, and at its top where I am and what I do there. It has only what can be done now; what can't for a moment is quiet. "Stop sharing" and "Turn off camera" are red. "Mute" and "Unmute" leave it open, and everything else closes it.
- **It's beside the icon,** 8 px from it and inside the screen's free part, at any side the taskbar is and at any scale. It's smaller only where it wouldn't fit.
- **It comes up 8 px and fades in, and only fades out.** Without a graphics card it's just there.

## What Windows says for Xovê

- **A title with who or what, and one line with where** (`core/src/notify.rs`): "Leo is live", "Sharing a screen in Sofá". Full neutral sentences, and what someone wrote is in quotes.
- **Its picture is the person's, round, or the room's, square with round corners** (`said_picture`, `design/src/said.rs`), drawn for the size Windows asks for. Without one it has their letters, as everywhere. What's about Xovê itself has Xovê's sign.
- **By the keyboard its first row is ready.** The arrows go around it, past what can't be used; Escape closes it, and the keyboard goes back to the icon.

## The bar on the left, and Home

- **Everything grows with the window,** in five steps: 1 at 1280 × 720 and 1.2 from 1920 × 1080 on (`App.part`). While the window's edge is held none is taken: when it's let go, everything goes to its new size together (`App.hold`). The cloth's squares never change size: a bigger window shows more of them.
- **`Rail` is a closed box under the title bar,** with an edge and round corners all around, as every panel beside it. From the top: the logo, which is Home and spreads its corners when it's pointed at, drawn whole (`SpreadingSign`), because it's too small there for squares to keep its shape; my rooms; a + that creates a room or takes a room code; and at the foot the icons and my face, whose menu has the way out.
- **A room** is its picture or its first two letters. A small red ring on its top right corner, as a neon tube, is someone live. That it's a favorite, or mine, is only heard by a screen reader: the bar has no sign for it.
- **What's open and the room I'm in are two marks,** and both can be on one room. Beside what's open, Home too, the bar's own edge is a neon tube, 2 px wide, and its light falls inwards, never outside the bar. The room I'm in has a neon frame, kept apart from its picture by a dark line so it's seen around any colour, and a soft glow around it, both in its picture's colours. Both blink on, as neon does (`Motion.strike`), and go out little by little. A tube's glass has some white in its colour, so it stands out from a picture of the same colour. Only the logo's red has none: it would turn pink (`Colours.glass`).
- **Pointing at a room lights the edge beside it too,** shorter and dimmer, and it grows from its middle when the room opens. Each has its own light, in its place: none travels up or down the bar. The room gets a shade lighter and 3% bigger.
- **The light is the picture's:** its main colour on the edge, and each side's own around it (`beside.rs`). A pale one's is made clearer. A picture with no colour gives white, and a room with only its letters the logo's red.
- **A room's photo is made as small as it's shown before it's drawn** (`fitted`): the graphics card would leave it grainy.
- **Only the rooms scroll.** The rest of the bar stays where it is.
- **`RailHint` shows the name of what's pointed at,** beside the bar, and glides from one to the next. When the rooms change, it's always the name of the one under the mouse. It's a piece of its own, placed after the page: Tab goes through the bar first, and the name still shows over the page.
- **What doesn't exist yet looks like the rest** and says "Soon", in its hint and to a screen reader. Pressing it does nothing.
- **`Home` has a card for each room, by what happens in it:** "Live Now", "Hanging Around" (people, nobody live) and "Offline" (empty), in the bar's order inside each part. A part with no rooms isn't there. `home.rs` says where each room goes (`home_plan!`), and the page only turns that into pixels.
- **Live cards fill their rows:** three at most, and none alone under others (4 are 2 and 2, 5 are 3 and 2). A live card has its streams above its line: two side by side, three as one tall and two over each other, four as two by two. 
  - A stream's picture is a small one of it, new every 10 to 15 seconds, each at its own moment. It fades in over the one before it in 0.7 s (`Motion.still-comes`), and its name and LIVE stay as they are.
  - Until there's one, and when whoever shares turned theirs off, its 32 × 18 colours fill its place, blurred until nothing in them can be told. Without those, it shows who it is.
- **A card glides to its new place when its room changes part,** and never because the window changes size (`HomePlan.turn`).
- **An empty room has no colours** until it's pointed at.
- **A card's line** is the room's photo, its name, what it's for, and the faces of who's there: five and how many more, or three when the card is narrow. I come first. Pointing at a face shows its name, and pointing at a name or a description that's cut shows it whole. An API that doesn't say who's there says how many, and words say that. A screen reader always hears the count, me first, and then the description: "You and 5 others are here. Anything, any night".
- **A face comes and goes little by little,** and the others make room. When a stream ends, the ones that stay show little by little in their new places. For that, a card's lists stay the same ones and only what's different changes in them (`keep_lists` in `app/src/rooms.rs`): a new list would make every piece again, and nothing could move.
- **LIVE is a neon sign** (`LiveSign`, `live-sign.svg`): red glass tubes on dark glass, each letter one line with a light middle, and a frame with a small gap. It's a picture and not text, so it's made for the size it's shown at. It springs up from nothing in a room that wasn't live, and flickers twice before it stays (`Motion.strike`, 0.9 s), as all the neon does.
- **Someone goes live in two steps:** first the room goes to its place, with nothing else moving, and then a ring of squares leaves LIVE and crosses the card, the picture grows out of squares right behind it, and a ring leaves the room's dot in the bar at the same moment. One more stream in a live room is the same, and the others make room for it first. The ring is like an LED screen: five reds, brighter in its middle, no glow and no white.
- **Rooms go live one at a time** (`Turns`): a second one waits, as it was, until the first is done. Two streams that arrive together in one room have one ring. After a while with no news from the API, everything is shown at once instead.
- **Going to another page is a wave of squares** from where the press was, or from the small picture on its way back to the room, in the room's own colours, or the logo's red going Home. The new page is behind it. It takes away a copy of the page that was there, made once at the press, before anything moves: Slint can't cut a page in any shape. Another press during a wave starts the next one at once, over what was there. The bar and the title bar show the new page at once, and nothing of a wave is ever over them: in the 64 px under the title bar its squares, and those of the page that goes, shrink to nothing, so it has no straight edge there.
- **Behind Home, and a room with nothing on its stage, there's cloth in squares,** grey and slow, also behind the bar. It fades out around the live cards, so nothing competes with them. It's drawn 30 times a second, only while it shows and the window is in use.
- **Home and the bar are drawn once, and kept as a picture** until something in them changes (`cache-rendering-hint`; not during a ring, which only the graphics card knows moves), or the cloth would have it all drawn again each time it moves. Home also stays behind a room's page: making its cards again would hold up the way back.
- **The ring and the cloth are drawn on the graphics card** (`Squares`, `scene/page.rs`, `page.wgsl`), as what's behind the first screens is. When Windows shows no animations, or without a graphics card, everything is just there. Without a card the processor draws the window (`drawn_by` in `app/src/window.rs`), only where something changed, and there's no cloth.
- **`Activity` is beside the cards:** who asks to join a room of mine, with the answer right there, then what happened. It keeps its place when there's nothing in it, and says "Nothing new" only once that's known. A long name ends in "…", and the words between two names are always whole and as close to a cut name as to a whole one. While an answer is on its way its buttons are off; then that person fades out, the ones below move up, and the keyboard goes on to the next one: to the same answer after mine, and to that person's words when someone else answered, where Enter does nothing. With nobody left it waits on the title. A screen reader hears whose each answer is: "Let in Leo".
- **"Earlier" is who was live in my rooms and who joined them,** the newest first: "Nina was live in Racing", and under it how long ago. Only the person's name stands out. Mine are there too, by my name. The list scrolls inside the box, and older ones come before its end is reached. A new one pushes the others down little by little, and one that's gone fades out before they close its place. So do those who ask, over them.
- **The keyboard goes through the cards as they're seen,** from the top of the page (`HomeSpot.order`), and not in the bar's order.
- **A room that moves in the bar glides to its new place,** slowly enough to be followed, while the others make room for it quickly. A new one fades in, on the bar and on Home. One that's gone fades out of the bar, and then the others close its place; its name beside the bar goes at once. None moves because the window changes size.
- **The room I'm in keeps its mark until another one lets me in.** One that another Xovê of mine is in has no mark here.
- **Home's two buttons have marks that move** when they're pointed at: the logo's corners open around a plus, and a code's boxes fill one after the other.

## A room's name, and its settings

- **`TitleMenu` is the room's name at the top of its page.** Pointed at, its arrow lights up, and turns while its menu is open. The menu has only what my role allows. What takes the room from my rooms is red and last: "Remove from my rooms".
- **What's asked goes with the screen it's about.** When the session ends, or another screen comes, every dialog and menu closes.
- **A menu that stays, on the left of a page, is made of `quiet` pills:** their words start at the left, and only the one that's open has a body. "Cancel" and "Save" show at the top right only when there's something to save.
- **A room's settings are for everyone in it, each with what their role allows.** What someone may not do isn't there, never greyed. The Owner has all of it. A Moderator has every page, without the room's deletion and the roles' arrows, and with Remove only on Members; the name is plain words, with "Only the owner can change the name." under the row's own name. A Member has only Members, called that in the room's menu too, with "Room" under the room's name. When my role changes the page changes at once, and one I may no longer see gives its place to Members.
- **The mouse's other button on a member opens their menu,** the one of the people list, and the row stays lit meanwhile. What it does is about the room whose members show, which may not be the one I'm in.
- **A setting is a row:** its name on the left, what changes it on the right, and a line under it. What's said under the name is one line, or two where it has to be whole (`wraps`): then the row is as tall as they need.
- **Xovê's own settings have the same form** (`app/ui/my-settings.slint`), from the cog in the bar, in my menu and in the tray's: "Notifications" has what Windows says for Xovê, and "This computer" what's about this PC. What's chosen there is kept at once, with nothing to save.
- **A row that belongs to the one over it is smaller:** 48 px, with a fainter line under it. They unfold when the choice they belong to is made, as the rooms under "Rooms I pick".
- **What a switch turns off stays, dimmed,** and can't be used. When Windows is what turned it off, the line says so in the warning colour, and a button to Windows' settings is in the switch's place.
- **"Description" is one line of up to 80 characters,** which may be empty. What's wrong with it shows under it while it's written, as with the name, and "Save" is off meanwhile.
- **"Voice" is one of three,** "Everyone", "Only who's streaming" and "Nobody", in the General page, and the line under it says what the chosen one does.
- **The admins' page has the same form** (`app/ui/admin.slint`), from the shield in the bar, which only they have. Its list takes the whole width, under its columns' names, and what's done to a room is in a menu at the end of its row. What has nothing to act on isn't in that menu; "Transfer room" stays, dimmed, and says why. A question follows its room while it's open: how many are live or in it is as it is now, and at none it closes and says so.
- **A menu and a dialog are never open together.** A dialog closes the menu that's open before it comes, and no menu opens under one.
- **How long something lasts is a row of five, and why is under it** (`HowLong` and `Reason` in `app/ui/room/how-long.slint`): four that are ready and "Custom", which opens a number and its unit under them. When it ends is said beside the row's name and follows what's chosen. The row fills its place, darker and with a field's corners (`fills` of `Choice`), as it's among fields.
- **`RoleChip` says a role with its colour.** The arrow is there only when it can be changed. The owner has a gold crown and not a dot: a dot looks like someone's status, and red is only for what is live.
- **A room's picture is square,** with round corners, and a person's is round. Without one there are the first two letters of its name. A name with no letters has its first emoji.
- **What can't be undone asks for the room's name,** written again.
- **Going anywhere with something not saved asks first,** and signing out says that it's lost. What's already being saved isn't lost, so nothing asks: if it fails, a toast says so. Closing the window and "Exit Xovê" ask too.
- **The card of a room I'm not in grows and shrinks to what it says** (`GatePage`), with its buttons at its foot. What's wrong with a code or a message goes with the first change that isn't wrong.
- **A button that waits for an answer says so** (`doing`): "Saving", "Creating", "Sending". It keeps the width of the longer of its words.
- **No row of a menu, and no button, ends in "…",** also when it opens a dialog: "Remove from my rooms", "Delete". The dialog says the rest.
- **One word for one thing:** Share my screen, Change what you share, Try again, Ask to join, picture (never image), no one (never nobody), Multiview (one word), Copy link, can't. A sentence ends with a full stop; what goes on, such as "Trying again", doesn't.
- **What can't be undone asks first:** removing someone, revoking an invite. The dialog says what happens, and the keyboard starts on "Cancel".
- **A list on its way isn't an empty page.** It says "Loading" when it takes more than half a second, and only an answer says that there's no one.
- **"Try again" is off while it tries,** and says "Trying again".
- **A time is said as a person would:** "Just now", "5 minutes ago", "3 hours ago" for today, then "Yesterday" by the calendar of this PC, and days, weeks, months and years. In "Earlier", a day of the last week is said by its name: "Friday" (`lately`). It's counted again each minute that it's on the screen (`since.rs`).
- **What's copied says so in its button,** for two seconds, and the button keeps its width. There's no toast for it.
- **A list that needs an answer has its buttons at the end of the row,** the white one last.
- **Bans and time-outs are two lists with a head each** (`bans.slint`), for the owner and the moderators: who, why, until or since when, by whom, and the button that ends it, at once. Anyone of them undoes any ban; "End time-out" isn't there for someone I may not act on. A row leaves when it's over, also by itself. A reason takes the lines it needs.

## Inside a room

Its pieces are the app's own, in `app/ui/room/`. Their sizes are in `RoomSizes`.

- **How loud each person is for me is mine alone.** It's forgotten when another account signs in, and isn't there when the first one comes back.
- **The people column is beside the bar,** a closed box like it, with the room's own colour from its top edge down, but not when it's folded. Whoever shares comes first, me too, with "you" beside my name. My two rows show the same line at any moment. I'm always at its foot, with my controls, and a press on me opens my menu, the same as my face's in the bar (`MyMenu`). It folds to faces, exactly as wide as the bar beside it (`Sizes.rail`), with a smaller LIVE over their feet, clear of the letters. At its top the room's square is the bar's own: as big (`Sizes.rail-room`), with the same corners and grey. One arrow folds it, and goes a little to the left under the mouse; folded, the room's picture opens it, and the keyboard goes from one to the other.
- **My controls are in one row at my foot:** microphone, headphones, camera and Share, spread evenly, then a thin upright line and Leave room at the end, in red: someone going out of a door (`Icons.exit`). "Sign out" keeps its arrow. Folded, I'm one of the others, with no line between, and under them are four icons with no circles, one over the other: microphone, headphones, one for sharing (`room/send.slint`), whose menu beside it has my screen and my camera, and Leave room (`app/ui/voice.slint`, with `RoundButton`). They're as big as the icons of the bar on the left, with the same line, and each is level with one at its foot; the way out is as big as my face there. Lit means that I'm sending it, so the headphones never are. What's off is crossed out, and one that can't be used now is dim and says why.
  - The headphones silence everything I hear in the room, for me alone. Turned on again, each person is as loud as before. They're on when Xovê opens, and stay as I left them in another room.
  - Their names say what a press does: "Mute microphone" or "Unmute microphone", and "Mute sound" or "Unmute sound" for the whole room. "Leave room" goes out of it for now, and the room stays among mine.
  - The microphone is off until I press it, in every room. The mouse's other button, or the menu key, lists the microphones there are, with a check on the one in use.
- **The room's bar is at the bottom middle** (`room/bar.slint`): microphone, its arrow and headphones; camera, its arrow and Share; the other options; Leave room. Each button is the column's own, with the same states and reasons. An arrow lists the microphones or the cameras, and turns nothing on. The options are the streams' settings, inviting people and the room's settings, and only what that person can open.
  - Over one stream, and in full screen, it's 20 px from the stream's foot (24 in a window of 1920), and leaves with the mouse at rest. It stays while the mouse or the keyboard is in it, or a menu of it is open.
  - Side by side it has a line of its own under the small ones, always in sight, and is as wide as two of them. The streams leave that line free. The settings and the switch end where the streams do, on the same height with one stream and with many.
  - In an empty room it's on the line of the column's buttons, always in sight.
  - An empty room's has no camera nor Share: they're in the middle of the stage. When someone starts they glide down into the bar in 0.48 s, and back up when nobody shares. For half a second after they come they take no press, which was meant for something else. With no animations they don't glide, and that half second is still there.
  - **On any other page while I'm in a room it's one box,** always in sight: 55 px tall (66 in a window of 1920), with the line and the corners of the bar on the left and its colour, but solid. Its foot is level with the small picture's, where that rests until it's moved (`RoomSizes.box-foot`). Its buttons are square, with a thin line between the groups and Exit in red at the end.
  - **The room comes first in it:** the bar's own square, its name, and under it who's there, as Home says it but shorter: "You and 5 others". A press goes back to the room as I left it. Under the mouse it lights as a shape of its own, as far from the box above, under and before it, and its square lights too.
  - The name has 125 px at most (150 in a window of 1920). A longer one goes by once when it comes, and again under the mouse or the keyboard, then rests at its beginning (`PassingName`). With no animations it stays still, and the button's hint has all of it. In a narrow window the name gives up its room first, until only the square is left.
- **Nothing is ever under the bar.** What has a list ends over it, and scrolls inside: Home's rooms and a room's settings. A toast stands 12 px over its middle (`Floating.foot`, `Floating.foot-aside`) and glides when it comes or goes. One that's so long that it would reach the cog and the views stands 12 px over those (`Floating.side-foot`, `Floating.side-from`), in full screen too. The small picture never rests on it, with its row (`Area::clear` in `core/src/pip.rs`): it slides the shortest way out, and passes over it only while it's held. So do what's small over the stage and the stream's own sound button.
- **Who belongs to the room and isn't in it is the last part of the list,** "Not here" (`room/away.slint`, `app/src/room/away.rs`), with their role, Owner and Moderators first, or to who looks after the room their time-out. They're faded until pointed at. The title folds them, and that's kept. In a closed room everyone is there. The folded column never has them. Their menu has nothing to hear and no Disconnect.
- **Someone who changes part of the list glides there** (`Glides`), and the rows they pass make room as they go. Where each one was is in `Stood`, as the row that leaves and the one that comes are two. Another room's list is just there.
- **A green ring is someone speaking** (`Colours.speaking`), and nothing else has that green: round their face in the people list, and round mine when I'm heard. It comes at once and dims slowly, so it doesn't blink between two words. Whoever I don't hear has none.
- **Someone's card** (`room/card.slint`, filled by `app/src/card.rs`) opens beside the list, over the stage, once the mouse or the keyboard rests on them.
  - It comes after 0.4 s, or 0.12 s from one person to the next, and leaves 0.25 s after the mouse left both the row and the card. Their row stays lit meanwhile. It leaves the way it came, fading towards the list.
  - A click on someone live watches them and closes it. On anyone else, or on who has the stage already, a click opens it at once. The mouse's other button closes it and opens their menu, which has "Watch" and "View profile" too. After either, it stays away until the mouse has left that person.
  - It never takes the keyboard by itself. The right arrow goes into it, Tab past its end comes back to the list, and Escape closes an open list first, then the card.
  - It opens with what the room knows. What they say of themselves comes softly, and is there at once the next time. What changes shows in place, and whoever leaves takes their card with them.
  - One line, exactly one point thick, goes round the card and its arrow, in the banner's own colours from left to right, a little lighter. The arrow has the banner's colour beside it.
- **What I may do about someone is under "Moderation" in their menu** (`PersonInside` in `room/people.slint`, and the menu of a message of theirs, under their name): Turn off mic, Mute stream, Stop stream, Time out or End time-out, Disconnect, Ban, the only red one. "Everyone", quiet at the right, tells the first two from "Mute for me". A microphone that's off and a screen without sound have no row. From one of two streams only that one stops; from the list, "Stop both streams". What I may not do, or makes no sense now, isn't there, and an open menu changes with my role. Time out and Ban ask first (`room/moderate.slint`); the others can be undone by their person, and happen at once. A toast says what was done, or the API's no.
- **Several people at once** (`room/several.slint`) come from the room's menu, under "Moderation": Stop streams and Disconnect people. Everyone is chosen at first, under one box for all of them, and the button counts: "Stop 3 streams". Whoever comes in while it's open isn't chosen, and whoever leaves is gone from it. What was refused is a toast of its own.
- **A menu's row that is for nothing now is `gone`:** it takes no place, and the keyboard passes it. The line and the name over its group stay with the group.
- **How long something lasts is one row of five** (`HowLong` in `room/how-long.slint`): four that are ready, and Custom, which opens a number and its unit under it. "Until tomorrow at 02:13" beside its name says what was chosen, and nothing that can't be is let through. `Choice` has `fills` for it: as wide as its place, every part the same, and a field's corners, as it's among fields. Why it's done (`Reason`) says who will read it.
- **A time-out says how much is left, in one unit,** as its person's only line: "Timed out, 5 hours left". The hint has the exact time. Where there's room, the time itself: the chat's place to write is a note, "Timed out until 22:13" with the reason, and the microphone, the camera and sharing are off and say the same. A picker that's open closes.
- **Banned is a card in the room's place** (`GateStep.banned`), with the reason. On any other page it's a toast, and the page stays. Whoever did it is never named: "A moderator", or "A Xovê admin".
- **A restricted room says it where it's felt** (`RailRoom.kept`), always with until when and why, and to its owner "Only Xovê can lift it.":
  - **No sharing** is on the stage, which is empty then, with the sleeping logo and nothing to start a share with. The microphone stays, except where only who streams speaks: it says that no share can come.
  - **No new people** is a box over the people (`room/restricted.slint`), as the stage is in use. It has the look of the chat's note for a time-out. With the people folded it's a mark with a hint.
  - **Closed** is on the stage too, with nobody in the list and no way in. In the bar its room is dimmed, and on Home it's with the offline ones, with until when in the place of who is there.
  - **What can't be done because of it is off, and says why there:** in a menu on a second line under its name, so the name is never cut, and on a button in its hint.
  - **Someone outside** reads a card like the other ones of a room (`GateStep.restricted`): that it takes nobody and until when, and never why. `GateStep.deleted` is the same card, for a room that's gone.
- **What someone is in a room is a small light:** a gold crown for its owner, a purple shield for a moderator, a grey person for a member. Everyone has one. Only the owner has the + that gives a role and the × that takes it, and the light changes once the API said yes.
- **One stream has the stage in its own shape too,** as big as it fits, with the cloth and its light around it and no bars. Going to one of another shape, the first goes in squares while the other comes in squares in its place. From outside it's 16:9, as its cover is. What's under it (the small ones, and the switch between one and many with full screen beside it) shares one middle line and never moves. The row never goes under the switch: with less room it's beside the middle, and with too little for that all of them are smaller, on the same line.
- **The stage's light is the stream's own** (`scene/light.rs`): its colours just inside each edge, moving a little after it. It comes through the glass of the people column and of the bar on the left (`Colours.bar-glass`), under what's written there, and stays off the window's bar. The top of the people column, with the room's own colour, is solid.
- **The streams light the room, and the cloth goes quiet** (`Squares.streams`): a third of its light, half of that again at the foot, and the squares nearest the stream take a little of its colours. Its folds are only ever behind, never on a stream, and behind glass there's little of it. The stage's settings turn it off and set its strength. Without a graphics card there is none. Side by side, the cloth makes room for each one, follows it while it glides, and takes the colours of the nearest.
- **Who's watching is the faces in the stream's name** (`room/watchers.slint`), only while one stream is alone: five at most, each over half of the one before, and with more people four and how many the others are. I'm the first when I watch. A new one comes softly and the name makes room for it. With the mouse or the keyboard on them, a list has everyone's name, over all that's on the stage: what doesn't fit scrolls in it, with the wheel or the arrows, and Escape closes it. A click there is still the stage's.
- **What's over a video sits on dark glass** (`Glass`), and leaves soon after the mouse rests. It stays while the keyboard is in use.
- **Side by side, each is whole in its own shape, and all are as big as they fit** (`tiles.rs`). Every way to put them in rows or in columns, in their order, is tried, and the one with the biggest middle size wins: two are a pile in a wide window, and three or four in a narrow one. Two of one shape are always the same size.
- **With no small ones, they have their row's place too,** down to the bar's line.
- **A tile glides to its new place** when one comes or goes or another shape stays for half a second (`shapes.rs`), and never because the window changes size. While the window's edge is held they keep their rows; let go, they glide to better ones when there are any.
- **What moves together has one clock.** When the people fold, the streams are told where they'll be at the end and go there at the same pace, and the cloth reads their place in every frame. One that follows an edge on its way starts again in each frame: it comes late, goes too far and turns back.
- **One that starts comes in squares once the others made room, and one that ends goes in squares before they take its place.** From one to all, the small ones grow from the row to their places.
- **One let go nowhere goes home** from under the mouse, big or small.
- **Multiview is the streams I chose, in their order** (`view.rs`), for each room, kept on this PC. Whoever stops keeps their place in it. Until I choose, it's every stream. A click on one of them watches it alone, and the button brings mine back; pressed again, it's everyone, and mine is forgotten.
- **Two quick clicks on one of many fill the screen with it,** whatever comes under the mouse after the first.
- **Before the multiview button is pressed, the stage says what it does** (`room/next.slint`): the mouse or the keyboard on it for a moment shows each one's place with a white line, the ones in the row that go there with the same line, and the others dark. It goes at the press. The button says "Multiview", or "Show all streams" when some are left in the row and a press brings them.
- **A small one that's in my multiview has it drawn in its corner** (`MineMark`), with its own place white. It's always there, and a press takes that one out.
- **What I do on the stage can be taken back,** with Ctrl+Z, and done again with Ctrl+Shift+Z or Ctrl+Y: the last 20 steps in this room. Streams that start or end are no step.
- **One dropped on another changes places with it.** Only that: I still hear the same one, and the people stay in their order.
- **Whoever is on the stage isn't in the row.** A click on a small one watches it alone, and two quick ones do the same as one. Dropped on one that's alone, those two are my multiview from then on; dropped on many, it's one more. Its button adds it to mine, or begins a new one beside a stream that isn't in it.
- **The row is one line of five whole small ones, and the others wait in a pile at each end that needs one** (`room/row.slint`, its arithmetic in `room/row.rs`). A pile is the next stream's own picture, darker, with up to two more behind it, and says how many wait there over an arrow. The row is always as wide: a pile takes its room from the small ones beside it, which stay as tall, so what's a little out of 16:9 is cut at its edges there.
  - A press on a pile moves a page, and the mouse's wheel one stream. The row slides in 0.35 s, a pile that comes or goes fades while the others give it their room or take it, and what's on top of a pile changes in squares from its middle. Under the mouse or the keyboard a pile is brighter, opens a little, and its arrow moves.
  - It never moves by itself: watching one of them leaves the rest where it was. Only a place that opens for a stream on its way back to the row brings itself into sight, and the row goes back if nothing is let go in it.
  - One that goes into a pile with the keyboard on it leaves the keyboard on the pile, and a pile that goes leaves it on the small one beside it. Tab goes only through what shows. A stream that waits in a pile grows to the stage from that pile, and with the mouse on the multiview button a pile has the white line when some of its streams go there.
- **A stream doesn't say it's LIVE:** it's on the stage, so it is. The neon sign is for the people and Home.
- **Whatever goes to another place comes there in squares,** on the stage and in the row, however it got there: pressed, dragged, added, taken out, or from one to all. One that already played is quick (0.45 s, `Arrival::quick`), and one that takes another's place is a swap: when the stage and what's small over it change places, both ripple together.
- **How loud a stream is, is a round button** (`Sound`). Under the mouse or the keyboard it opens into its line, and closes after.
- **A small one's buttons are inside it,** in its upper corners: its sound at the left, and at the right the swap and multiview. The mouse's other button opens its person's menu, as in the list, and on a big one too, wherever it is on it.
- **In a room where everyone speaks, a voice belongs to its person and not to their stream:** the button of a stream is only its own sound, and the menu of a person is both, also for who shares nothing.
- **What's over a stream leaves with the mouse at rest,** in both views.
- **What's over the stage doesn't cover its controls,** unless it's so big that there's no room beside it: the name, the sound and my share's buttons go beside the small one, and glide back when it's gone.
- **In full screen the mouse's pointer goes with the controls,** and comes back with them.
- **Ctrl and an arrow change the places of two streams,** from the buttons of one of them, as a drag does.
- **The lines under a name take turns only while the window is in use.**
- **The streams' settings are beside the views, in a circle of their own:** the cog isn't a view, and is for all the streams: the quality they come in, and the stage's glow. In full screen, where there's no switch, they're at the stage's lower right, by the way out.
- **Full screen has one way in,** beside the switch, and one way out, at the stage's lower right, which leaves with the mouse at rest. Its four corners point out to go in, and turn to point in as it fills (`FullMark`); under the mouse they go a little that way.
- **The small one over the stage** (`room/corner.slint`) goes anywhere on it, at any size, and never past its edge. Any side or corner pulls it, the opposite one stays where it is, and its shape never changes. Under the mouse it rises a little, with a shadow, a thin line, its two buttons and a grip cut into its lower left; without it there's only the picture. Folded, it glides into a round button in the stage's corner, isn't downloaded, and opens again where it was. The arrows move it. Its place and size are kept, as parts of the stage.
- **A small one can be dragged to the stage,** and a tile back to the row. Only the stage takes it, wherever the mouse is on it, and Escape puts back what's being dragged. So it does with the size of the one over the stage. What takes it says so before it's let go: in the row a place in dashes opens where it will be, the others move aside, and it lights up when the tile is over the row. When the streams are there too, only the place itself takes it.
- **With nobody sharing** there's the logo asleep, over the same cloth as Home's. It's calm around the words or the card (`CalmAround`), and fades when a stream takes the stage.

### A room's chat

- **It's the people's pair,** at the other side: the same glass, corners and top, and nothing of it is ever over a stream. Its sizes are in `RoomSizes`, as the room's others.
- **Opening, the streams make room and then it comes down from its top; hiding, it folds up and then they grow.** The two overlap a little, so nothing stops between them. It's laid out once at its full size, and only the edge that it's cut at moves: its words are never wrapped again on the way. What follows the streams' edge (the switch, the small ones, the words of an empty stage) goes with it. Nothing bounces.
- **Hidden, a button stays** at the top right with how many came, in a line of its own over the streams. With the chat there one stream is at the top of the page, and the small ones right under it.
- **A name has the main colour of its picture,** always as light (`app/src/room/chat/ink.rs`). With no picture it's one of four, the person's own. A grey picture leaves it plain.
- **What one person writes in one minute is one block,** with one face and one name.
- **A message that stays as it was is kept as a picture,** and one far from sight isn't drawn: the whole window is drawn again for every small movement, and its words would cost the most of it.
- **An emoji alone begins where words do,** and has the height of a line: Windows' have some nothing around them, which is taken out.
- **What can be done with a message is over its corner,** only under the mouse or the keyboard, and only on one while its menu or its emojis are open.
- **Reactions are squares,** each on its own, half out under the message. Those that don't fit aren't squeezed: four whole ones and an arrow, which slides the next four in and, at the end, turns and goes back to the first. Mine are lit. A hint says who, me first.
- **Who is typing has a line of its own over the box,** always there, so nothing moves when it comes (`Typing`). Three short strips come first, in the faces' column, and then the words, where every message starts. Each strip is a dark red tube; lit, its foot is almost white with the red around it, and a beam goes up from it. That contrast is what makes it light, not how far it glows. They light at once and fade, by chance: each on its own clock, in short bursts with a rest after (`design/src/typing.rs`). Where Windows shows no animations they're dark and still.
- **Emojis are Windows' own,** in colour. Alone in a message, up to six are big.
- **A link is as light as the words, with a line under it,** and it always shows where it goes.

### Picture in picture

What I was watching goes along, small, when I leave the room's page (`app/ui/pip.slint`). It comes only when I was watching already, and I stay in the room.

- **Of several, the one I last watched or listened to goes along,** and the rest of my multiview is there when I'm back.
- **It goes anywhere in the window and never past its edges,** 10 px from them. A drag moves it, and any corner pulls it: the opposite one stays, and its shape never changes. It's 360 px wide at first, between 233 and 800, and a tall one covers as much. Its place and size are kept, as parts of the window, so a smaller window keeps it inside. Escape puts back what's being dragged or pulled.
- **A click on the picture does nothing,** so nobody leaves by accident.
- **With the mouse or the keyboard on it, its controls show:** who it is, "Back to the room" in the middle, "Close" at the right, and the stage's own sound. My own share has nothing in its place: it stops from my controls. "Close" only takes the picture away. It comes again the next time I leave the room's page.
- **Their camera, or their screen, is over its corner,** with a button that swaps the two.
- **Its row has everybody else who's live, one small one for each person,** as wide as the picture, above it, or under it when only there's room. Two to five of them fit, and the others wait in the room's own piles. The one that's chosen and the one it showed change places, so the row stays where it was. Those that don't fill it are on the picture's middle. When someone comes or goes they all glide to their new places by one clock, and while the picture changes its size they're on its middle in every frame. Its videos come only while it's looked at, and for 3 seconds more: until then each has its last picture.
- **On its way from the stage only the picture travels,** in 0.35 s. The stage's buttons, small ones and camera are gone at once, also from the copy the page's wave takes away, and the picture's own come when it lands.
- **Back on the stage nothing grows across the room.** The small one goes in squares, and the stream comes in squares where the stage is, from where the small one was. Then come its name, its buttons and its camera. The page's wave starts from the small one too, and stays ahead of the stream's squares (`along` in `scene/page.rs`), so nothing of the page before is left where they have been.
- **When what it shows ends, the next one takes its place** in the ripple, and the last one goes in squares.
- **Over other programs it's the same piece** (`app/ui/over.slint`), with the same row, piles, corners and shadow, on any screen, 10 px from the edges of its free part. It goes there by itself when Xovê is out of sight, minimized or more than half covered, and comes back inside, or to the stage, once Xovê is in sight again. A program on another screen changes nothing. "Auto picture in picture", in the stream's settings, turns that off: then only the button puts it out. A window of Xovê's own isn't another program.
- **"Picture in picture", at the top middle of the stream,** puts it out by hand, also with Xovê in front. It then stays out until it's brought back. It goes no lower than the stage, so what's under the stream can still be used.
- **Meanwhile the stage says where the stream is:** "Bia's screen is in picture in picture", with "Exit picture in picture" under it. In the room the small one's × does the same, and it has no "Back to the room" there. Coming back is as from another page: in squares.
- **Between Xovê and the other programs it glides from where it was.** On another screen it fades in, because nothing can be seen going from one to the other.
- **There, and only there, my controls are at its foot** (`room/over-box.slint`): Home's box, small, 44 px tall in a window of 1920. It shows and hides with the picture's other controls, so nothing of it is drawn over a game.
  - **Its buttons never shrink.** From 620 px wide: microphone and headphones, camera and Share, options and Leave room. From 400 one button shares both, as where the people are folded. Under that there are the microphone, options and Leave room. It goes back to fewer only 12 px under each, so a hand that holds a corner there doesn't turn them on and off.
  - **Its options have first what doesn't fit,** then which microphone and which camera, with the name of the one in use, and "Invite people". An arrow says that a row opens another menu (`Entry.opens`). It opens whole, over its button or under it, wherever the screen has room, and goes when the mouse has been off it for a moment: a press outside is the other program's.
  - **It's in the middle, and moves only as much as it has to,** 8 px clear of the small camera. The sound stays at the left, and its slider pushes the box. Where that has no more room, the box is gone until the slider closes. In a picture too narrow for all of them it's over the others, and not beside.
  - **Only what needs Xovê brings it to the front,** in the room: "Share my screen" and "Change source", with the picker open, "Sound settings" and "Invite people". The microphone, the headphones, the camera, "Stop sharing" and Leave room leave the other program with the keyboard.
- **Its keyboard:** Tab reaches it, Space and Enter go back to the room, the arrows move it, and + and - change its size. A screen reader has its size as a slider.
- When Windows shows no animations all of it changes at once.

### A stream in squares

What's drawn on the graphics card is in `scene/arrive.rs` and `arrive.wgsl`; how far along it is, in `streams/arrival.rs`.

- **While it waits, a stream is still, even squares,** on the same lines as the cloth's. They never move by themselves. Without any colours of it yet they're nearly as dark as the room, and never grey.
- **Once it runs, the squares grow into the picture,** in 0.9 s. Hidden waves decide which ones go first: they're only a map, and never seen.
- **From one stream to another there's one ripple,** 0.38 s, from the small one that was pressed. It can also come out of nothing, or go into it (`Nothing`), as the small picture does on its way back. There's always a picture: the small one, bigger, if the sharp one is late. Nobody waits for a flourish.
- **One that's slow to come says so after a second,** over its squares, on dark glass: "Loading Bia's screen". One in a kind of video that this PC can't show says that instead: "Bia's screen can't be shown".
- **The last one goes in squares too,** and only then come the words of an empty stage. In full screen, that's when it ends.
- **When someone starts with nobody sharing, the cloth opens** where the stream will be, in the same waves.
- **Its corners are cut in its own drawing,** not by Slint's `clip`. Slint keeps what's inside a round clip as a picture, and doesn't see that this one was drawn over in its place.
- When Windows shows no animations, or without a graphics card, the picture is just there.

### What went wrong is said

- **A lost connection is one line at the top of what plays,** inside its picture and never across its edge, in full screen too: "Connection lost. Trying again". It fades in, keeps its words while it leaves, and covers no button. The room stays as it was. A server's own error is never shown.
- **A room that's gone is said:** "You are no longer in Sofá.", as a toast, on the way to Home. Not when I left it or deleted it myself.
- **What couldn't be read isn't "nothing":** Activity says that it couldn't load who is asking to join, and asks again by itself every 5 seconds.
- **What's about one room is said only on its page:** why it didn't let me in, and trouble with its video. A room from outside that couldn't be loaded is asked for again every 5 seconds, and until then says how many are there.
- **An answer finds whoever asked for it.** An invite that was made, or failed, after its panel closed is said as a toast. A link that no longer works isn't offered.

### A room from outside

- **A click on a room opens it without joining.** Everything is where it is inside: who is there, who is live, the stage and the small ones. Only the squares and what the stage says are different, so joining moves nothing.
- **The people can't be pressed** there, and don't light up.
- **A stream is only its cover:** 32 × 18 colours, going softly into each other, made on its sharer's PC every 15 seconds when they changed. Never its picture, and no sound. The small ones can't be pressed.
- **What the stage says has no panel** (`room/waiting.slint`). The squares get smaller and darker towards the words until there are none, in the words' own shape; with nobody sharing, the cloth goes calm instead. Its two lines change in place: the new one rises a little as the last one goes.
- **A press is answered at once.** "Joining" comes on the press, leaving the queue shows the room without me before the API answers, and so does every other press, also while the API still answers the last one. Joining that takes over a second can be cancelled: "Cancel" opens its place beside the button, and does nothing for its first half second, as it opens where the mouse just was. A held seat can be declined while it's being taken.
- **Long names end in "…"** where the stage does. A screen reader says all of them.
- **Over the words there's a mark** (`room/marks.slint`), and each one moves only for a reason, and rests while Xovê isn't the window in use:
  - who is live: their faces, each in a neon ring apart from the picture, and a light that passes from one to the next.
  - the queue: people as neon tubes, me in red, by a door that never moves, only its frame. It's red, and green while someone goes in; then everyone takes a step.
  - the seat that's held for me: a ring that empties with the seconds, from green to yellow to red, and beats in the last ten.
  - nobody sharing: the logo asleep.
- **At the foot of the people I'm faded, with "Snooping",** in words that can still be read, and the same button as on the stage.

## A person's page

`app/ui/profile-page/`. Mine and everyone else's are one page, and mine is changed right on it. Its own sizes are `PageSizes`, in `tokens.slint`.

- **The header is their banner, whole and solid,** and its foot fades into the page's ground: nothing behind the page comes through a picture. On it is who they are, each thing on a line of its own: the name, the code, what they say of themselves and since when they're here. Only the face has a ring, of the ground's colour.
- **The cloth is behind it at 0.4 of Home's** (`BEHIND_A_PERSON`, `scene/page.rs`), seen only between the panels. It's calm around the words on the banner (`CalmAroundPerson`). Panels are solid, so no word has squares under it.
- **The wave into it has the banner's colours.** From one person to another there's one too. A page that comes with no wave rises 8 px and fades in.
- **At the left where else they are and our rooms, each as tall as it needs,** what they did in the middle, and what's written to them at the right. When there's nothing of it that I may see, there's no empty panel and no reason: the comments come beside the left column, 560 px wide at most, because a longer line isn't read well.
- **Statistics are one big number and three small boxes,** each with a sign in its colour. The numbers count up as the page opens, in 0.75 s. Less than an hour is written in minutes, and nothing is ever rounded up.
- **Achievements are neon signs** (`AchievementSign`, `achievements.slint`, drawn in `ui/achievements/`), a colour for what each is about: purple for streaming, blue for watching, gold for rooms, pink for talking. The founder's is red, the one red here that isn't live. They're all there from the start, switched off. Then the earned ones light one after the other, 70 ms apart, each with a short flicker of 0.55 s. Once the last is on, the frames of those on their way fill clockwise to where they are, and so do the two bars under "Closest": 0.8 s, 45 ms apart. All of it is worked out from one clock that stops, so nothing is drawn at rest. It waits 0.42 s for the page's wave.
- **What an achievement asks for is over it when it's pointed at,** with the day it was earned or how far along it is. "Closest" isn't there when the window has no room for it.
- **Founder and Admin are at the banner's top right,** each a neon sign like a role's.
- **What someone hasn't filled in isn't there,** but on mine, where a dashed button adds it.
- **Another network is a row** with its neon tile, the name there and the network's. Pointed at, the tile's light comes up (`NeonTile`), as a neon sign's in the card does.
- **A name has the main colour of its picture,** as in the chat. It opens that person's page.
- **What can be done with a comment shows when it's pointed at, or by the keyboard.** The buttons hang 7 px over its top edge, where there are no words.
- **Where a comment is written has no face,** so the words and the emojis start on one line. It has two lines and grows to six, then scrolls inside. How many letters are left is said from the last 50. What went wrong takes that place, and the words stay.
- **LIVE is a button there,** when it's in a room of mine. It's as tall as a capital of the name and level with it, with the arrow between them or without. Its card grows out of it, with its tip under the middle of the sign, and is a button too. In it are the stream's colours, so blurred that nothing can be told, or their face when there are none yet. Pressed, it goes to the room, never into it. Pointed at, its tubes burn more: a second picture of the same drawing (`live-sign-lit.svg`) comes up over it in 0.14 s.
- **Changing it moves as little as it can.** A name and a text become fields where they are, in the same letters (`OverField`). A big word is centred by its letters and not by its line (`Field.lift`), so it's a little over the middle when it has a "g". When there's more to say on the banner, such as why a name is refused, the header grows and all under it goes down with it, so the first line keeps its distance from the top. What can't be changed goes down to 30% and takes no press, over panels that stay solid. A picture and a banner are moved where they are, with their tools beside them. One Save for all of it, and it waits while something is still open.
- **Whoever isn't there any more has Xovê's logo looking for them** (`lost`, `design/src/scene/lost.rs`), in squares: its eye closes, its ring shrinks into a small magnifying glass that looks around inside the four corners, and grows back with a red question mark for an eye. Once, in 3.7 s, and then it's still. Everything in it is a line of the same softness, and the handle never touches the lens. The dark around it is round.

## A room I'm not in yet

- **One card in the middle, in Home's place:** the room's picture, its name, one line, and what I can do. It's the same card while I ask, wait and am answered. "Back to Home" is always there.
- **A code is written in its boxes,** wherever one is asked for. Pasting a whole link fills them.

## Choosing what to share

A wide dialog (`SharePicker` in `app/ui/sharing.slint`): windows, three in a row, or screens, two in a row; under them the quality, the frame rate and the mode, and the sound last, once that's offered.

- **Nothing is chosen for the person,** so nobody shares the wrong window by pressing twice. While something is shared, the picker opens on it, and the same dialog changes any of it.
- **It has no strip of buttons and no "Cancel"** (`Dialog.footless`): the action is at the right end of the settings, level with them and as tall. Until something is chosen it's dark and quiet (`Button.wakes`), and its hint says "Choose what to share"; then it turns white. The × and Escape close it. The keyboard starts on "What to share".
- **What's chosen has a white outline and a lighter card.** It's the one place where the outline isn't the keyboard's.
- **Tab comes to the cards once,** at what's chosen, or at the first one. The arrows, Home and End choose another, and it comes into sight. When the card that has the keyboard closes, the one now at its place gets it and isn't chosen; with none left, "What to share" does.
- **A card never moves** while the picker is open: a new window comes last, and one that closed goes.
- **A picture keeps its shape** inside 16 by 9, and fades in when it comes. Before it, or without one, its program's icon is there.
- **It's reached from two places:** the button of an empty stage and the one among my controls. My own screen has no buttons of its own for it: my controls are always there, whoever is on the stage and on every page.
- **While I share, the button among my controls is lit and opens a small menu:** "Change source", "Sound settings" once the sound is offered, with its speaker crossed while it's off, and "Stop sharing" in red. So it can be stopped whoever is on the stage.
- **Opened to change something, it shows what's shared now.** What was chosen before closing it is gone.
- **My own screen is on the stage and in the row like any other,** with no sound to change. When it's the screen this window is on, it says so instead of showing itself inside itself: "You are sharing the screen this window is on".
- **Its sound goes with it, unless it's off.** The round speaker turns it on and off, and nothing else does. After it, a window says "App sound", which is only words. A screen says which apps go, and that's a button with an arrow: "All apps", "All but Discord", "2 apps blocked", "No apps", "Discord" or "3 apps". Off, its words are grey and it can't be opened. Its place is as wide for both, so nothing beside it moves. When it can't be recorded the picture goes on, and a line says "The sound could not be recorded. Now sharing without it."
- **"Home preview" is whether my rooms' members see a small picture of it on Home,** or only its colours. In the share window it's across from "Windows" and "Screens", made as the sound is: a round button with an eye, which alone is pressed, and its words. Off, the eye is crossed and the words dim. In my share's menu and my camera's it's a switch, and the menu stays open. Its words don't say all of it, so a hint does, under it or beside its row. One choice for my screen and my camera, on at first, and it stays as it was left.
- **My camera has a button of its own,** beside Share (`CameraControl` in `app/ui/camera.slint`). A press turns it on and another one off, with no dialog. It's lit while the camera is on, with the same icon, as Share is. Its right click, or the keyboard's menu key, opens the cameras there are: choosing one is for the next time, and changes the one that's on.
- **An empty stage has both ways to begin,** under "Share a screen or a camera to start": a dark "Turn on camera" that does what the one among my controls does (`CameraButton`), and the white "Share my screen", as tall, in the order they have there. The camera's is one whole button, and the arrow at its right end is only a sign. The cameras open under it (`HoverMenu`) while the mouse is on it, after 0.12 s, stay while the mouse goes to them, and go 0.2 s after it has left both. The down arrow opens them for the keyboard, and Escape closes them. A press on one turns that one on and keeps it for the next time; the button turns on the one with the check. Pointing at them turns nothing on. They're side by side and centred, and one over the other only where the stage is too narrow for both. Each says "Starting" in its own place, and neither moves the other.
- **My camera is on the stage and in the row like any other,** with no sound to change, and as the others see it: not turned round as in a mirror.
- **When it can't be turned on, one short line says why,** and the next press tries again: "Your camera is in use by another program.", "Your camera is blocked in Windows' privacy settings.", "No camera was found." When it ends with nobody pressing, a line says so too: "Your camera was disconnected.", "Your camera was turned off."
- **It's as tall as what's in it:** one row of windows or two, and then they scroll; or a screen's card. It goes from one to the other in 240 ms with its top in its place. Until the windows are known there's room for two rows. In a small window it's the cards' place that gets smaller, and everything else in it stays in sight. A card is never taller than that place, so one is always seen whole.
- **The apps that go with a screen are on a second page of it, "Sound"** (`AppsPage`), exactly as tall as the screens' page, with its line and its button in the same places. It has a search that says how many there are, "All apps" with a tick, a dash or nothing, and a card for each app, two in a row, four rows in sight. The ones that play come first, and then by name. They keep their places while it's open: who plays is said again every second, and a new one comes last. One I turned off is there while it's closed too, so that it can be turned on again.
- **"All apps" also decides about the ones that open later.** With a tick or a dash they go; from nothing, only the ones I turn on do.
- **While I share, "Sound settings" opens that page by itself, "Stream sound"** (`app/ui/sharing.slint`), with no Back, and "Screen sound" at its foot to turn all of it off, which greys the apps. Each press there counts at once. For a window there's only "App sound". It goes when the share ends.
- **A share that a crash, the PC's sleep, a lost seat or a cut of a minute ended is said, and never starts again by itself.** Back in the room, once sharing is possible, a dialog says "Your share ended", with "Share my screen", which opens the picker. It goes away during a cut and comes back after it. With another room, or none, it's forgotten.

## The first screens

Before Xovê is open there's only a column in the middle of the window, with no card: opening, signing in, "Continue in your browser", "Is this you?", asking to join and waiting for the answer, setting up the profile, and why Xovê can't go on. `Column` has everything they share, and what's in it changes.

- **It's drawn for a window of 1920 × 1080, and grows and shrinks with the real one** (`Scene.part`), from two thirds to four thirds of its size. It goes in steps of a twelfth: words that change size all the way through a resize are hard to look at.
- **Everything is centred,** except a field's label and what's typed in it. `ColumnWords` keeps the title and what it explains together, and `ColumnActions` what there's to do, at a distance. `ColumnButton` is as wide as the column whatever it says, `GoogleButton` is one with Google's mark, in Google's own shape and colours as its rules ask, and `ColumnFoot` is the way out, a line to press under them. What's only for when something went wrong is such a line too. When the next step is somewhere else, as in the browser, there's no big button to call the eye: `ColumnSmallButton` is the way out, red with a × (`bad`).
- **One column, many steps.** What's in it leaves before the next step comes (`leaving`), and the column grows or shrinks to it (`changing`). The logo stays, and goes to its new place, and so do a person's banner and face (`headed`). It never scrolls on the way.
- **What's wrong is one short line under what caused it** (`ColumnProblem`), and what was written stays. Its place opens and closes, so what's below moves and never jumps. A button that saves says so while it does ("Saving"), and is off.
- **A banner is changed on itself:** its colours are dots to drag on it, and its image is dragged under the mouse, so there's no second, smaller banner on the screen. The face over it gets small, out of the way. A tab's part opens as the other closes, with the banner still.
- **Shift makes an arrow ten times as strong,** on a slider too.
- **A lock keeps something from the dice.** It's white while it keeps, and what it keeps can't be changed. A dot's lock comes out of it when the mouse or the keyboard is there.
- **What isn't chosen yet has its edge in dashes** (`ColumnTile`, the + of the pictures used before). Slint has no dashes, so they're drawn.
- **A step aside of another one,** as placing a picture or adding an account, ends in Cancel and its main button, and Escape is Cancel. The keyboard goes back to what opened it.
- **A wait says what it's for.** Back from the browser, an answer that takes longer than half a second is "Signing in", with the logo working. While the connection is lost, asking, waiting and setting up say so in place of the line under their title.
- **The number on a colour's dot** is white, or dark on a light colour.
- **The keyboard starts on what the screen is for,** so Enter is enough. While Xovê tries to connect the button is off, and the keyboard comes back to it after.
- **Xovê's name is at the top left,** and is never drawn again to fit a size. Made thicker, it isn't Xovê's logo; too small, its thin lines turn grey. `Wordmark` is 26 px high, 39 px in a window almost as big as full HD, and placed so its lines fall on whole pixels.
- **When it doesn't fit,** it stays whole in the window and what's in it scrolls inside it.

### The logo says what happened

Where there's one thing to know, the logo itself says it, in its own squares (`SaysMark`), a little bigger than elsewhere. It takes the place of the everyday one, which never changes.

| It says | How |
| --- | --- |
| There's an update, or it's on its way | A blue eye and corner, and its ring is two arrows. They turn while it works, and stop at their own place |
| It's done | A green check, drawn as a hand does it |
| It asks | A yellow "!" |
| It failed | A red X, and all four corners red. A crash is one too |
| Xovê is being installed | The progress makes it: pieces of up to four squares fall, the lowest first, each with a short trail and a flash as it lands |
| Xovê is being uninstalled | The progress takes it away: its squares come loose from the top right, and the wind takes them, whole and in the logo's own grid |

- **It comes from its middle outwards, in 0.6 seconds.** From one step to another of the same thing it stays.
- **Xovê Stage's has no red,** except where it says something in colour.
- **Blue is only for an update.** Installing and uninstalling are red, as Xovê is.
- **Its words are as the first screens',** but never under 12.5 px: in a small window they're all there is to read. What else can be done is a line under the button (`SaysLink`), with a line under its words when it's pointed at.

**A wait that has a progress shows it in squares too** (`WaitBar`): a bar of four rows whose front lights up, a light that passes along it so a slow moment doesn't look stuck, and the number. It follows the real progress and never runs ahead of it.

- **Under it there's a funny line,** and only there: every other text says what happens. None comes again until all were shown, an answer comes right after its line, and a wait never starts on an answer. None sounds like something that's happening to the PC. A screen reader hears the progress and never the lines.
- **Once it's full it stays so for 0.6 seconds.** From an update, Xovê then comes with the page's own wave, from the middle of the logo and in its red, and only once what comes next is known.
- **With Windows' animations off** the logo, the bar and Home are just there.
- **A window needs `waits_of!`** to have them. At rest it asks for no frames.

### What's behind them

The same grey cloth as behind Home (`cloth.wgsl`), in squares of 8 px. It moves slowly and answers a press with a wave of light. It also dims under the mouse, for who turns it on with the cog (`Scene.follows-mouse`): it's off until then.

- **It's another part of the cloth each time Xovê opens,** and it moves on from there.
- **It's always dark and quiet around the words,** Xovê's name and the window's buttons. **The title bar is clean on every screen, Home too:** the cloth begins under it, little by little.
- **Each screen has its own light and speed** (`Look`), and one's turn slowly into the next one's. When Xovê can't go on it's dim and slow.
- **Behind signing in, the logo is in squares too,** each a whole number of the screen's pixels, so they're all the same size (`logo.rs`). Its squares come in from its middle outwards when a screen appears, and leave the same way when it changes. Then it's still, but while Xovê itself works its corners slowly open and close. When Xovê can't go on its light is out: it flickers now and then while Xovê is trying.
- **A person's banner is in squares,** with their face over its lower edge. It fades out at its edges, and twice as fast around the face. The cloth takes its colours.
- **It turns into the whole picture while the face's own picture is placed** (`clean`): its squares melt from the edges to the face, which grows, and form again on the way back. The same goes for a banner while it's changed, unless its person wants it in squares.
- **A new banner takes the place of the one before little by little,** and the cloth's colours with it, except while something is dragged (`Scene.by-hand`): then it's there at once, under the hand.
- **It's drawn on the graphics card** (`cloth.wgsl`, `scene.wgsl`, `card.rs`), through the connection Slint has with it, and Slint shows the picture as any other. That connection is a part of Slint that can change in any version, so Slint is held to one (`~1.19`). Where there's no graphics card, the background is one plain colour.
- **A window needs `background_of!`** to have it: it follows the window's `Scene`, and gives it the pictures. The window tells it where the mouse is.
- **`./run pieces --measure` says how it does:** it fills the screen for about 12 seconds, with a made-up mouse, and prints the frames a second, how many were late, and how many of those because of what they took to make: the others waited for the screen or for another program.

- **Everyone has a banner.** Someone who never chose one has it drawn from their code (`from_code`, `drawn`), with the same numbers as the web app, so they look the same in both. A test holds the two together.

## A code

- **A code has a box for each letter** (`CodeBoxes`), with a hyphen between the halves, and each box is a place of its own. The one that's written in is lit, and its caret blinks and jumps from box to box: it never slides. What's typed takes the place of the letter in the box, and what's deleted leaves the box empty, so the others keep their places. A drag selects the boxes it touches, and two clicks all of them.
- **A code takes a paste in any shape,** made right before anything is drawn: capitals, no hyphen or spaces, and a whole code found inside a sentence, which takes the place of what was there. Underneath it's one ordinary field, so selecting, copying and pasting are what they are everywhere. The window needs `Codes` from Rust (`design/src/code.rs`).

## The keyboard and screen readers

Tab goes through the pieces in reading order. Space and Enter press; the menu key and Shift + F10 do what the mouse's other button does; the arrows, Home and End move inside a choice or a list; Escape closes a list, a menu or a dialog, and the keyboard goes back to what opened it. Tab closes a menu, and stays inside a dialog. In what holds pieces of its own, as the colour picker, Tab goes through them (`free`), and only Escape or a click outside closes it.

Every piece says what it is, its name and its state. The words and icons inside it are silent, so it's heard once. An icon button has no words, so it takes a `name`. The name also shows beside it (`Hint`, `HintView`) after half a second of the mouse at rest, or with the keyboard on it. A press puts it away. An option whose word alone doesn't explain it has a line about it, shown the same way but under it, so the label over the options is still read (`about`). In the folded people column, a face shows its name, unless their card opens there. A row says all that's written on it: whoever asks to join is heard with their message. One of a list says whose it is, starting with its own words: "Remove" is heard as "Remove Rafa". The window's own buttons say so too: "Close window". A toggle tells Windows it's a button that's on or off, as Windows' own do: Slint's `switch` says the keyboard can't reach it. A dialog's explanation and each toast are said out loud when they appear. A hint is at most 272 px wide (`Sizes.hint-most`): a longer one goes on more lines, except a whole name that was cut.

## Pieces that wait for their screen

Nothing in the app uses these yet. Each stays for a screen that's planned, and goes if that screen is built without it.

| Piece | Waits for |
| --- | --- |
| `Badge` | The bell: how much is new |
| `NumberField` | Admin's rules: how many rooms, people and streams |
| `Pick` | Admin's lists, and a room's bans and time-outs: which of them show |
| `Chip`, `RoomTile` | Admin's rooms and people |
| `Colours.ok`, `Colours.warning`, `Colours.away` | Someone's status, and who is talking |
| `Tag`, `Suggestion` | A room's events, after the first release: their tags |
| `Check` | Roles that a room makes for itself, after the first release |
| `IconButton`, `square` | Nothing yet: the chat's tools are smaller, and have their own |

## Adding a piece

1. Its values go in `tokens.slint`, with a name. A test fails on a colour, text style, size or time written in a piece or in a screen of the app; an exception has its reason beside it (`// own value: …`).
2. If it can be pressed, it uses `Press`, which brings the states, the keys and the outline.
3. It's exported from `design.slint` and shown on the page, in every state. The bar and Home need rooms around them: `design/tests/rail.rs` has them, and `pictures_of_rooms` in `app/src/rooms/drawn.rs` draws them.
4. `design/tests/pieces.rs`, or `floats.rs` for what floats, `column.rs` for the first screens, `placing.rs` for placing a photo, `colours.rs` for a banner's colours and `code.rs` for a code, says what it does with the mouse and the keyboard, and what a screen reader hears. What only the real drawing can show is in `drawn.rs`: it needs a graphics card, so `./run test -- --ignored` runs it by hand.
5. Look at it on a PC at 100%, 125%, 150% and 200%. `SLINT_SCALE_FACTOR` sets the scale for this page alone: `SLINT_SCALE_FACTOR=1.5 ./run pieces`.
