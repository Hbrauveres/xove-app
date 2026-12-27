//! The background of the screens before Xovê is open: slow height lines in small squares that answer the mouse. What
//! moves is in `moves.rs`, and the drawing, on the graphics card, in `card.rs` and `scene.wgsl`.
mod card;
mod moves;

pub use moves::Look;

use card::Card;
use moves::Moves;
use slint::{ComponentHandle, GraphicsAPI, Image, RenderingState, Window};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

/// What's drawn is measured on a window this big, and grows and shrinks with the real one between these two.
const DRAWN: [f32; 2] = [1920.0, 1080.0];
const SMALLEST: f32 = 2.0 / 3.0;
const BIGGEST: f32 = 4.0 / 3.0;

/// How many of Slint's own pixels one of the drawing's is, in a window of this size in the same pixels.
pub fn grown(width: f32, height: f32) -> f32 {
    (width / DRAWN[0]).min(height / DRAWN[1]).clamp(SMALLEST, BIGGEST)
}

#[derive(Clone)]
pub struct Background(Rc<Inner>);

/// Does something with the window, while there's one.
type WithWindow = Box<dyn Fn(&dyn Fn(&Window))>;

struct Inner {
    window: WithWindow,
    moves: RefCell<Moves>,
    /// The window is the one in use. Otherwise it stands still and asks for nothing.
    in_use: Cell<bool>,
    /// Whether it moved in the last frame, and when that was.
    last: Cell<Option<Instant>>,
    on_frame: RefCell<Option<Box<dyn FnMut()>>>,
}

impl Background {
    /// `show` gets the picture to put behind everything. Without a graphics card it never does, and the window keeps
    /// its plain colour.
    pub fn behind<W: ComponentHandle + 'static>(window: &W, show: impl Fn(&W, Image) + 'static) -> Self {
        let weak = window.as_weak();
        let this = Self(Rc::new(Inner {
            window: Box::new(move |then| {
                if let Some(window) = weak.upgrade() {
                    then(window.window());
                }
            }),
            moves: RefCell::new(Moves::new(Look::SIGN_IN)),
            in_use: Cell::default(),
            last: Cell::default(),
            on_frame: RefCell::default(),
        }));
        let (drawn, weak, mut card) = (this.clone(), window.as_weak(), None);
        // Refused only where there's no graphics card, as in the tests.
        let _ = window
            .window()
            .set_rendering_notifier(move |state, api| match (state, api) {
                (RenderingState::RenderingSetup, GraphicsAPI::WGPU30 { device, queue, .. }) => {
                    card = Some(Card::new(device, queue));
                }
                (RenderingState::RenderingTeardown, _) => card = None,
                (RenderingState::BeforeRendering, _) => {
                    if let Some(told) = drawn.0.on_frame.borrow_mut().as_mut() {
                        told();
                    }
                    if let (Some(card), Some(window)) = (&mut card, weak.upgrade()) {
                        let (size, scale) = (window.window().size(), window.window().scale_factor());
                        let part = grown(size.width as f32 / scale, size.height as f32 / scale) * scale;
                        if let Some(picture) = drawn.draw(card, [size.width, size.height], part) {
                            show(&window, picture);
                        }
                    }
                }
                (RenderingState::AfterRendering, _) if drawn.moves() => {
                    (drawn.0.window)(&Window::request_redraw);
                }
                _ => {}
            });
        this
    }

    fn draw(&self, card: &mut Card, size: [u32; 2], scale: f32) -> Option<Image> {
        let mut moves = self.0.moves.borrow_mut();
        if self.0.in_use.get() {
            let now = Instant::now();
            if let Some(last) = self.0.last.replace(Some(now)) {
                moves.advance(now - last);
            }
        } else {
            self.0.last.set(None);
        }
        card.draw(size, scale, &moves)
    }

    /// Whether it asks for the next frame by itself.
    pub fn moves(&self) -> bool {
        self.0.in_use.get() && !self.0.moves.borrow().is_still()
    }

    /// Told before each frame, to measure them.
    pub fn on_frame(&self, told: impl FnMut() + 'static) {
        *self.0.on_frame.borrow_mut() = Some(Box::new(told));
    }

    pub fn use_it(&self, in_use: bool) {
        if self.0.in_use.replace(in_use) != in_use {
            self.again();
        }
    }

    /// Windows shows no animations, or shows them again.
    pub fn keep_still(&self, still: bool) {
        self.0.moves.borrow_mut().keep_still(still);
        self.again();
    }

    pub fn become_like(&self, look: Look) {
        self.0.moves.borrow_mut().become_like(look);
        self.again();
    }

    /// Where the mouse is in the window, in Slint's pixels, or nothing when it left.
    pub fn point(&self, at: Option<[f32; 2]>) {
        let part = Cell::new(1.0);
        (self.0.window)(&|window: &Window| {
            let (size, scale) = (window.size(), window.scale_factor());
            part.set(grown(size.width as f32 / scale, size.height as f32 / scale));
        });
        self.0
            .moves
            .borrow_mut()
            .point(at.map(|at| at.map(|along| along / part.get())));
    }

    /// A press where the mouse is.
    pub fn press(&self) {
        self.0.moves.borrow_mut().press();
    }

    fn again(&self) {
        (self.0.window)(&Window::request_redraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_grows_with_the_window_between_its_two_ends() {
        assert_eq!(grown(1920.0, 1080.0), 1.0);
        assert_eq!(grown(2560.0, 1440.0), BIGGEST);
        assert_eq!(grown(3840.0, 2160.0), BIGGEST);
        assert_eq!(grown(1280.0, 720.0), SMALLEST);
        assert_eq!(grown(800.0, 600.0), SMALLEST);
        // The side with less room decides.
        assert_eq!(grown(2560.0, 1080.0), 1.0);
    }
}
