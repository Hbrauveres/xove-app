//! Whether Home shows small pictures of what I share, or only its colours: one choice for my screen and my camera, which
//! stays as it was left.
use crate::{Sharing, place};
use slint::{ComponentHandle, Global};
use std::{fs, path::PathBuf, rc::Rc};
use tokio::sync::watch;

pub struct Preview {
    on: watch::Sender<bool>,
    file: Option<PathBuf>,
}

impl Preview {
    pub fn kept_in(file: Option<PathBuf>) -> Rc<Self> {
        let kept = file.as_ref().and_then(|file| fs::read(file).ok());
        let on = kept.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        // On until it's turned off.
        let on = watch::Sender::new(on.unwrap_or(true));
        Rc::new(Self { on, file })
    }

    /// For those who share.
    pub fn follow(&self) -> watch::Receiver<bool> {
        self.on.subscribe()
    }

    fn turn(&self) {
        let on = !*self.on.borrow();
        self.on.send_replace(on);
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &on)
        {
            eprintln!("Your choice about Home's preview wasn't saved: {error}");
        }
    }

    pub fn listen<W>(self: &Rc<Self>, window: &W)
    where
        W: ComponentHandle + 'static,
        for<'a> Sharing<'a>: Global<'a, W>,
    {
        let here = self.clone();
        Sharing::get(window).on_turn_preview(move || here.turn());
    }

    /// Xovê's window and the one over the other programs have the same switch.
    pub fn is_in<W>(self: &Rc<Self>, window: &W)
    where
        W: ComponentHandle + 'static,
        for<'a> Sharing<'a>: Global<'a, W>,
    {
        self.listen(window);
        let shown = window.as_weak();
        super::follow(self.follow(), move |on| {
            if let Some(window) = shown.upgrade() {
                Sharing::get(&window).set_preview(*on);
            }
        });
    }
}
