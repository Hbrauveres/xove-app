//! The design's values come from one place, and none of its icons is missing. Nothing is drawn.
use std::{
    fs,
    path::{Path, PathBuf},
};

fn ui() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui")
}

/// Slint knows every colour of CSS by name; these are the ones a hand would reach for.
const COLOURS: [&str; 10] = [
    "white", "black", "red", "green", "blue", "yellow", "orange", "purple", "gray", "grey",
];

/// The colours, sizes, times and fonts a line sets by itself instead of by name.
fn own_values(line: &str) -> Vec<String> {
    let code = line.split("//").next().unwrap_or_default();
    // Text a person reads, and the lines of a drawing, aren't values of the design.
    let code: String = code.split('"').step_by(2).collect::<Vec<_>>().join("\"\"");
    // One pixel here only makes a number of a length, or a length of a number, or keeps it from being divided by nothing.
    let code = ["/ 1px", "/ 1phx", "* 1px", "* 1phx", "/ max(1px,"]
        .iter()
        .fold(code, |code, unit| code.replace(unit, ""));
    let words = code.split(|c: char| !(c.is_ascii_alphanumeric() || "#.-_".contains(c)));
    let mut found: Vec<String> = words
        .filter(|word| {
            // `ms` before `s`, which it ends in too.
            let number = ["px", "phx", "rem", "pt", "ms", "s"]
                .iter()
                .find_map(|unit| word.strip_suffix(unit));
            let is_value = number.is_some_and(|n| n.parse::<f32>().is_ok_and(|n| n != 0.0));
            word.starts_with('#') || COLOURS.contains(word) || is_value
        })
        .map(str::to_owned)
        .collect();
    let named = [
        "rgb(",
        "rgba(",
        "hsv(",
        "oklch(",
        "Colors.",
        "transparent",
        "font-weight:",
        "font-size:",
        "font-family:",
    ];
    found.extend(
        named
            .iter()
            .filter(|name| code.contains(*name))
            .map(|name| (*name).to_owned()),
    );
    found
}

#[test]
fn a_value_of_its_own_is_noticed() {
    for (line, own) in [
        ("background: #1e1e22;", true),
        ("width: 12px;", true),
        ("color: rgba(0, 0, 0, 0.5);", true),
        ("font-weight: 600;", true),
        ("color: transparent;", true),
        ("background: white;", true),
        ("background: Colours.white;", false),
        ("width: Sizes.field; // 40px", false),
        ("x: 0px;", false),
        ("animate x { duration: 900ms; }", true),
        ("interval: 1s + self.nth * 1s;", true),
        ("way: mod(animation-tick(), 2s) / 2s;", true),
        ("x: self.width / 24px;", true),
        ("x: max(1px, self.width);", true),
        ("animate x { duration: Motion.touch; delay: 0ms; }", false),
        ("viewbox-width: self.width / 1px;", false),
        ("height: self.tall * 1px * App.part;", false),
        ("down: root.tall / max(1px, root.space.height);", false),
        ("text: \"12px\";", false),
    ] {
        assert_eq!(!own_values(line).is_empty(), own, "{line}");
    }
}

/// Every drawing of a folder, and of the folders in it.
fn drawings(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for path in fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()) {
        if path.is_dir() {
            all.extend(drawings(&path));
        } else if path.extension().is_some_and(|kind| kind == "slint") {
            all.push(path);
        }
    }
    all
}

#[test]
fn every_piece_and_screen_uses_only_the_named_values() {
    // The names themselves, Google's mark in Google's colours, and the windows that show the pieces and aren't pieces.
    let not_pieces = [
        "google.slint",
        "tokens.slint",
        "page.slint",
        "bench.slint",
        "floats.slint",
    ];
    let app = ui().join("../../app/ui");
    let mut own = Vec::new();
    for folder in [ui(), app] {
        let files = drawings(&folder);
        assert!(files.len() >= 10, "only {} files in {folder:?}", files.len());
        for file in files {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            if not_pieces.contains(&name.as_str()) {
                continue;
            }
            // The room's own names are there, beside what it shows.
            let mut names = false;
            for (number, line) in fs::read_to_string(&file).unwrap().lines().enumerate() {
                names = line.starts_with("export global RoomSizes {") || (names && line != "}");
                // The one place where text gets its style, by name.
                let gives_the_style = line.contains("style.") && line.trim_start().starts_with("font-");
                // A reason is written beside each exception.
                if names || gives_the_style || line.contains("// own value: ") {
                    continue;
                }
                let values = own_values(line);
                if !values.is_empty() {
                    own.push(format!("{name}:{}: {}", number + 1, values.join(", ")));
                }
            }
        }
    }
    let all = own.join("\n");
    assert!(
        own.is_empty(),
        "these belong in tokens.slint, or in RoomSizes:\n{all}"
    );
}

