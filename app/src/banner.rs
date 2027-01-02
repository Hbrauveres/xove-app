//! Changing my banner: its colours, its image, and whether it shows in pixels. What's placed in it is `picture.rs`'s.
use crate::{
    AppWindow, BannerColour, BannerEditor, BannerKind, BannerTab, MyProfile, PictureEditor, ProfileView,
    Scene,
    picture::{Desk, News, Open},
};
use slint::{Color, ComponentHandle, Global, Image, Model, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc};
use xove_core::{
    api::Problem,
    now::{Banner, Colours, ColoursKind, Dot},
    profile::{Kind, Look, Shows},
};
use xove_design::{
    Hsv, MOST, Palette, Picture, Random, Spot, banner_squares, colour, drawn, from_code, whole_banner,
    written,
};

/// The person's own colours, or their code's.
pub fn spots(banner: &Banner, code: &str) -> Vec<Spot> {
    let own = banner.colours.iter().flat_map(|all| &all.colours);
    let own: Vec<_> = own
        .filter_map(|dot| {
            Some(Spot {
                colour: colour(&dot.colour)?,
                x: dot.x,
                y: dot.y,
                strength: dot.strength,
            })
        })
        .collect();
    if own.is_empty() { from_code(code) } else { own }
}

pub fn kind(banner: &Banner) -> BannerKind {
    match banner {
        _ if banner.shown_picture().is_some() => BannerKind::Image,
        Banner {
            colours: Some(all), ..
        } if !all.colours.is_empty() => BannerKind::Colours,
        _ => BannerKind::Code,
    }
}

/// What's changed and not saved yet, beside how it was.
#[derive(Clone)]
pub struct Draft {
    palette: Palette,
    /// Each colour as the picker has it, so a grey keeps its hue.
    parts: [Hsv; MOST],
    tab: BannerTab,
    pixels: bool,
    was: Was,
}

#[derive(Clone)]
struct Was {
    spots: Vec<Spot>,
    tab: BannerTab,
    pixels: bool,
}

impl Draft {
    fn of(banner: &Banner, code: &str) -> Self {
        let spots = spots(banner, code);
        let palette = Palette::starting(&spots, code);
        let tab = match kind(banner) {
            BannerKind::Image => BannerTab::Image,
            BannerKind::Colours | BannerKind::Code => BannerTab::Colours,
        };
        Self {
            parts: palette.spots.map(|spot| Hsv::of(spot.colour, Hsv::default())),
            was: Was {
                spots: palette.shown().to_vec(),
                tab,
                pixels: banner.pixels,
            },
            palette,
            tab,
            pixels: banner.pixels,
        }
    }

    fn other_colours(&self) -> bool {
        self.palette.shown() != self.was.spots
    }

    /// Whether there's something to save. An image has to be there to show it.
    fn can_save(&self, image: bool, image_changed: bool) -> bool {
        let changed = self.other_colours() || self.tab != self.was.tab || self.pixels != self.was.pixels;
        (changed || image_changed) && (image || self.tab == BannerTab::Colours)
    }

    /// What's sent after the image. Nothing when the image was all of it, and only the pixels when it's only them: who
    /// never chose a colour goes on with their code's.
    pub fn look(&self, image_sent: bool) -> Option<Look> {
        let pixels = (self.pixels != self.was.pixels).then_some(self.pixels);
        // A new image shows at once, so what shows is said again.
        let shows = self.tab != self.was.tab || (image_sent && self.tab == BannerTab::Colours);
        if !shows && !self.other_colours() {
            return pixels.map(|pixels| Look {
                shows: None,
                colours: None,
                pixels: Some(pixels),
            });
        }
        let on_colours = self.tab == BannerTab::Colours;
        Some(Look {
            shows: Some(if on_colours { Shows::Colours } else { Shows::Image }),
            colours: (on_colours || self.other_colours()).then(|| Colours {
                kind: ColoursKind::Spots,
                colours: self.palette.shown().iter().map(dot).collect(),
            }),
            pixels,
        })
    }

