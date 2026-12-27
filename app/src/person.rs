//! Whose account it is, on the card that asks: their name, picture and banner, made ready before the card shows them.
use crate::{AppWindow, Banner, Person};
use slint::{Image, SharedPixelBuffer, Weak};
use std::{io::Cursor, time::Duration};
use tokio::{sync::watch, time::timeout};
use xove_core::{
    api::Api,
    now::{Me, Now},
};
use xove_design::{Picture, Spot, banner_of, colour, drawn, from_code};

/// How long the card waits for the pictures. After it, the person is shown without them.
const PATIENCE: Duration = Duration::from_secs(3);
/// More points than the API ever gives a picture.
const LARGEST: u32 = 4096;
/// The face at its largest, on a display at 200%.
const FACE: u32 = 256;

/// Fills the window each time someone is asked if it's them, and then says so in `ready`.
pub async fn follow(
    mut news: watch::Receiver<Now>,
    api: Api,
    window: Weak<AppWindow>,
    ready: watch::Sender<Option<Me>>,
) {
    loop {
        let me = {
            let now = news.borrow_and_update();
            now.me.clone().filter(|_| now.asks_who())
        };
        if let Some(me) = me
            && ready.borrow().as_ref() != Some(&me)
        {
            let (face, banner) = pictures(&api, &me).await;
            let shown = me.clone();
            let filled = window.upgrade_in_event_loop(move |window| {
                let image = |picture: Option<Picture>| {
                    picture.map(Image::from_rgba8_premultiplied).unwrap_or_default()
                };
                let [picture, light] = banner.map_or([None, None], |both| both.map(Some));
                window.set_person(Person {
                    name: shown.name.as_str().into(),
                    first_name: first_name(&shown.name).into(),
                    initials: initials(&shown.name).into(),
                    tag: tag(shown.code.as_str()).into(),
                    email: shown.email.as_str().into(),
                    picture: image(face),
                    banner: Banner {
                        picture: image(picture),
                        light: image(light),
                    },
                });
            });
            if filled.is_err() {
                return;
            }
            ready.send_replace(Some(me));
        }
        if news.changed().await.is_err() {
            return;
        }
    }
}

async fn pictures(api: &Api, me: &Me) -> (Option<Picture>, Option<[Picture; 2]>) {
    let get = async |path: Option<&str>| {
        let bytes = timeout(PATIENCE, api.picture(path?)).await.ok()?.ok()?;
        Some(bytes)
    };
    let (face, banner) = tokio::join!(get(me.picture.as_deref()), get(me.banner.shown_picture()));
    let me = me.clone();
    // Away from what answers the network: it takes a few milliseconds.
    let made = tokio::task::spawn_blocking(move || {
        let face = face.and_then(|bytes| decoded(&bytes, Some(FACE)));
        let banner = banner
            .and_then(|bytes| decoded(&bytes, None))
            .or_else(|| drawn(&spots(&me)));
        (face, banner.and_then(|picture| banner_of(&picture)))
    });
    made.await.unwrap_or_default()
}

fn spots(me: &Me) -> Vec<Spot> {
    let own = me.banner.colours.iter().flat_map(|all| &all.colours);
    let own: Vec<_> = own
        .filter_map(|dot| {
            Some(Spot {
                colour: colour(&dot.colour)?,
                x: dot.x.into(),
                y: dot.y.into(),
                strength: dot.strength.into(),
            })
        })
        .collect();
    if own.is_empty() {
        from_code(me.code.as_str())
    } else {
        own
    }
}

/// Smaller when it's more than `most` across, so it's as sharp as it can be when it's drawn small.
fn decoded(bytes: &[u8], most: Option<u32>) -> Option<Picture> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LARGEST), Some(LARGEST));
    reader.limits(limits);
    let mut image = reader.decode().ok()?;
    if let Some(most) = most.filter(|most| image.width().max(image.height()) > *most) {
        image = image.thumbnail(most, most);
    }
    let mut image = image.into_rgba8();
    for point in image.pixels_mut() {
        let [r, g, b, a] = point.0;
        let part = |part: u8| (u16::from(part) * u16::from(a) / 255) as u8;
        point.0 = [part(r), part(g), part(b), a];
    }
    Some(SharedPixelBuffer::clone_from_slice(
        image.as_raw(),
        image.width(),
        image.height(),
    ))
}

/// The hyphen makes it easier to read out.
fn tag(code: &str) -> String {
    match code.split_at_checked(4) {
        Some((first, last)) if last.len() == 4 => format!("{first}-{last}"),
        _ => code.to_owned(),
    }
}

fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// The first letters of the first and the last name.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let ends = [words.next(), words.next_back()];
    let letters = ends.into_iter().flatten().filter_map(|word| word.chars().next());
    letters.flat_map(char::to_uppercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_a_code_are_shown_as_people_read_them() {
        for (name, first, letters) in [
            ("Ana", "Ana", "A"),
            ("  Hugo de Barros ", "Hugo", "HB"),
            ("élia ßen", "élia", "ÉSS"),
            ("", "", ""),
        ] {
            assert_eq!((first_name(name), initials(name).as_str()), (first, letters));
        }
        assert_eq!(tag("CZ7ZYB3S"), "CZ7Z-YB3S");
        assert_eq!(tag("ANA"), "ANA");
    }

    #[test]
    fn a_picture_is_read_and_made_small_and_anything_else_is_none() {
        let mut png = Vec::new();
        let red = image::RgbaImage::from_pixel(600, 300, image::Rgba([200, 0, 0, 255]));
        red.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let small = decoded(&png, Some(FACE)).unwrap();
        assert_eq!((small.width(), small.height()), (256, 128));
        assert_eq!(small.as_slice()[0].r, 200);
        assert_eq!(decoded(&png, None).unwrap().width(), 600);
        for wrong in [&b""[..], b"<svg/>", &png[..40]] {
            assert!(decoded(wrong, None).is_none());
        }
    }

    #[test]
    fn a_banner_is_the_persons_own_colours_or_their_codes() {
        let me = |banner: &str| -> Me {
            let whole =
                format!(r#"{{"code":"CZ7ZYB3S","name":"Hugo","picture":null,"status":"MEMBER"{banner}}}"#);
            serde_json::from_str(&whole).unwrap()
        };
        assert_eq!(spots(&me("")), from_code("CZ7ZYB3S"));
        assert_eq!(
            spots(&me(r#","banner":null,"bannerColours":null,"bannerShows":null"#)),
            from_code("CZ7ZYB3S")
        );
        let colours = r##"{"type":"spots","colours":[{"colour":"#102030","x":10,"y":20,"strength":30}]}"##;
        let own = me(&format!(r#","bannerColours":{colours}"#));
        assert_eq!(
            spots(&own),
            [Spot {
                colour: [16, 32, 48],
                x: 10.0,
                y: 20.0,
                strength: 30.0
            }]
        );
        let kept = format!(r#","banner":"/api/b","bannerColours":{colours}"#);
        assert_eq!(me(&kept).banner.shown_picture(), Some("/api/b"));
        let hidden = me(&format!(r#"{kept},"bannerShows":"colours""#));
        assert_eq!(hidden.banner.shown_picture(), None);
    }
}
