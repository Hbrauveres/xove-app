//! How long ago something was, in words. Exact enough for a list of people.
use jiff::Timestamp;

const DAY: i64 = 24 * 60 * 60;

/// Until this moment.
pub fn until_now(then: Timestamp) -> String {
    since(then, Timestamp::now())
}

pub fn since(then: Timestamp, now: Timestamp) -> String {
    // A clock that's a little behind the API's isn't the future.
    let days = (now.as_second() - then.as_second()).max(0) / DAY;
    let (many, what) = match days {
        0 => return "Today".into(),
        1 => return "Yesterday".into(),
        2..=13 => (days, "day"),
        14..=59 => (days / 7, "week"),
        60..=729 => (days / 30, "month"),
        _ => (days / 365, "year"),
    };
    format!("{many} {what}s ago")
}

/// How long until something ends, from now.
pub fn left_from_now(then: Timestamp) -> String {
    left(then, Timestamp::now())
}

pub fn left(then: Timestamp, now: Timestamp) -> String {
    // Rounded up: it's never over before it says so.
    let minutes = u64::try_from(then.as_second() - now.as_second())
        .unwrap_or(0)
        .max(1)
        .div_ceil(60);
    let (many, what) = match minutes {
        ..=59 => (minutes, "minute"),
        // 24 hours are said as they're chosen: 1 day.
        60..=1380 => (minutes.div_ceil(60), "hour"),
        _ => (minutes.div_ceil(1440), "day"),
    };
    format!("{many} {what}{}", if many == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_how_long_is_left() {
        let now: Timestamp = "2026-12-28T12:00:00Z".parse().unwrap();
        for (then, words) in [
            ("2026-12-28T11:00:00Z", "1 minute"),
            ("2026-12-28T12:59:30Z", "1 hour"),
            ("2026-12-28T12:20:00Z", "20 minutes"),
            ("2026-12-28T18:00:00Z", "6 hours"),
            ("2026-12-29T12:00:00Z", "1 day"),
            ("2027-01-04T11:59:00Z", "7 days"),
        ] {
            assert_eq!(left(then.parse().unwrap(), now), words, "{then}");
        }
    }

    #[test]
    fn it_says_how_long_ago() {
        let now: Timestamp = "2026-12-28T12:00:00Z".parse().unwrap();
        for (then, words) in [
            ("2026-12-28T12:00:09Z", "Today"),
            ("2026-12-28T01:00:00Z", "Today"),
            ("2026-12-27T11:00:00Z", "Yesterday"),
            ("2026-12-20T11:00:00Z", "8 days ago"),
            ("2026-12-14T11:00:00Z", "2 weeks ago"),
            ("2026-10-28T11:00:00Z", "2 months ago"),
            ("2025-12-28T11:00:00Z", "12 months ago"),
            ("2024-12-01T11:00:00Z", "2 years ago"),
        ] {
            assert_eq!(since(then.parse().unwrap(), now), words, "{then}");
        }
    }
}