    fn repaint(&mut self, index: usize, parts: Hsv) {
        self.parts[index] = parts;
        self.palette.spots[index].colour = parts.colour();
    }

    /// After the dice, or a colour that was picked whole.
    fn take_apart(&mut self) {
        for (parts, spot) in self.parts.iter_mut().zip(&self.palette.spots) {
            if parts.colour() != spot.colour {
                *parts = Hsv::of(spot.colour, *parts);
            }
        }
    }
}

fn dot(spot: &Spot) -> Dot {
    Dot {
        colour: written(spot.colour),
        x: spot.x,
        y: spot.y,
        strength: spot.strength,
    }
}

/// Places my banner, in its own screen or over my page.
pub struct Editor {
    window: slint::Weak<AppWindow>,
    desk: Desk,
    rows: Rc<VecModel<BannerColour>>,
    draft: RefCell<Option<Draft>>,
    random: RefCell<Random>,
    /// The image was sent, and what's after it wasn't yet.
    image_sent: std::cell::Cell<bool>,
    page: RefCell<Option<OnPage>>,
}

/// My page shows it, and not the first screens.
struct OnPage {
    /// What my banner was when it was opened, whole.
    was: Image,
    /// Hears how it is after each change, and whether in pixels.
    shows: Box<dyn Fn(Image, bool)>,
}

/// A banner that was changed on my page, and isn't saved yet.
#[derive(Clone)]
pub struct Kept {
    pub draft: Draft,
    pub image: Option<Open>,
    pub taken_away: bool,
}

pub fn connect(window: &AppWindow, desk: &Desk) -> Rc<Editor> {
    let editor = Rc::new(Editor {
        window: window.as_weak(),
        desk: desk.clone(),
        rows: Rc::new(VecModel::from(vec![BannerColour::default(); MOST])),
        draft: RefCell::default(),
        random: RefCell::new(Random::any()),
        image_sent: std::cell::Cell::default(),
        page: RefCell::default(),
    });
    let screen = BannerEditor::get(window);
    screen.set_colours(ModelRc::from(editor.rows.clone()));
    let here = editor.clone();
    MyProfile::get(window).on_change_banner(move || here.start());
    let here = editor.clone();
    desk.tell(move |news| match news {
        News::Placed { by_hand } => here.show(by_hand),
        News::Removed(banner) => here.removed(banner),
    });

    let here = editor.clone();
    screen.on_show_tab(move |tab| here.change(false, |draft, _| draft.tab = tab));
    let here = editor.clone();
    screen.on_counted(move || {
        here.change(false, |draft, screen| {
            draft.palette.show(screen.get_count_at() as usize + 1);
        });
    });
    let here = editor.clone();
    screen.on_asks(move |index, hue, saturation, brightness| {
        here.change(true, |draft, _| {
            let parts = Hsv {
                hue: hue.into(),
                saturation: saturation.into(),
                brightness: brightness.into(),
            };
            draft.repaint(index as usize, parts);
        });
    });
    let here = editor.clone();
    screen.on_typed(move |index, code| {
        let code = code.trim();
        let Some(colour) = colour(&format!("#{}", code.strip_prefix('#').unwrap_or(code))) else {
            return;
        };
        here.change(true, |draft, _| {
            draft.palette.spots[index as usize].colour = colour;
            draft.take_apart();
        });
    });
    let here = editor.clone();
    screen.on_picked(move |index, colour| {
        here.change(false, |draft, _| {
            draft.palette.spots[index as usize].colour = [colour.red(), colour.green(), colour.blue()];
            draft.take_apart();
        });
    });
    let here = editor.clone();
    screen.on_strength(move |index, strength| {
        here.change(true, |draft, _| {
            draft.palette.spots[index as usize].strength = f64::from(strength).round();
        });
    });
    let here = editor.clone();
    screen.on_moved(move |index, x, y| {
        here.change(true, |draft, _| {
            let part = |at: f32| (f64::from(at) * 10.0).round() / 10.0;
            let spot = &mut draft.palette.spots[index as usize];
            (spot.x, spot.y) = (part(x), part(y));
        });
    });
    let here = editor.clone();
    screen.on_keep_colour(move |index| {
        here.change(true, |draft, _| {
            let kept = &mut draft.palette.kept[index as usize].colour;
            *kept = !*kept;
        });
    });
    let here = editor.clone();
    screen.on_keep_strength(move |index| {
        here.change(true, |draft, _| {
            let kept = &mut draft.palette.kept[index as usize].strength;
            *kept = !*kept;
        });
    });
    let here = editor.clone();
    screen.on_keep_place(move |index| {
        here.change(true, |draft, _| {
            let kept = &mut draft.palette.kept[index as usize].place;
            *kept = !*kept;
        });
    });
    let here = editor.clone();
    screen.on_roll(move || {
        here.change(false, |draft, _| {
            draft.palette.roll(&mut here.random.borrow_mut());
            draft.take_apart();
        });
    });
    let here = editor.clone();
    screen.on_pixels_changed(move || here.change(false, |draft, screen| draft.pixels = screen.get_pixels()));
    let here = editor.clone();
    screen.on_save(move || {
        let here = here.clone();
        slint::spawn_local(here.save()).expect("the window's thread is this one");
    });
    editor
}

