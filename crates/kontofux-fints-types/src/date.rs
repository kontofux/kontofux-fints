//! Calendar dates, times of day and timestamps. Nothing here reads a clock.

use std::fmt;
use std::str::FromStr;

use crate::{InvalidReason, InvalidValue};

/// A day of the proleptic Gregorian calendar, years 1 to 9999.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

/// A day of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Weekday {
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
    /// Sunday.
    Sunday,
}

impl Weekday {
    /// Whether the day is a Saturday or a Sunday.
    pub fn is_weekend(self) -> bool {
        matches!(self, Self::Saturday | Self::Sunday)
    }
}

impl Date {
    /// Validates a date: years 1 to 9999, months 1 to 12, and a day that
    /// exists in its month.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(year: u16, month: u8, day: u8) -> Result<Self, InvalidValue> {
        if !(1..=9999).contains(&year) || day == 0 || day > days_in_month(year, month) {
            return Err(InvalidValue::new("date", InvalidReason::OutOfRange));
        }
        Ok(Self { year, month, day })
    }

    /// Reads the ISO form `YYYY-MM-DD` (for example `2026-12-06`), nothing
    /// else.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        let malformed = InvalidValue::new("date", InvalidReason::Malformed);
        let [year, month, day] = fields(text, b'-', [4, 2, 2]).ok_or(malformed)?;
        Self::new(narrow(year)?, narrow(month)?, narrow(day)?)
    }

    /// The year, 1 to 9999.
    pub fn year(self) -> u16 {
        self.year
    }

    /// The month, 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day of the month, starting at 1.
    pub fn day(self) -> u8 {
        self.day
    }

    /// The day of the week.
    pub fn weekday(self) -> Weekday {
        // Day number 0 (0000-03-01 proleptic) was a Wednesday.
        const DAYS: [Weekday; 7] = [
            Weekday::Wednesday,
            Weekday::Thursday,
            Weekday::Friday,
            Weekday::Saturday,
            Weekday::Sunday,
            Weekday::Monday,
            Weekday::Tuesday,
        ];
        let index = usize::try_from(self.day_number().rem_euclid(7)).unwrap_or_default();
        DAYS.get(index).copied().unwrap_or(Weekday::Wednesday)
    }

    /// The date `days` days later (earlier for a negative number); `None`
    /// outside the years 1 to 9999.
    pub fn checked_add_days(self, days: i64) -> Option<Self> {
        Self::from_day_number(self.day_number().checked_add(days)?)
    }

    /// The number of days from this date to `later`; negative if `later`
    /// is earlier.
    #[allow(clippy::arithmetic_side_effects, reason = "two day numbers below 4 million: no overflow")]
    pub fn days_until(self, later: Self) -> i64 {
        later.day_number() - self.day_number()
    }

    /// The number of days since 0000-03-01 of the proleptic Gregorian
    /// calendar. Counting the year from March puts the leap day at its end.
    #[allow(clippy::arithmetic_side_effects, reason = "years 1 to 9999: every term stays below 4 million")]
    fn day_number(self) -> i64 {
        let (month, day) = (i64::from(self.month), i64::from(self.day));
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let month_of_year = (month + 9) % 12;
        let day_of_year = (153 * month_of_year + 2) / 5 + day - 1;
        365 * year + year / 4 - year / 100 + year / 400 + day_of_year
    }

    /// The inverse of [`Self::day_number`] (civil from days).
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "`day_of_era` is below 146 097 (rem_euclid), so every term is small; the era is checked"
    )]
    fn from_day_number(number: i64) -> Option<Self> {
        let (era, day_of_era) = (number.div_euclid(146_097), number.rem_euclid(146_097));
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_of_year = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_of_year + 2) / 5 + 1;
        let month = if month_of_year < 10 { month_of_year + 3 } else { month_of_year - 9 };
        let year = era.checked_mul(400)?.checked_add(year_of_era + i64::from(month <= 2))?;
        Self::new(u16::try_from(year).ok()?, u8::try_from(month).ok()?, u8::try_from(day).ok()?).ok()
    }
}

/// The number of days of `month` in `year`; 0 for a month that does not
/// exist.
fn days_in_month(year: u16, month: u8) -> u8 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// Splits `text` at `separator` into fields of exactly the given numbers
/// of ASCII digits.
fn fields<const N: usize>(text: &str, separator: u8, widths: [usize; N]) -> Option<[u32; N]> {
    let mut values = [0u32; N];
    let mut parts = text.split(char::from(separator));
    for (value, width) in values.iter_mut().zip(widths) {
        let part = parts.next()?;
        if part.len() != width || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(values)
}

fn narrow<T: TryFrom<u32>>(value: u32) -> Result<T, InvalidValue> {
    T::try_from(value).map_err(|_| InvalidValue::new("date", InvalidReason::OutOfRange))
}

impl fmt::Display for Date {
    /// The ISO form: `2026-12-06`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl FromStr for Date {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

/// A time of day without a time zone: hours 0 to 23, minutes and seconds
/// 0 to 59.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Time {
    hour: u8,
    minute: u8,
    second: u8,
}

impl Time {
    /// 00:00:00.
    pub const MIDNIGHT: Self = Self { hour: 0, minute: 0, second: 0 };
    /// 23:59:59, the last second of a day.
    pub const END_OF_DAY: Self = Self { hour: 23, minute: 59, second: 59 };

    /// Validates a time of day.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(hour: u8, minute: u8, second: u8) -> Result<Self, InvalidValue> {
        if hour > 23 || minute > 59 || second > 59 {
            return Err(InvalidValue::new("time", InvalidReason::OutOfRange));
        }
        Ok(Self { hour, minute, second })
    }

    /// Reads the ISO form `HH:MM:SS` (for example `07:05:09`), nothing else.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        let malformed = InvalidValue::new("time", InvalidReason::Malformed);
        let [hour, minute, second] = fields(text, b':', [2, 2, 2]).ok_or(malformed)?;
        Self::new(narrow(hour)?, narrow(minute)?, narrow(second)?)
    }

    /// The hour, 0 to 23.
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// The minute, 0 to 59.
    pub fn minute(self) -> u8 {
        self.minute
    }

    /// The second, 0 to 59.
    pub fn second(self) -> u8 {
        self.second
    }
}