#[test]
fn every_icon_of_the_design_is_there() {
    // The design's icon sheet, then what the left bar adds, then the menus, the toasts and a picture's editor.
    let sheet = "all arrow-right attach bell bell-off block calendar camera check chevron-down chevron-left \
        chevron-right chevron-up chevrons-left chevrons-right chevrons-up chevrons-up-tight clip clock close copy dot-ring \
        edit emoji eye first-stream fullscreen glow go-live grid headphones home house invite join link mail message mic \
        mic-off monitor moon more-small panel people person picture plus poll reply screen search settings share \
        share-screen shield side-panel sliders sound sound-muted speaker star stop swap theatre tiles \
        coffee crown-solid star-solid \
        alert done failed note sign-out trash zoom-in zoom-out";
    let icons = fs::read_to_string(ui().join("icons.slint")).unwrap();
    for name in sheet.split_whitespace() {
        assert!(
            icons.contains(&format!("out property <Shape> {name}: {{ lines: \"M")),
            "{name} is missing"
        );
        assert!(
            icons.contains(&format!("{{ name: \"{name}\", shape: root.{name} }}")),
            "{name} isn't on the page"
        );
    }
}

/// Of a colour's six digits, as WCAG has it.
fn light(colour: &str) -> f64 {
    let part = |at: usize| {
        let part = f64::from(u8::from_str_radix(&colour[at..at + 2], 16).unwrap()) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(0) + 0.7152 * part(2) + 0.0722 * part(4)
}

/// What `component` of this file sets `property` to.
fn set(file: &str, component: &str, after: &str, property: &str) -> String {
    let code = fs::read_to_string(ui().join(file)).unwrap();
    let start = code.find(&format!("component {component} ")).expect(component);
    let code = &code[start..];
    let code = &code[..code.find("\n}").unwrap()];
    let code = &code[code.find(after).expect(after)..];
    let value = code.split(&format!("{property}: ")).nth(1).expect(property);
    value.split(';').next().unwrap().to_owned()
}

/// The colour some words of a piece have, with what they light up with being so or not.
fn ink(file: &str, component: &str, words: &str, lit: bool) -> String {
    let mut said = set(file, component, words, "color");
    if let Some(own) = said.strip_prefix("root.") {
        said = set(file, component, &format!("<color> {own}"), own);
    }
    let colour = match said.split_once(" ? ") {
        Some((_, both)) => both.split(" : ").nth(usize::from(!lit)).unwrap(),
        None => &said,
    };
    colour.strip_prefix("Colours.").expect(colour).to_owned()
}

#[test]
fn quieter_words_can_be_read_on_what_they_sit_on() {
    let tokens = fs::read_to_string(ui().join("tokens.slint")).unwrap();
    let value = |name: &str, which: &str| {
        let line = tokens
            .lines()
            .find(|line| line.contains(&format!("> {name}: ")))
            .unwrap();
        let after = line.split(&format!("{which}: ")).nth(1).unwrap();
        after.trim_start_matches('#')[..6].to_owned()
    };
    let contrast = |ink: &str, behind: &str| (light(ink) + 0.05) / (light(behind) + 0.05);
    // A menu's rows are on what floats, and a field on a page or in a dialog. Lit, each lights up.
    for (file, component, words) in [
        ("menu.slint", "Row", "text: root.entry.under;"),
        ("menu.slint", "Row", "text: root.entry.note;"),
        ("field.slint", "Writing", "text: root.empty-text;"),
        ("field.slint", "Field", "text: root.hint;"),
    ] {
        // A field's own words take their colour from what it's made of.
        let of = |lit| match set(file, component, words, "color").as_str() {
            "root.quiet" if component == "Field" => ink(file, "Writing", "text: root.empty-text;", lit),
            _ => ink(file, component, words, lit),
        };
        for (lit, behind) in [
            (false, value("raised-shades", "rest")),
            (true, value("raised-shades", "pointed")),
        ] {
            let ink = of(lit);
            let seen = contrast(&value(&ink, &ink), &behind);
            assert!(seen >= 4.5, "{words} {ink} on #{behind}, lit {lit}: {seen:.1}");
        }
    }
    // Snooping, what I am is faded with my picture.
    let people = "../../app/ui/room/people.slint";
    let sizes = fs::read_to_string(ui().join("../../app/ui/room/watching.slint")).unwrap();
    let faded = sizes.split("<float> snoops: ").nth(1).unwrap();
    let faded: f32 = faded.split(';').next().unwrap().parse().unwrap();
    let ground = value("ground", "ground");
    for words in ["text: @tr(\"you\")", "Lines {"] {
        let said = match set(
            people,
            "Me",
            words,
            if words == "Lines {" { "ink" } else { "color" },
        )
        .as_str()
        {
            "root.ink" => set(people, "Me", "<color> ink", "ink"),
            own => own.to_owned(),
        };
        let dim = said.split(" ? ").last().unwrap().split(" : ").next().unwrap();
        let ink = dim.strip_prefix("Colours.").unwrap();
        let part = |of: &str, at: usize| u8::from_str_radix(&of[at..at + 2], 16).unwrap();
        let ink_value = value(ink, ink);
        let mixed: String = [0, 2, 4]
            .map(|at| f32::from(part(&ink_value, at)) * faded + f32::from(part(&ground, at)) * (1.0 - faded))
            .map(|one| format!("{:02x}", one.round() as u8))
            .concat();
        let seen = contrast(&mixed, &ground);
        assert!(seen >= 4.5, "{words} {ink}, faded: {seen:.1}");
    }
}