impl Editor {
    fn start(&self) {
        let Some(me) = self.desk.me() else { return };
        *self.draft.borrow_mut() = Some(Draft::of(&me.banner, me.code.as_str()));
        *self.page.borrow_mut() = None;
        self.image_sent.set(false);
        self.desk.start(Kind::Banner, me.banner.picture.is_some());
        self.show(false);
        if let Some(window) = self.window.upgrade() {
            MyProfile::get(&window).set_view(ProfileView::Banner);
        }
    }

    /// The same over my page, which goes on from what was changed there before.
    pub fn start_on_page(
        &self,
        banner: &Banner,
        code: &str,
        kept: Option<Kept>,
        was: Image,
        shows: impl Fn(Image, bool) + 'static,
    ) {
        let has_one = banner.picture.is_some() && !kept.as_ref().is_some_and(|kept| kept.taken_away);
        let (draft, image, taken_away) = match kept {
            Some(kept) => (kept.draft, kept.image, kept.taken_away),
            None => (Draft::of(banner, code), None, false),
        };
        *self.draft.borrow_mut() = Some(draft);
        *self.page.borrow_mut() = Some(OnPage {
            was,
            shows: Box::new(shows),
        });
        self.desk.start_with(Kind::Banner, has_one, image);
        if taken_away {
            self.desk.take_away();
        }
        self.show(false);
    }

    /// What's changed, for the page to save. Nothing of it is there any more.
    pub fn ends_on_page(&self) -> Option<Kept> {
        self.page.borrow_mut().take()?;
        let draft = self.draft.borrow_mut().take()?;
        let kept = Kept {
            draft,
            image: self.desk.kept(),
            taken_away: self.desk.is_taken_away(),
        };
        self.desk.close();
        Some(kept)
    }

    /// My banner has no image from now on, so its colours show.
    pub fn take_away(&self) {
        if let Some(draft) = &mut *self.draft.borrow_mut() {
            draft.tab = BannerTab::Colours;
        }
        self.desk.take_away();
    }

