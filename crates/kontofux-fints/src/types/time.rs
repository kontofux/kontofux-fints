//! Virtual dates (format `vdat`) [Formals B.4.1]. Dates and times are
//! the shared ones of `kontofux-fints-types`.

use std::fmt;

use super::{Date, InvalidReason, InvalidValue};

/// A virtual date (format `vdat`, `JJJJMMTT`): every month has 31 days, so
/// that a date like 31 April can name "the 31st, or the month's last day"
/// [Formals B.4.1, "Virtuelles Datum"]. Standing orders use it for their
/// first and last execution [Messages D, "Dauerauftragdetails"].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VirtualDate {
    year: u16,
    month: u8,
    day: u8,
}

impl VirtualDate {
    /// Validates year 1 to 9999, month 1 to 12 and day 1 to 31, whatever
    /// the month.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(year: u16, month: u8, day: u8) -> Result<Self, InvalidValue> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return Err(InvalidValue::new("virtual date", InvalidReason::OutOfRange));
        }
        Ok(Self { year, month, day })
    }

    /// The year, 1 to 9999.
    pub fn year(self) -> u16 {
        self.year
    }

    /// The month, 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day, 1 to 31.
    pub fn day(self) -> u8 {
        self.day
    }

    /// The calendar date, if the day exists in its month (`None` for
    /// 31 April). What a bank does on a day that does not exist is the
    /// bank's rule, not the protocol's.
    pub fn to_date(self) -> Option<Date> {
        Date::new(self.year, self.month, self.day).ok()
    }
}

impl From<Date> for VirtualDate {
    fn from(date: Date) -> Self {
        Self { year: date.year(), month: date.month(), day: date.day() }
    }
}

impl fmt::Display for VirtualDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_dates_have_31_days_in_every_month() {
        let april = VirtualDate::new(2026, 4, 31).unwrap();
        assert_eq!((april.year(), april.month(), april.day()), (2026, 4, 31));
        assert_eq!(april.to_date(), None, "31 April is no calendar date");
        assert_eq!(VirtualDate::new(2026, 2, 30).unwrap().to_string(), "2026-02-30");
        for (year, month, day) in [(2026, 4, 32), (2026, 13, 1), (2026, 1, 0), (0, 1, 1), (10_000, 1, 1)] {
            assert!(VirtualDate::new(year, month, day).is_err(), "{year}-{month}-{day}");
        }
        let date = Date::new(2026, 3, 15).unwrap();
        assert_eq!(VirtualDate::from(date).to_date(), Some(date));
    }
}
