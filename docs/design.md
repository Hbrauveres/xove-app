# How it looks

Every colour, text style, icon and small piece of the app is made once, in `design/`. A window imports what it needs from `design/ui/design.slint` and draws none of its own.

```bash
./run pieces                       # opens a page with every piece, in every state
./run pieces --pictures <folder>   # saves that page as pictures in a folder that exists; add a name for only those
```

## Where things are

| In `design/ui/` | Holds |
| --- | --- |
| `tokens.slint` | The named values: `Colours`, `Type`, `Space`, `Sizes`, and `Motion`, how long everything that moves takes. The only file where a piece's colour, text style or size may be written |
| `words.slint` | Text in one of those styles, and the small label above a group |
| `icons.slint`, `icon.slint` | Every icon as lines on a 24 × 24 grid, and what draws them |
| `press.slint` | What anything pressable does with the mouse and the keyboard, and the shape that dips under a press |
| `motion.slint` | What fades in, and the highlight that glides |
| `button.slint`, `field.slint`, `code.slint`, `dropdown.slint`, `switches.slint` | The pieces to press, fill in and choose |
| `floating.slint`, `popover.slint` | What everything that floats shares: the panel, `Above`, and how a menu or a list opens, stays inside the window and leaves |
| `menu.slint`, `dialog.slint`, `toast.slint` | The three pieces that float. The line of toasts, and how long each stays, is in `design/src/toasts.rs` |
| `title-bar.slint` | The top of the window, with its three buttons, and what leaves full screen with Escape |
| `alone.slint`, `dots.slint` | The screen for when Xovê can't go on, and the drifting dots behind it and behind the card |
| `card.slint`, `scroll.slint` | The card of signing in and the first login, and what scrolls inside its own piece |
| `marks.slint`, `faces.slint`, `typing.slint`, `logo.slint` | Chips, counts, badges and tags; people and rooms; "is typing"; the logo, its sign alone, and Xovê's name |
| `page.slint`, `bench.slint`, `floats.slint` | The page above, and the windows the tests use. Not for the app |

The fonts are in `design/fonts/`, with their licences, and go inside the program: IBM Plex Sans for text, IBM Plex Mono for labels and numbers, Bricolage Grotesque for titles, and Inter Tight, extra light, only for the big words of a screen that has nothing else, such as when Xovê can't go on. A title inside a card, a panel or a dialog never uses it.

## The rules

- **One state, one look, everywhere.**

  | State | Look |
  | --- | --- |
  | Pointed at | It lights up: its fill, its edge and its quieter words. White pieces get darker |
  | Pressed | Darker. A button, a check or a tag also dips and springs back, and a toggle's knob stretches. Words stay still: Slint cuts letters while they change size |
  | Reached with the keyboard | A 2 px white outline. **Only the keyboard brings it:** a click never does, not even in a field, and it goes when the mouse gets to a piece |
  | Being written in | A field stays lit |
  | Off | Faded, and it doesn't react |

- **Red means live,** and only that. The keyboard's outline is never red. Errors, the badge that counts what's waiting, and the window's × when pointed at have their own red, `bad`.
- **Nothing lags or stretches.** What's on screen keeps its size and its place while the window is resized. A window that falls behind has something to fix, not to hide.
- **Icons have one line, 1.8 on their grid,** with round ends; 1.5 in the left bar, where they're bigger. The coffee cup has so much detail that it brings its own.
- **A sign is drawn, not written.** The × is an icon: as a letter it sits below the middle.
- **Things that overlap don't cross.** What's behind stops before what's in front, as in the `people` icon.
- **Something inside a round end is round too,** at the same distance all around, as the × in a tag.
- **Nothing is joined with "·".** Each value has its own place.
- **Nothing appears, leaves or changes from one moment to the next.** What opens arrives from what opened it, and leaves the same way. A highlight glides to its next place. What's turned on grows in. The times are in `Motion`.
- **Motion never makes anyone wait.** A choice acts at once, while its menu leaves.
- **What doesn't fit scrolls inside its own piece,** with its bar in there too (`Scrolls`). The piece stays where it is, and the window never scrolls. What the keyboard reaches always comes into sight.
- **Only "is typing", the sleeping logo and the drifting dots move by themselves.** The window is drawn again for as long as they do, so don't add another lightly. The dots move ten times a second, and only while its window is the one in use: about 3% of one processor core behind the card and 5% on the screen for when Xovê can't go on, at 1920 × 1080, and nothing otherwise.
- **What drifts slowly is drawn as lines.** Slint moves a picture by whole pixels, and a line by parts of one. The dots are very short lines.
- **Nothing moves when Windows shows no animations.** Slint skips `animate` by itself. What repeats for ever has to look right standing still.
- **Something slow fades in its colour, not with `opacity`.** Slint moves what's half see-through by whole pixels, and slowly that stutters.
- **Flat.** What floats is one solid colour with a thin edge and a soft shadow, but a toast, which gives light and has none. Nothing is shaded to look raised, and only the card of signing in is see-through. Only a toast gives light of its own.
- **Any other light comes from a picture that's on the screen,** never from chosen colours: a stream's, or a person's banner (`ambilight.rs`).
- **No panel blurs what's behind it,** for now. What's behind the card is soft already.

## What floats

A window that uses any of these ends with `Above { }`, its last piece. It tells the others how big the window is, and shows the toasts.

