//! Where this PC's clock is, for days that begin and end where its person is.
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_ID_INVALID};

/// How many seconds this PC's clock is ahead of UTC. Less than 0 is behind it.
pub fn ahead() -> i64 {
    /// What Windows answers while summer time is on, and while it isn't.
    const SUMMER: u32 = 2;
    const STANDARD: u32 = 1;
    // SAFETY: plain numbers, all of which can be 0, that Windows fills in.
    let (now, zone) = unsafe {
        let mut zone = std::mem::zeroed();
        (GetTimeZoneInformation(&mut zone), zone)
    };
    let more = match now {
        TIME_ZONE_ID_INVALID => return 0,
        SUMMER => zone.DaylightBias,
        STANDARD => zone.StandardBias,
        _ => 0,
    };
    // Windows counts the minutes from here to UTC.
    -i64::from(zone.Bias + more) * 60
}
