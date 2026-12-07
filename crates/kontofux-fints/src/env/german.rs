//! German civil time without a time-zone database: the banks' time zone,
//! Europe/Berlin, is CET (UTC+1) and, from the last Sunday of March 01:00
//! UTC until the last Sunday of October 01:00 UTC, CEST (UTC+2), the rule
//! of Directive 2000/84/EC in force since 1996. "Today"
//! for an execution date or the bank's retention period is the bank's
//! today: between midnight and 01:00/02:00 German time, UTC is still
//! yesterday.

/// Seconds of an hour.
const HOUR: u64 = 3_600;
/// Seconds of a day.
const DAY: u64 = 86_400;

/// The German civil time of `utc`, both in seconds since 1970-01-01
/// 00:00:00 (UTC, respectively German local). `None` on overflow.
pub(super) fn local_seconds(utc: u64) -> Option<u64> {
    let year = year_of(utc / DAY)?;
    let summer = last_sunday(year, 3)?.checked_mul(DAY)?.checked_add(HOUR)?
        ..last_sunday(year, 10)?.checked_mul(DAY)?.checked_add(HOUR)?;
    let offset = if summer.contains(&utc) { 2 * HOUR } else { HOUR };
    utc.checked_add(offset)
}

/// The year of day `days` since 1970-01-01, in the proleptic Gregorian
/// calendar.
fn year_of(days: u64) -> Option<u64> {
    let mut year = (days / 366).checked_add(1970)?;
    while days_from_civil(year.checked_add(1)?, 1, 1)? <= days {
        year = year.checked_add(1)?;
    }
    Some(year)
}

/// The day, counted from 1970-01-01, of the last Sunday of `month` (March
/// or October, both of 31 days) in `year`.
fn last_sunday(year: u64, month: u64) -> Option<u64> {
    let last = days_from_civil(year, month, 31)?;
    // 1970-01-01 was a Thursday: day 0 has weekday 4 (Sunday = 0).
    let weekday = last.checked_add(4)? % 7;
    last.checked_sub(weekday)
}

/// Days from 1970-01-01 to the civil date (`year` from 1970).
#[allow(
    clippy::arithmetic_side_effects,
    reason = "inputs are a year from 1970 below 2^40, a month 1 to 12 and a day 1 to 31: no term overflows; the final difference is checked"
)]
fn days_from_civil(year: u64, month: u64, day: u64) -> Option<u64> {
    let year = if month <= 2 { year.checked_sub(1)? } else { year };
    if year >= 1 << 40 {
        return None;
    }
    let era = year / 400;
    let year_of_era = year % 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146_097 + day_of_era).checked_sub(719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds of 2026-`month`-`day` `hour`:`minute` UTC.
    fn utc(month: u64, day: u64, hour: u64, minute: u64) -> u64 {
        days_from_civil(2026, month, day).unwrap() * DAY + hour * HOUR + minute * 60
    }

    #[test]
    fn german_time_is_cet_in_winter_and_cest_in_summer() {
        assert_eq!(local_seconds(utc(12, 5, 23, 30)), Some(utc(12, 6, 0, 30)), "already the next day in Germany");
        assert_eq!(local_seconds(utc(7, 1, 22, 15)), Some(utc(7, 2, 0, 15)));
    }

    #[test]
    fn the_change_happens_at_one_o_clock_utc_on_the_last_sundays() {
        // 2026: 29 March and 25 October are the last Sundays.
        assert_eq!(local_seconds(utc(3, 29, 0, 59)), Some(utc(3, 29, 1, 59)));
        assert_eq!(local_seconds(utc(3, 29, 1, 0)), Some(utc(3, 29, 3, 0)));
        assert_eq!(local_seconds(utc(10, 25, 0, 59)), Some(utc(10, 25, 2, 59)));
        assert_eq!(local_seconds(utc(10, 25, 1, 0)), Some(utc(10, 25, 2, 0)));
    }

    #[test]
    fn days_count_from_1970() {
        assert_eq!(days_from_civil(1970, 1, 1), Some(0));
        assert_eq!(days_from_civil(2000, 2, 29), Some(11_016));
        assert_eq!(year_of(11_016), Some(2000));
    }
}
