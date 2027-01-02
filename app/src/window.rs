//! The window on the screen: Windows' frame with Xovê's bar, its place, full screen, and coming forward.
use crate::{
    App, AppWindow, Chat, MarkMood, Place, Pressed, Scene, Showing, Squares, Watching, WindowButton, drawing,
    frame::{Bar, Button, Frame, News, screens},
    log,
    over::is_another_in_use,
    place::{self, Rect, Saved, Sight},
    settings,
    streams::{Screen, card::when_lost},
    watch,
};
use slint::{
    BackendSelector, CloseRequestResponse, ComponentHandle, Global, PhysicalSize, Timer, TimerMode,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            event::{ElementState, MouseButton, WindowEvent},
            keyboard::{Key, NamedKey},
            platform::windows::WindowExtWindows,
            window::{Icon, UserAttentionType, Window},
        },
    },
};
use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};
use xove_core::log::Entry;
use xove_design::{Background, background_of, waits_of};

/// How long after it last moved its place is saved: a crash loses no more than that.
const SETTLED: Duration = Duration::from_millis(500);
/// Once this window isn't in use, how often it's asked which program is, and whether this one is still in sight.
const ASKS: Duration = Duration::from_millis(100);

/// A card that was reset is back within a moment. It's looked for this many times, and this long passes between two.
const LOOKS: u32 = 20;
const BETWEEN: Duration = Duration::from_millis(250);

/// Picks what draws, before the first window. One that opens behind doesn't take the keyboard from the program in use.
/// `had_card`: the Xovê before this one, which crashed, was drawn by a graphics card.
pub fn pick_drawing(how: Opens, had_card: bool) -> Result<(), slint::PlatformError> {
    // The first one is Xovê's. The other is the small picture's, which never takes the keyboard.
    let active = Cell::new(matches!(how, Opens::AsUsual | Opens::InFront));
    let card = finds_card(xove_design::has_graphics_card, had_card, std::thread::sleep);
    if card {
        watch::drawn_by_card();
    }
    log::note(Entry::Drawn { by_card: card });
    drawn_by(card)
        .with_winit_window_attributes_hook(move |window| window.with_active(active.take()))
        .select()
}

/// What draws is chosen once: with the processor for a card that's only on its way back, there would be no card until Xovê
/// is closed.
fn finds_card(is_there: impl Fn() -> bool, had: bool, wait: impl Fn(Duration)) -> bool {
    let more = if had { LOOKS } else { 0 };
    is_there()
        || (0..more).any(|_| {
            wait(BETWEEN);
            is_there()
        })
}

/// Direct3D with a graphics card. Vulkan, which Slint picks first, stretches the last frame over the new size while the
/// window is resized, and stops for up to 90 ms at a step. Without a card, Slint's own drawing for processors: it only
/// draws again what changed.
pub fn drawn_by(card: bool) -> BackendSelector {
    let selector = BackendSelector::new();
    if card {
        match drawing::shared() {
            Some(shared) => selector.require_wgpu_30(shared),
            None => selector.require_d3d(),
        }
    } else {
        selector.renderer_name("software".into())
    }
}

/// How the window comes to the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The person has just opened it.
    AsUsual,
    /// It comes back to someone who was using it.
    InFront,
    /// Another program is in use: it stays behind.
    Behind,
    /// It was only in the taskbar, and stays there.
    Minimized,
    /// Only the icon in the tray: nobody asked for the window yet.
    InTray,
}

/// What its logo says and how far a wait is are drawn here.
pub fn says(window: &AppWindow) {
    use crate::{MarkSays, WaitCounts, Waits};
    waits_of!(window);
}