- **The window** needs room for the biggest of them: they don't scroll. The app's is never smaller than 1280 × 720, or than the screen's free space.
- **A menu** (`PopMenu`) goes inside what opens it, and takes its rows as a list. `open()` opens it beside that, `open-at(x, y)` at the pointer. It flips to stay inside the window, and says what was chosen by its `id`. One is open at a time.
- **A dialog** (`Dialog`) goes straight inside the window, never in a row or behind an `if`. It says what will happen before it does. `confirmed` is the only way anything changes: Cancel, the × and Escape close it. So does a click outside, unless something was typed. When it can't be undone, the keyboard starts on Cancel. What's written inside it, such as a field, goes under its title.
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
- **At the right, minimize, maximize and close,** each 46 px wide like Windows' own, with signs in lines of whole pixels at any display scale. × turns red when pointed at.
- **In the app, Windows has the mouse over the bar,** or it couldn't show its layouts over maximize. So the window says which button is pointed at and pressed (`pointed`, `pressed`), and a press on the bar closes an open menu.
- **`FillsScreen` goes around everything in the window.** Escape leaves full screen, after closing whatever is open.

## When Xovê can't go on

`Alone` fills the window with one message: no connection, too many open, or a second crash in a row. It's a sign, a title, a line and one button.

- **The sign is lit while there's nothing to say yet** (`quiet`). When the words come, it goes out. While Xovê is trying again, it flickers like a lamp that almost comes on; after a crash it stays out.
- **The keyboard starts on the button,** so Enter is enough. During a try the button is off, and the keyboard comes back to it after.
- **It has two sizes,** for a window as big as full HD and for a smaller one. More of them would change the words' size while the window is resized.
- **Xovê's name is at the bottom, in the middle:** an error doesn't begin with the logo. The title bar never has it.
- **The logo is never drawn again to fit a size.** Made thicker, it isn't Xovê's logo; too small, its thin lines turn grey. `Wordmark` is 26 px high, 39 px in a window as big as full HD, and placed so its lines fall on whole pixels.

## The card of signing in

`Card` is alone in the middle of the window, over the drifting dots, for signing in, joining and the first login. It says in `large` which of its two sizes it has, for what's inside to follow, and it's as tall as what it holds.

- **Xovê's name is at the top left,** and `Card` draws it, so no screen goes without it. Only the screen for when Xovê can't go on (`Alone`) has it at the bottom.
- **It's a little see-through,** so the light behind it shows. The dots stop at its edge: a solid shape under the card hides them. That shape gives the card's shadow too, and the light is over both: under the shadow, it would be dimmer along the sides than at the corners.
- **A person's banner goes across its top** and fades out, with their face over its end (`CardPerson`). `banner()` in Rust takes the picture and gives both the banner and its light, so one never comes without the other.
- **That light has two parts,** both of the banner's own colours: a bright rim close to the card, made as the light around a stream is (`ambilight.rs`), and a wide, dim haze behind it. Both go on down the card's sides past the banner's end, so they hold the card's top instead of ending in round blobs. They're one small picture, made once, that the window stretches.
- **What's in it comes in groups.** Everything is centred, except a field's label and what's typed in it. `CardWords` keeps Xovê's mark, the title and what it explains together, and what's under them at a distance. `CardCode` is a code to write with its name over it, `CardButton` a button as wide as the card whatever it says, `GoogleButton` is one with Google's mark, in Google's own shape and colours as its rules ask, `CardOr` goes between two ways to go on, and `CardFoot` is a question with its answer beside it, at the end. A person's card has their face instead of the mark.
- **One card, many steps.** What's in it leaves before the next step comes (`seen`), and the card grows or shrinks to it (`changing`). It never scrolls on the way.
- **Everyone has a banner.** Someone who never chose one has it drawn from their code (`from_code`, `drawn`), with the same numbers as the web app, so they look the same in both. A test holds the two together.
- **A code has a box for each letter** (`CodeBoxes`), with a hyphen between the halves, and each box is a place of its own. The one that's written in is lit, and its caret blinks and jumps from box to box: it never slides. What's typed takes the place of the letter in the box, and what's deleted leaves the box empty, so the others keep their places. A drag selects the boxes it touches, and two clicks all of them.
- **A code takes a paste in any shape,** made right before anything is drawn: capitals, no hyphen or spaces, and a whole code found inside a sentence, which takes the place of what was there. Underneath it's one ordinary field, so selecting, copying and pasting are what they are everywhere. The window needs `Codes` from Rust (`design/src/code.rs`).
- **When it doesn't fit,** it stays whole in the window and its content scrolls inside it.

## The keyboard and screen readers

Tab goes through the pieces in reading order. Space and Enter press; the arrows, Home and End move inside a choice or a list; Escape closes a list, a menu or a dialog, and the keyboard goes back to what opened it. Tab closes a menu, and stays inside a dialog.

Every piece says what it is, its name and its state. The words and icons inside it are silent, so it's heard once. An icon button has no words, so it takes a `name`. A toggle tells Windows it's a button that's on or off, as Windows' own do: Slint's `switch` says the keyboard can't reach it. A dialog's explanation and each toast are said out loud when they appear.

## Adding a piece

1. Its values go in `tokens.slint`, with a name. A test fails on a colour, text style or size written in a piece.
2. If it can be pressed, it uses `Press`, which brings the states, the keys and the outline.
3. It's exported from `design.slint` and shown on the page, in every state.
4. `design/tests/pieces.rs`, or `floats.rs` for what floats, `card.rs` for the card and `code.rs` for a code, says what it does with the mouse and the keyboard, and what a screen reader hears. What only the real drawing can show is in `drawn.rs`: it needs a graphics card, so `./run test -- --ignored` runs it by hand.
5. Look at it on a PC at 100%, 125%, 150% and 200%. `SLINT_SCALE_FACTOR` sets the scale for this page alone: `SLINT_SCALE_FACTOR=1.5 ./run pieces`.