    fn change(&self, by_hand: bool, how: impl FnOnce(&mut Draft, &BannerEditor)) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if let Some(draft) = &mut *self.draft.borrow_mut() {
            how(draft, &BannerEditor::get(&window));
        }
        self.show(by_hand);
    }

    /// The screen as the draft is. `by_hand`: something is being dragged, and the banner stays under it.
    fn show(&self, by_hand: bool) {
        let (Some(window), Some(draft)) = (self.window.upgrade(), &*self.draft.borrow()) else {
            return;
        };
        let (screen, images) = (BannerEditor::get(&window), PictureEditor::get(&window));
        for (index, (spot, (parts, kept))) in draft
            .palette
            .spots
            .iter()
            .zip(draft.parts.iter().zip(&draft.palette.kept))
            .enumerate()
        {
            let [red, green, blue] = spot.colour;
            let row = BannerColour {
                colour: Color::from_rgb_u8(red, green, blue),
                code: written(spot.colour)[1..].to_uppercase().into(),
                hue: parts.hue as f32,
                saturation: parts.saturation as f32,
                brightness: parts.brightness as f32,
                strength: spot.strength as f32,
                x: spot.x as f32,
                y: spot.y as f32,
                keeps_colour: kept.colour,
                keeps_strength: kept.strength,
                keeps_place: kept.place,
            };
            if self.rows.row_data(index).as_ref() != Some(&row) {
                self.rows.set_row_data(index, row);
            }
        }
        screen.set_count_at(draft.palette.count as i32 - 1);
        screen.set_tab(draft.tab);
        screen.set_pixels(draft.pixels);
        screen.set_all_kept(draft.palette.all_kept());
        screen.set_can_save(draft.can_save(
            // One that couldn't be seen is there all the same.
            self.desk.has_open() || images.get_in_use(),
            self.desk.changed() || self.desk.is_taken_away(),
        ));
        Scene::get(&window).set_by_hand(by_hand);
        let on_image = draft.tab == BannerTab::Image;
        let image = on_image.then(|| self.desk.cut()).flatten();
        let page = self.page.borrow();
        if on_image && image.is_none() && images.get_in_use() && draft.was.tab == BannerTab::Image {
            // Its photo is on its way, and this is what was cut from it.
            match &*page {
                Some(page) => (page.shows)(page.was.clone(), draft.pixels),
                None => screen.set_shown(window.get_person().banner),
            }
        } else if let Some(shown) = picture_of(image, draft.palette.shown()) {
            match &*page {
                Some(page) => {
                    let squares = draft.pixels.then(|| banner_squares(&shown)).flatten();
                    let squares = squares.unwrap_or(shown);
                    (page.shows)(Image::from_rgba8_premultiplied(squares), draft.pixels);
                }
                None => screen.set_shown(Image::from_rgba8_premultiplied(shown)),
            }
        }
    }

    /// The image is gone from the API: the colours show, wherever my banner does.
    fn removed(&self, banner: &Banner) {
        if let Some(me) = self.desk.me() {
            self.desk.my_banner(me.code, banner);
        }
        if let Some(draft) = &mut *self.draft.borrow_mut() {
            draft.was.tab = BannerTab::Colours;
            self.has(banner, painted(None, &draft.was.spots));
        }
    }

    /// My banner from now on, on every screen of mine.
    fn has(&self, banner: &Banner, shown: Option<Image>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let mut person = window.get_person();
        person.banner = shown.unwrap_or_default();
        window.set_person(person);
        MyProfile::get(&window).set_banner_kind(kind(banner));
    }

    async fn save(self: Rc<Self>) {
        let (Some(me), Some(turn)) = (self.desk.me(), self.desk.begins_to_save()) else {
            return;
        };
        let mut banner = None;
        let answer = self.send(turn, &mut banner).await;
        // Also when only a part was taken, or nobody waits for it any more.
        if let Some(banner) = &banner {
            self.desk.my_banner(me.code, banner);
        }
        if !self.desk.is_done(turn) {
            return;
        }
        let (Some(window), all) = (self.window.upgrade(), answer.is_ok()) else {
            return;
        };
        if let Some(banner) = &banner {
            let shown = BannerEditor::get(&window).get_shown();
            let image = || painted(self.desk.cut(), &[]);
            self.has(banner, if all { Some(shown) } else { image() });
        }
        match answer {
            Ok(()) => self.desk.close(),
            Err(problem) => {
                self.desk.failed(problem);
                self.show(false);
            }
        }
    }

    /// The image first, and only if it's another one or in another place. If what's after it fails, the next try goes on
    /// from there. `banner` is what the API has after each.
    async fn send(&self, turn: u32, banner: &mut Option<Banner>) -> Result<(), Problem> {
        if self.desk.changed() {
            *banner = self.desk.send().await?.map(|mine| mine.banner);
            self.image_sent.set(true);
            if !self.desk.same(turn) {
                return Ok(());
            }
        }
        let look = self
            .draft
            .borrow()
            .as_ref()
            .and_then(|draft| draft.look(self.image_sent.get()));
        if let Some(look) = look {
            let saving = self.desk.ask(async move |api| api.save_banner_look(&look).await);
            *banner = Some(saving.await?.banner);
        }
        Ok(())
    }
}