/// Shows it once it's ready, in its place, when the event loop starts. `file` remembers that place.
pub fn open(
    window: &AppWindow,
    file: Option<PathBuf>,
    how: Opens,
    videos: Option<&Screen>,
) -> Result<(), slint::EventLoopError> {
    says(window);
    let background = background_of!(window);
    if let Some(videos) = videos.cloned() {
        let steps = videos.clone();
        videos.on_lost(card_is_gone);
        background.before(move || steps.step());
        background.on_card(move |card| {
            if let Some((device, _)) = card {
                when_lost(device, card_is_gone);
            }
            videos.draw_on(card);
        });
    }
    if how == Opens::InTray {
        window.set_put_away(true);
        Chat::get(window).set_seen(false);
        watch::in_tray(true);
    }
    settings::follow(
        window,
        file.as_ref().map(|file| file.with_file_name("settings.json")),
    );
    let window = window.as_weak();
    slint::spawn_local(async move {
        let Some(window) = window.upgrade() else { return };
        let mut place = place::open_at(file.as_deref().and_then(place::read), &screens());
        // Maximizing brings a window to the front, over what the person is doing. So behind it only gets that size, and
        // is maximized, with this place to go back to, once it's used.
        let later: Rc<Cell<Option<Rect>>> = Rc::default();
        if matches!(how, Opens::Behind | Opens::Minimized | Opens::InTray) {
            later.set(place.filter(|place| place.maximized).map(|place| place.seen));
            place = place.map(|place| place.not_maximized(&screens()));
        }
        let frame = match window.window().winit_window().await {
            Ok(under) => dress(&window, &under, file, later, background),
            Err(_) => None,
        };
        if let (Some(frame), Some(place)) = (frame, place) {
            frame.cover(true);
            // Twice: going to a screen of another scale changes the size Windows gives it.
            frame.put(place.seen);
            frame.put(place.seen);
            // Said to Slint too, or it would give it a size of its own.
            let size = PhysicalSize::new(place.seen.width as u32, place.seen.height as u32);
            window.window().set_size(size);
            frame.put(place.seen);
            if place.maximized {
                window.window().set_maximized(true);
            }
        }
        if how == Opens::InTray {
            return;
        }
        if let Err(error) = window.show() {
            watch::failed(&error);
        }
        if let Some(frame) = frame {
            match how {
                Opens::Behind => frame.go_behind(),
                Opens::Minimized => frame.minimize(),
                Opens::AsUsual | Opens::InFront | Opens::InTray => {}
            }
            let window = window.as_weak();
            Timer::single_shot(Duration::ZERO, move || {
                frame.cover(false);
                if how == Opens::InFront {
                    frame.come_forward();
                }
                // Its button in the taskbar blinks only for someone who has something to read. Windows can refuse it
                // the front.
                if let Some(window) = window.upgrade()
                    && window.get_showing() == Showing::Crashed
                    && !frame.is_in_front()
                {
                    let blinks = Some(UserAttentionType::Informational);
                    window
                        .window()
                        .with_winit_window(|under: &Window| under.request_user_attention(blinks));
                }
            });
        }
    })?;
    Ok(())
}

/// Nothing of the window can be drawn any more, or no video decoded. It ends at once, and opens again where it was.
fn card_is_gone(why: String) {
    let error: Box<dyn std::error::Error> = format!("the graphics card is gone: {why}").into();
    watch::failed(&*error)
}

