//! What Xovê does, with no window and no Windows code: the API, events and the room.
//!
//! [`live::start`] follows the API and keeps one [`now::Now`]: who I am, my rooms, the one I went into, and whether the
//! connection is good. What the room writes is beside it, in a [`chat::Chat`]. [`sign_in::start`] signs in through the browser. Screens read it and hear when it changes; nothing is asked on a timer.
#![forbid(unsafe_code)]
pub mod addresses;
pub mod admin;
pub mod again;
pub mod api;
pub mod apps;
pub mod camera;
pub mod chat;
pub mod coming_in;
pub mod comments;
pub mod cookies;
pub mod crop;
pub mod earlier;
pub mod event;
pub mod hearing;
pub mod live;
pub mod log;
pub mod look;
pub mod moderation;
pub mod networks;
pub mod notify;
pub mod now;
pub mod people;
pub mod pip;
pub mod press;
pub mod profile;
pub mod quality;
pub mod recording;
pub mod room;
pub mod rooms;
pub mod rules;
pub mod shapes;
pub mod sharing;
pub mod sign_in;
pub mod since;
pub mod sound;
pub mod statistics;
pub mod status;
pub mod stills;
pub mod talk;
pub mod tiles;
pub mod tray;
pub mod typing;
pub mod update;
pub mod version;
pub mod view;
pub mod voice;
pub mod whole_profile;
pub mod written;

pub use url::Url;
