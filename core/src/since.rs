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

#[cfg(test)]
mod tests {
    use super::*;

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