/// Puts Xovê's bar on it, and has it remember where it is.
fn dress(
    window: &AppWindow,
    under: &Window,
    file: Option<PathBuf>,
    maximize_later: Rc<Cell<Option<Rect>>>,
    background: Background,
) -> Option<Frame> {
    let behind = window.get_behind();
    let bar = Bar {
        behind: [behind.red(), behind.green(), behind.blue()],
        height: window.get_bar_height(),
        button: window.get_bar_button(),
        arrows: window.get_bar_arrows(),
        has_cog: window.get_has_settings(),
    };
    let has_cog = Rc::new(Cell::new(bar.has_cog));
    let now = has_cog.clone();
    window.on_bar_changed(move |has_settings| now.set(has_settings));
    let known: Rc<Cell<Option<Frame>>> = Rc::default();
    let save = {
        let (known, last, only_looks) = (known.clone(), Cell::new(None), maximize_later.clone());
        move || {
            // Not a place to remember.
            if only_looks.get().is_some() {
                return;
            }
            let Some((frame, file)) = known.get().zip(file.as_ref()) else {
                return;
            };
            let Some((seen, maximized)) = frame.place() else {
                return;
            };
            let now = Saved {
                seen,
                scale: frame.scale(),
                maximized,
            };
            if last.replace(Some(now)) != Some(now)
                && let Err(error) = place::write(file, &now)
            {
                eprintln!("The window's place wasn't saved: {error}");
            }
        }
    };
    let save = Rc::new(save);
    let settled = Rc::new(Timer::default());

    // Where it is in the window, while it's there.
    let mouse = Rc::new(Cell::new(None::<[f32; 2]>));
    let mouse_at = mouse.clone();
    let (shown, still) = (window.as_weak(), mouse.clone());
    window.on_bar_settled(move || {
        let (shown, still) = (shown.clone(), still.clone());
        // Not from inside what Slint is doing now.
        Timer::single_shot(Duration::ZERO, move || {
            if let (Some(window), Some([x, y])) = (shown.upgrade(), still.get()) {
                let position = slint::LogicalPosition::new(x, y);
                let moved = slint::platform::WindowEvent::PointerMoved { position };
                window.window().dispatch_event(moved);
            }
        });
    });
    let (weak, later) = (window.as_weak(), save.clone());
    let timer = settled.clone();
    let (this, minimized, zoomed) = (Frame::of(under)?, Cell::new(false), Timer::default());
    let frame = Frame::take(under, bar, has_cog, move |news| {
        let Some(window) = weak.upgrade() else { return };
        match news {
            News::Mouse(on, held) => {
                window.set_bar_pointed(on.map_or(WindowButton::None, Into::into));
                window.set_bar_pressed(held);
            }
            News::BarPressed => window.invoke_bar_was_pressed(),
            News::Goes { forward } => {
                // The wave starts from the mouse, as with any press.
                if let Some([x, y]) = mouse.get() {
                    let from = Pressed::get(&window);
                    from.set_x(x);
                    from.set_y(y);
                }
                window.invoke_mouse_goes(forward);
            }
            News::Held(held) => {
                let zooms = App::get(&window).invoke_hold(held);
                let watching = window.as_weak();
                // One after the other: streams that go to other places while everything changes size would run after it.
                zoomed.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(zooms.max(0) as u64),
                    move || {
                        if let Some(window) = watching.upgrade() {
                            Watching::get(&window).invoke_edge_held(held);
                        }
                    },
                );
            }
            News::Moved => {
                let now = this.is_minimized();
                if minimized.replace(now) != now {
                    watch::minimized(now);
                    chat_is_seen(&window, !now);
                }
                let save = later.clone();
                timer.start(TimerMode::SingleShot, SETTLED, move || save());
            }
        }
    })?;
    known.set(Some(frame));

    window.on_window_used(move |button| match button {
        WindowButton::Minimize => frame.press(Button::Minimize),
        WindowButton::Maximize => frame.press(Button::Maximize),
        WindowButton::Close => frame.press(Button::Close),
        WindowButton::None => {}
    });
    let before = save.clone();
    let elsewhere = Rc::new(Timer::default());
    // F11 before Slint hears it: an open menu or dialog would keep it.
    let weak = window.as_weak();
    window.window().on_winit_window_event(move |under, event| {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let at = position.to_logical::<f32>(under.scale_factor().into());
                mouse_at.set(Some([at.x, at.y]));
                background.point(Some([at.x, at.y]));
            }
            WindowEvent::CursorLeft { .. } => {
                mouse_at.set(None);
                background.point(None);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => background.press(),
            _ => {}
        }
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.logical_key == Key::Named(NamedKey::F11)
        {
            if let (Some(window), ElementState::Pressed, false) = (weak.upgrade(), event.state, event.repeat)
            {
                // In full screen there's no place to save, so what just changed is saved first.
                before();
                window.set_filled(!window.get_filled());
            }
            return EventResult::PreventDefault;
        }
        if let WindowEvent::Focused(yes) = event {
            watch::in_front(*yes);
            // It goes away without the keyboard, and then there's nothing to look for.
            if !*yes && let Some(window) = weak.upgrade().filter(AppWindow::get_put_away) {
                elsewhere.stop();
                window.set_in_use(false);
                return EventResult::Propagate;
            }
            if *yes && let Some(seen) = maximize_later.take() {
                // Not inside Windows' own message about it.
                Timer::single_shot(Duration::ZERO, move || frame.maximize(seen));
            }
            if let Some(window) = weak.upgrade() {
                window.set_in_use(*yes);
            }
            let shown = weak.clone();
            let mut sight = Sight::default();
            let tells = move || {
                // A dialog of ours, or none yet: it's asked again.
                if this.is_in_front() || is_another_in_use() != Some(true) {
                    return;
                }
                if let Some(away) = sight.look(this.in_sight())
                    && let Some(window) = shown.upgrade()
                {
                    window.invoke_elsewhere(away);
                    chat_is_seen(&window, !away);
                }
            };
            if *yes {
                elsewhere.stop();
                // Not inside Windows' own message about it.
                let shown = weak.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(window) = shown.upgrade() {
                        window.invoke_elsewhere(false);
                        window.invoke_is_used();
                        chat_is_seen(&window, true);
                    }
                });
            } else {
                elsewhere.start(TimerMode::Repeated, ASKS, tells);
            }
        }
        EventResult::Propagate
    });
    // It's hidden either way, and Xovê goes on without it or ends.
    let close = move |window: &AppWindow| {
        settled.stop();
        save();
        if window.invoke_stays() {
            watch::in_tray(true);
        } else {
            window.invoke_closes();
            let _ = slint::quit_event_loop();
        }
    };
    let close = Rc::new(close);
    let (weak, last) = (window.as_weak(), close.clone());
    window.on_close_anyway(move || {
        if let Some(window) = weak.upgrade() {
            last(&window);
            let _ = window.hide();
        }
    });
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        let Some(window) = weak.upgrade() else {
            return CloseRequestResponse::HideWindow;
        };
        window.invoke_close_pressed();
        if !window.invoke_may_close() {
            return CloseRequestResponse::KeepWindowShown;
        }
        close(&window);
        CloseRequestResponse::HideWindow
    });
    Some(frame)
}

