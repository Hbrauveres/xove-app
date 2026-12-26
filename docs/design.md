# How it looks

Every colour, text style, icon and small piece of the app is made once, in `design/`. A window imports what it needs from `design/ui/design.slint` and draws none of its own.

```bash
./run pieces                       # opens a page with every piece, in every state
./run pieces --pictures <folder>   # saves that page as pictures in a folder that exists
```

## Where things are

| In `design/ui/` | Holds |
| --- | --- |
| `tokens.slint` | The named values: `Colours`, `Type`, `Space`, `Sizes`. The only file where a piece's colour, text style or size may be written |
| `words.slint` | Text in one of those styles, and the small label above a group |
| `icons.slint`, `icon.slint` | Every icon as lines on a 24 × 24 grid, and what draws them |
| `press.slint` | What anything pressable does with the mouse and the keyboard |
| `button.slint`, `field.slint`, `dropdown.slint`, `switches.slint` | The pieces to press, fill in and choose |
| `marks.slint`, `faces.slint`, `typing.slint`, `logo.slint` | Chips, counts, badges and tags; people and rooms; "is typing"; the logo |
| `page.slint`, `bench.slint` | The page above, and the window the tests use. Not for the app |

The fonts are in `design/fonts/`, with their licences, and go inside the program: IBM Plex Sans for text, IBM Plex Mono for labels and numbers, Bricolage Grotesque for titles.

## The rules

- **One state, one look, everywhere.**

  | State | Look |
  | --- | --- |
  | Pointed at | One shade lighter; white pieces, one shade darker |
  | Pressed | One shade darker. Nothing moves or grows |
  | Reached with the keyboard | A 2 px white outline, only while the keyboard is in use. A field has it whenever it's being written in |
  | Off | Faded, and it doesn't react |

- **Red means live,** and only that. The keyboard's outline is never red. Errors, and the badge that counts what's waiting, have their own red, `bad`.
- **Icons have one line, 1.8 on their grid,** with round ends; 1.5 in the left bar, where they're bigger. The coffee cup has so much detail that it brings its own.
- **A sign is drawn, not written.** The × is an icon: as a letter it sits below the middle.
- **Things that overlap don't cross.** What's behind stops before what's in front, as in the `people` icon.
- **Something inside a round end is round too,** at the same distance all around, as the × in a tag.
- **Nothing is joined with "·".** Each value has its own place.
- **Only "is typing" moves by itself,** and it stops when Windows shows no animations.

## The keyboard and screen readers

Tab goes through the pieces in reading order. Space and Enter press; the arrows, Home and End move inside a choice or a list; Escape closes a list.

Every piece says what it is, its name and its state. The words and icons inside it are silent, so it's heard once. An icon button has no words, so it takes a `name`. A toggle tells Windows it's a button that's on or off, as Windows' own do: Slint's `switch` says the keyboard can't reach it.

## Adding a piece

1. Its values go in `tokens.slint`, with a name. A test fails on a colour, text style or size written in a piece.
2. If it can be pressed, it uses `Press`, which brings the states, the keys and the outline.
3. It's exported from `design.slint` and shown on the page, in every state.
4. `design/tests/pieces.rs` says what it does with the mouse and the keyboard, and what a screen reader hears.
5. Look at it on a PC at 100%, 125%, 150% and 200%. `SLINT_SCALE_FACTOR` sets the scale for this page alone: `SLINT_SCALE_FACTOR=1.5 ./run pieces`.