impl fmt::Display for Time {
    /// The ISO form: `07:05:09`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
}

impl FromStr for Time {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

/// A date and a time of day, without a time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp {
    date: Date,
    time: Time,
}

impl Timestamp {
    /// 1970-01-01 00:00:00, what a clock that cannot tell the time reports.
    pub const EPOCH: Self = Self { date: Date { year: 1970, month: 1, day: 1 }, time: Time::MIDNIGHT };

    /// Combines a date and a time.
    pub const fn new(date: Date, time: Time) -> Self {
        Self { date, time }
    }

    /// Reads the ISO form `YYYY-MM-DDTHH:MM:SS`, nothing else.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        let (date, time) = text.split_once('T').ok_or(InvalidValue::new("timestamp", InvalidReason::Malformed))?;
        Ok(Self::new(Date::parse(date)?, Time::parse(time)?))
    }

    /// The date.
    pub fn date(self) -> Date {
        self.date
    }

    /// The time of day.
    pub fn time(self) -> Time {
        self.time
    }
}

impl fmt::Display for Timestamp {
    /// The ISO form: `2026-12-06T07:05:09`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}T{}", self.date, self.time)
    }
}

impl FromStr for Timestamp {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: u16, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    #[test]
    fn dates_are_days_of_the_gregorian_calendar() {
        assert!(Date::new(2024, 2, 29).is_ok() && Date::new(2000, 2, 29).is_ok());
        for (year, month, day) in
            [(2023, 2, 29), (1900, 2, 29), (2026, 13, 1), (2026, 4, 31), (0, 1, 1), (10_000, 1, 1)]
        {
            assert_eq!(Date::new(year, month, day).unwrap_err().reason(), InvalidReason::OutOfRange);
        }
        assert!(date(2026, 11, 18) < date(2026, 12, 1));
    }

    #[test]
    fn only_the_iso_forms_are_read() {
        assert_eq!(Date::parse("2026-12-06"), Ok(date(2026, 12, 6)));
        assert_eq!("0001-01-01".parse::<Date>().unwrap().to_string(), "0001-01-01");
        for malformed in ["20261206", "2026-12-6", "26-12-06", "2026-12-06 ", "2026/12/06", "+026-12-06", ""] {
            assert_eq!(Date::parse(malformed).unwrap_err().reason(), InvalidReason::Malformed, "{malformed}");
        }
        assert_eq!(Date::parse("2026-02-30").unwrap_err().reason(), InvalidReason::OutOfRange);
        assert_eq!(Time::parse("07:05:09").unwrap().to_string(), "07:05:09");
        assert_eq!(Time::parse("24:00:00").unwrap_err().reason(), InvalidReason::OutOfRange);
        assert_eq!(Time::parse("7:05:09").unwrap_err().reason(), InvalidReason::Malformed);
        let stamp = Timestamp::parse("2026-12-06T23:59:59").unwrap();
        assert_eq!((stamp.date(), stamp.time()), (date(2026, 12, 6), Time::END_OF_DAY));
        assert_eq!(stamp.to_string(), "2026-12-06T23:59:59");
        assert_eq!(Timestamp::EPOCH.to_string(), "1970-01-01T00:00:00");
        assert!(Timestamp::parse("2026-12-06 23:59:59").is_err());
    }

    #[test]
    fn days_are_counted_across_months_years_and_leap_days() {
        assert_eq!(date(2026, 3, 1).checked_add_days(-1), Some(date(2026, 2, 28)));
        assert_eq!(date(2024, 2, 28).checked_add_days(2), Some(date(2024, 3, 1)));
        assert_eq!(date(2026, 12, 31).checked_add_days(1), Some(date(2027, 1, 1)));
        assert_eq!(date(2026, 12, 6).checked_add_days(-540), Some(date(2025, 6, 14)));
        assert_eq!(date(1, 1, 1).checked_add_days(-1), None);
        assert_eq!(date(9999, 12, 31).checked_add_days(1), None);
        assert_eq!(date(2026, 1, 1).checked_add_days(i64::MAX), None);
        assert_eq!(date(1970, 1, 1).days_until(date(2000, 1, 1)), 10_957);
        assert_eq!(date(1980, 1, 1).days_until(date(2080, 1, 1)), 36_525);
        assert_eq!(date(1970, 1, 2).days_until(date(1970, 1, 1)), -1);
    }

    #[test]
    fn weekdays_are_those_of_the_calendar() {
        assert_eq!(date(2026, 12, 6).weekday(), Weekday::Sunday);
        assert_eq!(date(1970, 1, 1).weekday(), Weekday::Thursday);
        assert_eq!(date(2000, 2, 29).weekday(), Weekday::Tuesday);
        assert_eq!(date(1, 1, 1).weekday(), Weekday::Monday);
        assert!(date(2026, 12, 5).weekday().is_weekend() && !date(2026, 12, 7).weekday().is_weekend());
    }
}