/// What moves in the chat rests while it can't be seen, and never moves in a window that's closed.
fn chat_is_seen(window: &AppWindow, yes: bool) {
    Chat::get(window).set_seen(yes && !window.get_put_away());
}

/// Nothing of it is on the screen: it's in the taskbar, or closed.
pub fn is_away(window: &AppWindow) -> bool {
    window.get_put_away() || window.window().is_minimized()
}

/// The person can't see it: it's away, or behind another program that's in use.
pub fn is_out_of_sight(window: &AppWindow) -> bool {
    is_away(window) || !Chat::get(window).get_seen()
}

/// To the front, also from the taskbar and from the tray.
pub fn come_forward(window: &AppWindow) {
    let frame = window.window().with_winit_window(Frame::of).flatten();
    if window.get_put_away() {
        window.set_put_away(false);
        watch::in_tray(false);
        chat_is_seen(window, true);
        Chat::get(window).invoke_comes_back();
        // Seen once it's drawn, and not as it was before.
        if let Some(frame) = frame {
            frame.cover(true);
        }
        if let Err(error) = window.show() {
            watch::failed(&error);
        }
        if let Some(frame) = frame {
            Timer::single_shot(Duration::ZERO, move || {
                frame.cover(false);
                frame.come_forward();
            });
        }
        return;
    }
    window.window().set_minimized(false);
    if let Some(frame) = frame {
        frame.come_forward();
    }
}

/// How big its button's picture is for the largest scales. Windows makes it smaller.
const BUTTON: u32 = 64;

/// While I share, its button in the taskbar says so. Otherwise it's the program's own.
pub fn shows_live(window: &AppWindow, live: bool) {
    if window.get_says_live() == live {
        return;
    }
    window.set_says_live(live);
    let picture = live.then(|| xove_design::live_button(BUTTON));
    let icon = picture.and_then(|picture| Icon::from_rgba(picture.as_bytes().to_vec(), BUTTON, BUTTON).ok());
    window.window().with_winit_window(|under: &Window| {
        under.set_window_icon(icon.clone());
        under.set_taskbar_icon(icon);
    });
}

impl From<Button> for WindowButton {
    fn from(button: Button) -> Self {
        match button {
            Button::Minimize => Self::Minimize,
            Button::Maximize => Self::Maximize,
            Button::Close => Self::Close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_that_was_reset_is_waited_for_and_one_that_never_was_isnt() {
        // How many looks before it's there, whether there was one, whether it's found, and how long that took.
        for (back_at, had, found, waited) in [
            (0, true, true, 0),
            (3, true, true, 750),
            (20, true, true, 5000),
            (21, true, false, 5000),
            (3, false, false, 0),
        ] {
            let (looks, took) = (Cell::new(0), Cell::new(Duration::ZERO));
            let is_there = || looks.replace(looks.get() + 1) >= back_at;
            assert_eq!(
                finds_card(is_there, had, |time| took.set(took.get() + time)),
                found
            );
            assert_eq!(took.get(), Duration::from_millis(waited), "{back_at}");
        }
    }
}