/// An image, or these colours, as the banner shows them.
fn painted(image: Option<Picture>, spots: &[Spot]) -> Option<Image> {
    picture_of(image, spots).map(Image::from_rgba8_premultiplied)
}

fn picture_of(image: Option<Picture>, spots: &[Spot]) -> Option<Picture> {
    let picture = image.or_else(|| drawn(spots))?;
    whole_banner(&picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "CZ7ZYB3S";

    fn own() -> Banner {
        Banner {
            colours: Some(Colours {
                kind: ColoursKind::Spots,
                colours: vec![Dot {
                    colour: "#102030".into(),
                    x: 10.0,
                    y: 20.0,
                    strength: 30.0,
                }],
            }),
            ..Banner::default()
        }
    }

    #[test]
    fn a_banner_is_the_persons_own_colours_or_their_codes() {
        assert_eq!(spots(&Banner::default(), CODE), from_code(CODE));
        assert_eq!(kind(&Banner::default()), BannerKind::Code);
        assert_eq!(
            spots(&own(), CODE),
            [Spot {
                colour: [16, 32, 48],
                x: 10.0,
                y: 20.0,
                strength: 30.0
            }]
        );
        assert_eq!(kind(&own()), BannerKind::Colours);
        let mut kept = own();
        kept.picture = Some("/api/b".into());
        assert_eq!(kind(&kept), BannerKind::Image);
        kept.shows = Some("colours".into());
        assert_eq!(kind(&kept), BannerKind::Colours);
    }

    #[test]
    fn theres_nothing_to_save_until_something_changes_and_then_only_that_is_sent() {
        let mut draft = Draft::of(&Banner::default(), CODE);
        assert!(!draft.can_save(false, false));
        assert!(draft.look(false).is_none());

        // Only the pixels: the colours of the code aren't made the person's own.
        draft.pixels = true;
        assert!(draft.can_save(false, false));
        let look = draft.look(false).unwrap();
        assert_eq!((look.shows, look.colours, look.pixels), (None, None, Some(true)));

        draft.pixels = false;
        draft.repaint(
            0,
            Hsv {
                hue: 0.0,
                saturation: 1.0,
                brightness: 1.0,
            },
        );
        let look = draft.look(false).unwrap();
        assert_eq!((look.shows, look.pixels), (Some(Shows::Colours), None));
        let sent = look.colours.unwrap().colours;
        assert_eq!(
            (sent.len(), sent[0].colour.as_str()),
            (draft.palette.count, "#ff0000")
        );
    }

    #[test]
    fn an_image_is_there_before_its_saved_and_the_colours_are_said_again_after_it() {
        let mut draft = Draft::of(&own(), CODE);
        draft.tab = BannerTab::Image;
        assert!(!draft.can_save(false, false), "no image yet");
        assert!(draft.can_save(true, true));
        let look = draft.look(true).unwrap();
        assert_eq!((look.shows, look.colours), (Some(Shows::Image), None));
        // An image was chosen, and then the colours again.
        draft.tab = BannerTab::Colours;
        assert!(draft.can_save(true, true));
        assert_eq!(draft.look(true).unwrap().shows, Some(Shows::Colours));
        assert!(draft.look(false).is_none());

        let mut kept = own();
        kept.picture = Some("/api/b".into());
        let draft = Draft::of(&kept, CODE);
        assert!(draft.tab == BannerTab::Image && !draft.can_save(true, false));
        assert!(draft.look(true).is_none(), "the image was all of it");
    }
}
