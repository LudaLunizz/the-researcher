// SPDX-License-Identifier: MIT
//! Time bands for the chooser: the Day | Week | Month | All chips and the headings rows are
//! grouped under (Today, Yesterday, Earlier this week, Earlier this month, Older). Plain
//! functions, so the window and the tests use the same maths.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Chip {
    Day,
    Week,
    Month,
    All,
    /// Not a time: the chats the user marked (chats tab only).
    Marked,
}

impl Chip {
    pub(crate) const EVERY: [Chip; 4] = [Chip::Day, Chip::Week, Chip::Month, Chip::All];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Chip::Day => "Day",
            Chip::Week => "Week",
            Chip::Month => "Month",
            Chip::All => "All",
            Chip::Marked => "Marked",
        }
    }

    /// The word kept in ui.json.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Chip::Day => "day",
            Chip::Week => "week",
            Chip::Month => "month",
            Chip::All => "all",
            Chip::Marked => "marked",
        }
    }

    pub(crate) fn from_key(k: &str) -> Option<Chip> {
        Chip::EVERY.into_iter().chain([Chip::Marked]).find(|c| c.key() == k)
    }

    /// True when a row of time `when` (seconds since the epoch) falls inside the chip: the last
    /// 24 hours, 7 days or 30 days. All holds every row, one without a time too.
    pub(crate) fn holds(self, now: &ZonedDateTime, when: Option<i64>) -> bool {
        if self == Chip::All {
            return true;
        }
        let Some(w) = when else { return false };
        // like `local`: a time out of range counts as now
        let t = Timestamp::from_second(w).unwrap_or_else(|_| Timestamp::now());
        let age = now.timestamp().duration_since(t);
        match self {
            Chip::Day => age < SignedDuration::from_hours(24),
            Chip::Week => age < WEEK,
            Chip::Month => age < MONTH,
            Chip::All => true,
            Chip::Marked => false, // decided by the row's mark, not its time
        }
    }
}

/// The Week and Month limits, shared by the chips and the headings so they cannot drift apart.
const WEEK: SignedDuration = SignedDuration::from_hours(7 * 24);
const MONTH: SignedDuration = SignedDuration::from_hours(30 * 24);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Band {
    Today,
    Yesterday,
    Week,
    Month,
    Older,
}

impl Band {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Band::Today => "Today",
            Band::Yesterday => "Yesterday",
            Band::Week => "Earlier this week",
            Band::Month => "Earlier this month",
            Band::Older => "Older",
        }
    }
}

/// Start of a local day (the earliest instant, so a DST change cannot skip it). Where the clocks
/// go forward at midnight (Chile, Paraguay) the day starts at the first hour that exists.
fn day_start(tz: &TimeZone, day: civil::Date) -> Option<ZonedDateTime> {
    day.to_zoned_datetime(tz.clone()).ok()
}

/// The heading a time sits under: Today and Yesterday follow local midnight, the rest the age
/// (7 and 30 days). A time in the future counts as Today.
pub(crate) fn band(now: &ZonedDateTime, t: &ZonedDateTime) -> Band {
    let tz = now.time_zone();
    let today = now.date();
    if day_start(tz, today).is_none_or(|m| *t >= m) {
        return Band::Today;
    }
    if today.yesterday().ok().and_then(|d| day_start(tz, d)).is_none_or(|m| *t >= m) {
        return Band::Yesterday;
    }
    let age = now.timestamp().duration_since(t.timestamp());
    if age < WEEK {
        Band::Week
    } else if age < MONTH {
        Band::Month
    } else {
        Band::Older
    }
}

/// Seconds since the epoch of an ISO time (`2026-11-16T10:00:00Z`), or None.
pub(crate) fn parse_iso(t: &str) -> Option<i64> {
    t.parse::<Timestamp>().ok().map(Timestamp::as_second)
}

/// Seconds since the epoch as local time.
pub(crate) fn local(secs: i64) -> ZonedDateTime {
    Timestamp::from_second(secs).map_or_else(|_| ZonedDateTime::now(), |t| t.to_zoned_datetime(TimeZone::system()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz;

    /// The instant of an RFC 3339 time, shown at +01:00 (Brussels in winter).
    fn at(s: &str) -> ZonedDateTime {
        s.parse::<Timestamp>().unwrap().to_zoned_datetime(TimeZone::fixed(tz::Offset::constant(1)))
    }

    #[test]
    fn bands_follow_local_midnight_then_age() {
        let now = at("2026-11-19T10:00:00+01:00");
        assert_eq!(band(&now, &at("2026-11-19T00:00:00+01:00")), Band::Today);
        assert_eq!(band(&now, &at("2026-11-20T08:00:00+01:00")), Band::Today); // future
        assert_eq!(band(&now, &at("2026-11-18T23:59:59+01:00")), Band::Yesterday);
        assert_eq!(band(&now, &at("2026-11-18T00:00:00+01:00")), Band::Yesterday);
        assert_eq!(band(&now, &at("2026-11-17T23:59:59+01:00")), Band::Week);
        assert_eq!(band(&now, &at("2026-11-12T10:00:01+01:00")), Band::Week);
        assert_eq!(band(&now, &at("2026-11-12T10:00:00+01:00")), Band::Month); // exactly 7 days
        assert_eq!(band(&now, &at("2026-10-20T10:00:01+01:00")), Band::Month);
        assert_eq!(band(&now, &at("2026-10-20T10:00:00+01:00")), Band::Older); // exactly 30 days
    }

    #[test]
    fn midnight_is_local_not_utc() {
        // 23:30 UTC on the 18th is already the 19th at +01:00
        let now = at("2026-11-19T10:00:00+01:00");
        let t = at("2026-11-18T23:30:00Z");
        assert_eq!(band(&now, &t), Band::Today);
        let now_utc = now.with_time_zone(TimeZone::UTC);
        assert_eq!(band(&now_utc, &t.with_time_zone(TimeZone::UTC)), Band::Yesterday);
    }

    #[test]
    fn chips_are_24h_7d_30d() {
        let now = at("2026-11-19T10:00:00+01:00");
        let t = |s| at(s);
        assert!(Chip::Day.holds(&now, Some(t("2026-11-18T10:00:01+01:00").timestamp().as_second())));
        assert!(!Chip::Day.holds(&now, Some(t("2026-11-18T10:00:00+01:00").timestamp().as_second())));
        assert!(Chip::Week.holds(&now, Some(t("2026-11-12T10:00:01+01:00").timestamp().as_second())));
        assert!(!Chip::Week.holds(&now, Some(t("2026-11-12T10:00:00+01:00").timestamp().as_second())));
        assert!(Chip::Month.holds(&now, Some(t("2026-10-20T10:00:01+01:00").timestamp().as_second())));
        assert!(!Chip::Month.holds(&now, Some(t("2026-10-20T10:00:00+01:00").timestamp().as_second())));
        assert!(Chip::All.holds(&now, Some(t("2000-01-01T00:00:00Z").timestamp().as_second())));
        assert_eq!(Chip::from_key("week"), Some(Chip::Week));
        assert_eq!(Chip::from_key("marked"), Some(Chip::Marked));
        assert!(Chip::All.holds(&now, None)); // a row without a time
        assert!(!Chip::Week.holds(&now, None));
        assert!(!Chip::Marked.holds(&now, Some(t("2026-11-19T09:00:00+01:00").timestamp().as_second()))); // a mark, not a time
        assert_eq!(Chip::from_key("x"), None);
        assert_eq!(parse_iso("2026-11-16T10:00:00Z"), Some(1_794_823_200));
        assert_eq!(parse_iso("nope"), None);
    }
}
