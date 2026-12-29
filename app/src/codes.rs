//! What the code fields do with their letters: `xove_design::code` decides.
use crate::{AppWindow, CodeEdit, Codes};
use slint::{Global, ModelRc, SharedString};
use xove_design::code;

pub fn connect(window: &AppWindow) {
    let codes = Codes::get(window);
    codes.on_letters(|boxes| {
        let letters = code::letters(&boxes).into_iter().map(SharedString::from);
        ModelRc::from(letters.collect::<Vec<_>>().as_slice())
    });
    codes.on_written(|boxes| code::written(&boxes).into());
    codes.on_edited(|old, new, caret| {
        let (boxes, caret) = code::edited(&old, &new, usize::try_from(caret).unwrap_or(0));
        CodeEdit {
            code: code::code(&boxes).into(),
            boxes: boxes.into(),
            caret: caret as i32,
        }
    });
}
