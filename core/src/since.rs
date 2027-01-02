//! How long ago something was, in words. Exact enough for a list of people.
pub use jiff::Timestamp;

use jiff::civil::DateTime;

const DAY: i64 = 24 * 60 * 60;

/// Until this moment. `ahead` is how many seconds this person's clock is ahead of UTC.
pub fn until_now(then: Timestamp, ahead: i64) -> String {
    since(then, Timestamp::now(), ahead)
}

/// The same for what happened lately: a day of the last week by its name, as there's only one of each.
pub fn lately(then: Timestamp, now: Timestamp, ahead: i64) -> String {
    // The first day that's counted from was a Thursday.
    const NAMES: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    let day = day(then, ahead);
    match self::day(now, ahead) - day {
        2..=6 => NAMES[day.rem_euclid(7) as usize].into(),
        _ => since(then, now, ahead),
    }
}

/// Days as on a calendar: last night was yesterday, however few hours ago.
fn day(at: Timestamp, ahead: i64) -> i64 {
    (at.as_second() + ahead).div_euclid(DAY)
}

pub fn since(then: Timestamp, now: Timestamp, ahead: i64) -> String {
    // A clock that's a little behind the API's isn't the future.
    let minutes = (now.as_second() - then.as_second()).max(0) / 60;
    let days = (day(now, ahead) - day(then, ahead)).max(0);
    let (many, what) = match days {
        _ if minutes == 0 => return "Just now".into(),
        _ if minutes < 60 => (minutes, "minute"),
        0 => (minutes / 60, "hour"),
        1 => return "Yesterday".into(),
        2..=13 => (days, "day"),
        14..=59 => (days / 7, "week"),
        60..=729 => (days / 30, "month"),
        _ => (days / 365, "year"),
    };
    format!("{many} {what}{} ago", if many == 1 { "" } else { "s" })
}

/// When it is, such as "21:40", on a clock that's so many seconds ahead of UTC.
pub fn clock(at: Timestamp, ahead: i64) -> String {
    let minutes = (at.as_second() + ahead).div_euclid(60).rem_euclid(24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// How long something has been going on, shortly: "12 min", "1 h 5 min".
pub fn lasted(since: Timestamp, now: Timestamp) -> String {
    let minutes = (now.as_second() - since.as_second()).max(0) / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{} min", minutes.max(1)),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// "1 January, 21:07", of two times by this PC's clock, as its files have them: "2027-01-01 21:07:09". One of another year
/// says which.
pub fn recorded(then: &str, now: &str) -> Option<String> {
    let [then, now] = [then, now].map(|time| time.trim().parse::<DateTime>().ok());
    let (then, now) = (then?, now?);
    let form = if then.year() == now.year() {
        "%-d %B, %H:%M"
    } else {
        "%-d %B %Y, %H:%M"
    };
    Some(then.strftime(form).to_string())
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
    fn a_record_says_its_day_and_its_year_only_when_its_another_one() {
        let now = "2027-01-02 10:00:00";
        for (then, says) in [
            ("2027-01-01 21:07:09", Some("1 January, 21:07")),
            ("2026-12-31 23:59:59", Some("31 December 2026, 23:59")),
            ("soon", None),
        ] {
            assert_eq!(recorded(then, now).as_deref(), says);
        }
    }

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
    fn it_says_when_and_how_long_something_has_been_going_on() {
        let at = |when: &str| when.parse::<Timestamp>().unwrap();
        for (when, ahead, says) in [
            ("2026-12-28T09:05:59Z", 0, "09:05"),
            ("2026-12-28T00:10:00Z", -3 * 3600, "21:10"),
            ("2026-12-28T23:30:00Z", 3600, "00:30"),
        ] {
            assert_eq!(clock(at(when), ahead), says);
        }
        let now = at("2026-12-28T12:00:00Z");
        for (since, says) in [
            ("2026-12-28T12:00:09Z", "1 min"),
            ("2026-12-28T11:59:30Z", "1 min"),
            ("2026-12-28T11:00:01Z", "59 min"),
            ("2026-12-28T10:00:00Z", "2 h"),
            ("2026-12-28T10:48:00Z", "1 h 12 min"),
        ] {
            assert_eq!(lasted(at(since), now), says, "{since}");
        }
    }

    #[test]
    fn it_says_how_long_ago() {
        let now: Timestamp = "2026-12-28T12:00:00Z".parse().unwrap();
        for (then, words) in [
            ("2026-12-28T12:00:09Z", "Just now"),
            ("2026-12-28T11:59:01Z", "Just now"),
            ("2026-12-28T11:59:00Z", "1 minute ago"),
            ("2026-12-28T11:00:01Z", "59 minutes ago"),
            ("2026-12-28T10:01:00Z", "1 hour ago"),
            ("2026-12-28T01:00:00Z", "11 hours ago"),
            ("2026-12-27T23:59:00Z", "Yesterday"),
            ("2026-12-27T00:00:00Z", "Yesterday"),
            ("2026-12-26T23:59:00Z", "2 days ago"),
            ("2026-12-20T11:00:00Z", "8 days ago"),
            ("2026-12-14T11:00:00Z", "2 weeks ago"),
            ("2026-10-28T11:00:00Z", "2 months ago"),
            ("2025-12-28T11:00:00Z", "12 months ago"),
            ("2024-12-01T11:00:00Z", "2 years ago"),
        ] {
            assert_eq!(since(then.parse().unwrap(), now, 0), words, "{then}");
        }
    }

    #[test]
    fn a_day_of_the_last_week_has_its_name() {
        // A Friday.
        let now: Timestamp = "2027-01-01T12:00:00Z".parse().unwrap();
        for (then, words) in [
            ("2027-01-01T10:00:00Z", "2 hours ago"),
            ("2026-12-31T10:00:00Z", "Yesterday"),
            ("2026-12-30T23:59:00Z", "Wednesday"),
            ("2026-12-27T10:00:00Z", "Sunday"),
            ("2026-12-26T00:00:00Z", "Saturday"),
            ("2026-12-25T23:59:00Z", "7 days ago"),
            ("2026-12-18T10:00:00Z", "2 weeks ago"),
        ] {
            assert_eq!(lately(then.parse().unwrap(), now, 0), words, "{then}");
        }
        // Still Tuesday in São Paulo.
        let night = "2026-12-30T01:00:00Z".parse().unwrap();
        assert_eq!(lately(night, now, -3 * 3600), "Tuesday");
    }

    #[test]
    fn a_day_begins_and_ends_where_the_person_is() {
        let at = |when: &str| when.parse::<Timestamp>().unwrap();
        // 21:00 and 9:00 in São Paulo, three hours behind; the same day in UTC.
        let (night, morning) = (at("2026-12-28T00:00:00Z"), at("2026-12-28T12:00:00Z"));
        assert_eq!(since(night, morning, -3 * 3600), "Yesterday");
        assert_eq!(since(night, morning, 0), "12 hours ago");
        // A little after midnight, a little before it is still minutes.
        assert_eq!(
            since(at("2026-12-28T02:50:00Z"), at("2026-12-28T03:10:00Z"), -3 * 3600),
            "20 minutes ago"
        );
    }
}
