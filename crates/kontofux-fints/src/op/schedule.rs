//! When a standing order is executed ("Dauerauftragdetails")
//! [Messages D, "Dauerauftragdetails", "Ausführungstag", "Turnus"].

use crate::types::{InvalidReason, InvalidValue, VirtualDate};

/// The unit of a standing order's rhythm ("Zeiteinheit").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScheduleUnit {
    /// Every n months (`M`).
    Monthly,
    /// Every n weeks (`W`).
    Weekly,
}

/// When a standing order is executed: from a first date, every n months or
/// weeks on a fixed day, optionally up to a last date.
///
/// First and last date are virtual dates (`vdat`), so a bank can list an
/// order "first executed on 31 April" [Formals B.4.1]. The bank's parameter
/// data restrict the days and rhythms it allows; the engine checks a
/// schedule against them before sending.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StandingOrderSchedule {
    first: VirtualDate,
    unit: ScheduleUnit,
    every: u8,
    day: u8,
    last: Option<VirtualDate>,
}

/// The day codes for "the last day of the month" and the two days before
/// it ("Ultimo", "Ultimo-1", "Ultimo-2"); the 31st is coded as Ultimo.
const ULTIMO: [u8; 3] = [97, 98, 99];

impl StandingOrderSchedule {
    /// The code for the last day of the month ("Ultimo"), for
    /// [`Self::monthly`].
    pub const ULTIMO: u8 = 99;

    /// Every `every` months (1 to 12: at most a year [Messages D, "Turnus"])
    /// from `first` (a `Date` or a [`VirtualDate`]) on day `day` of the
    /// month: 1 to 30,
    /// or 97, 98 or 99 for two days before the last day, the day before it
    /// and the last day ("Ultimo-2", "Ultimo-1", "Ultimo").
    ///
    /// # Errors
    ///
    /// `every` or `day` out of range.
    pub fn monthly(first: impl Into<VirtualDate>, every: u8, day: u8) -> Result<Self, InvalidValue> {
        if !((1..=30).contains(&day) || ULTIMO.contains(&day)) {
            return Err(InvalidValue::new("day of the month", InvalidReason::OutOfRange));
        }
        Self::new(first.into(), ScheduleUnit::Monthly, every, day)
    }

    /// Every `every` weeks (1 to 52: at most a year [Messages D, "Turnus"])
    /// from `first` on `weekday`: 1 (Monday) to 7 (Sunday).
    ///
    /// # Errors
    ///
    /// `every` or `weekday` out of range.
    pub fn weekly(first: impl Into<VirtualDate>, every: u8, weekday: u8) -> Result<Self, InvalidValue> {
        if !(1..=7).contains(&weekday) {
            return Err(InvalidValue::new("weekday", InvalidReason::OutOfRange));
        }
        Self::new(first.into(), ScheduleUnit::Weekly, every, weekday)
    }

    fn new(first: VirtualDate, unit: ScheduleUnit, every: u8, day: u8) -> Result<Self, InvalidValue> {
        let most = match unit {
            ScheduleUnit::Monthly => 12,
            ScheduleUnit::Weekly => 52,
        };
        if !(1..=most).contains(&every) {
            return Err(InvalidValue::new("rhythm", InvalidReason::OutOfRange));
        }
        Ok(Self { first, unit, every, day, last: None })
    }

    /// Ends the standing order after `last` ("Letztmals ausführen am"; a
    /// `Date` or a [`VirtualDate`]).
    #[must_use]
    pub fn until(mut self, last: impl Into<VirtualDate>) -> Self {
        self.last = Some(last.into());
        self
    }

    /// The first execution ("Erstmals ausführen am").
    pub fn first(&self) -> VirtualDate {
        self.first
    }

    /// Months or weeks.
    pub fn unit(&self) -> ScheduleUnit {
        self.unit
    }

    /// Every how many months or weeks ("Turnus").
    pub fn every(&self) -> u8 {
        self.every
    }

    /// The day of the month (with the Ultimo codes) or of the week
    /// ("Ausführungstag").
    pub fn day(&self) -> u8 {
        self.day
    }

    /// The last execution, if the order ends.
    pub fn last(&self) -> Option<VirtualDate> {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Date;

    fn first() -> Date {
        Date::new(2026, 2, 1).unwrap()
    }

    #[test]
    fn accepts_the_days_the_standard_allows() {
        for day in [1, 15, 30, 97, 98, StandingOrderSchedule::ULTIMO] {
            assert!(StandingOrderSchedule::monthly(first(), 1, day).is_ok(), "{day}");
        }
        for day in 1..=7 {
            assert!(StandingOrderSchedule::weekly(first(), 2, day).is_ok(), "{day}");
        }
    }

    #[test]
    fn refuses_days_and_rhythms_out_of_range() {
        for (every, day) in [(1, 0), (1, 31), (1, 96), (0, 1), (100, 1)] {
            let error = StandingOrderSchedule::monthly(first(), every, day).unwrap_err();
            assert_eq!(error.reason(), InvalidReason::OutOfRange, "{every} {day}");
        }
        assert!(StandingOrderSchedule::weekly(first(), 1, 8).is_err());
        assert!(StandingOrderSchedule::weekly(first(), 1, 0).is_err());
    }

    #[test]
    fn the_rhythm_is_at_most_a_year_in_either_unit() {
        // [Messages D, "Turnus"]: unit M 1 to 12, unit W 1 to 52.
        assert!(StandingOrderSchedule::monthly(first(), 12, 1).is_ok());
        assert!(StandingOrderSchedule::monthly(first(), 13, 1).is_err());
        assert!(StandingOrderSchedule::weekly(first(), 52, 1).is_ok());
        assert!(StandingOrderSchedule::weekly(first(), 53, 1).is_err());
        assert!(StandingOrderSchedule::weekly(first(), 0, 1).is_err());
    }

    #[test]
    fn first_and_last_execution_may_be_virtual_dates() {
        let april_31 = VirtualDate::new(2026, 4, 31).unwrap();
        let schedule = StandingOrderSchedule::monthly(april_31, 1, StandingOrderSchedule::ULTIMO)
            .unwrap()
            .until(VirtualDate::new(2026, 9, 31).unwrap());
        assert_eq!(schedule.first(), april_31);
        assert_eq!(schedule.last().map(VirtualDate::day), Some(31));
    }
}
