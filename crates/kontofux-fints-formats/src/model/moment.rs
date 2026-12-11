//! Points in time as the formats write them: a date and a time of day with
//! the offset from UTC, where the format gives one.

use crate::types::{Date, Time, Timestamp};

const MINUTES_PER_DAY: i64 = 24 * 60;

/// A date and time as the bank wrote it: the local time, with its offset
/// from UTC where the format gives one (camt `ISODateTime`, MT942 `:13D:`).
/// Fractions of a second are not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DateTime {
    pub(crate) local: Timestamp,
    pub(crate) utc_offset: Option<i16>,
}

impl DateTime {
    /// The date and time as written, in the bank's own time.
    pub fn local(&self) -> Timestamp {
        self.local
    }

    /// The date as written.
    pub fn date(&self) -> Date {
        self.local.date()
    }

    /// The time of day as written. `24:00:00`, which ISO 8601 allows for
    /// the end of a day, is 23:59:59.
    pub fn time(&self) -> Time {
        self.local.time()
    }

    /// How many minutes the local time is ahead of UTC: 60 for `+01:00`, 0
    /// for `Z`. `None` where the bank wrote no offset.
    pub fn utc_offset_minutes(&self) -> Option<i16> {
        self.utc_offset
    }

    /// The same moment in UTC, where the offset is known.
    pub fn to_utc(&self) -> Option<Timestamp> {
        let time = self.local.time();
        let minutes = i64::from(time.hour()).checked_mul(60)?.checked_add(i64::from(time.minute()))?;
        let minutes = minutes.checked_sub(i64::from(self.utc_offset?))?;
        let date = self.local.date().checked_add_days(minutes.div_euclid(MINUTES_PER_DAY))?;
        let minutes = minutes.rem_euclid(MINUTES_PER_DAY);
        let (hour, minute) = (minutes.checked_div(60)?, minutes.checked_rem(60)?);
        let time = Time::new(u8::try_from(hour).ok()?, u8::try_from(minute).ok()?, time.second()).ok()?;
        Some(Timestamp::new(date, time))
    }
}

/// A range of time with both ends (camt `FrToDt`): what a statement covers,
/// or the days an interest is calculated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimeRange {
    pub(crate) from: DateTime,
    pub(crate) to: DateTime,
}

impl TimeRange {
    /// The start.
    pub fn from(&self) -> DateTime {
        self.from
    }

    /// The end, as the bank wrote it: German banks write the last second of
    /// the last day (DFÜ agreement appendix 3, 7.1.5).
    pub fn to(&self) -> DateTime {
        self.to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, utc_offset: Option<i16>) -> DateTime {
        DateTime { local: Timestamp::parse(text).unwrap(), utc_offset }
    }

    #[test]
    fn utc_crosses_midnight_in_both_directions() {
        let utc = |text, offset| at(text, Some(offset)).to_utc().map(|utc| utc.to_string());
        assert_eq!(utc("2027-01-01T00:30:15", 60).as_deref(), Some("2026-12-31T23:30:15"));
        assert_eq!(utc("2026-12-31T22:00:00", -180).as_deref(), Some("2027-01-01T01:00:00"));
        assert_eq!(at("2026-12-31T22:00:00", None).to_utc(), None);
    }
}
