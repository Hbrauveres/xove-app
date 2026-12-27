//! What Xovê does, with no window and no Windows code: the API, events and the room.
//!
//! [`live::start`] follows the API and keeps one [`now::Now`]: who I am, my seat, the room, and whether the
//! connection is good. Screens read it and hear when it changes; nothing is asked on a timer.
#![forbid(unsafe_code)]
pub mod addresses;
pub mod api;
pub mod cookies;
pub mod event;
pub mod live;
pub mod now;
pub mod room;
pub mod status;
