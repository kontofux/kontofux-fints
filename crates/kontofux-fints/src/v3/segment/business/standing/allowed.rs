//! The schedules a bank allows for standing orders, as its parameters list
//! them: "Turnus in Monaten", "Turnus in Wochen", "Ausführungstage pro
//! Monat" and "Ausführungstage pro Woche" [Messages D].
//!
//! Each element is a chain of fixed-width numbers in ascending order
//! [Messages C.10.2.3.1, HICDES "Beschreibung"], for example `0102030612`
//! (every 1, 2, 3, 6 and 12 months), or zero for "all" (`00`; `0`, "täglich",
//! for the weekdays).

use std::marker::PhantomData;
use std::ops::RangeInclusive;

use crate::types::{InvalidReason, InvalidValue};
use crate::v3::segment::element::{Element, ElementError, Format, ascii, owned_text};
use crate::v3::segment::field::Violation;
use crate::v3::wire::RawValue;

/// What one schedule list holds: the width of its values, the length of the
/// element and the values the specification allows besides zero ("all").
pub trait ScheduleKind {
    /// The name of the value, for errors.
    const WHAT: &'static str;
    /// Digits per value.
    const WIDTH: usize;
    /// The maximum length of the element in digits (`dig ..N`).
    const MAX_LEN: usize;
    /// The values allowed in a list.
    const VALUES: &'static [RangeInclusive<u8>];
}

/// Turnus in Monaten (`dig ..24`) [Messages D]: `00` (all) or 01 (monthly)
/// to 12 (yearly).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MonthlyRhythm;

impl ScheduleKind for MonthlyRhythm {
    const WHAT: &'static str = "monthly rhythms";
    const WIDTH: usize = 2;
    const MAX_LEN: usize = 24;
    const VALUES: &'static [RangeInclusive<u8>] = &[1..=12];
}

/// Turnus in Wochen (`dig ..104`) [Messages D]: `00` (all) or 01 to 52.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WeeklyRhythm;

impl ScheduleKind for WeeklyRhythm {
    const WHAT: &'static str = "weekly rhythms";
    const WIDTH: usize = 2;
    const MAX_LEN: usize = 104;
    const VALUES: &'static [RangeInclusive<u8>] = &[1..=52];
}

/// Ausführungstage pro Monat (`dig ..64`) [Messages D]: `00` (all), 01 to
/// 30, 97 (Ultimo-2), 98 (Ultimo-1) and 99 (Ultimo); the 31st is coded as
/// Ultimo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MonthDay;

impl ScheduleKind for MonthDay {
    const WHAT: &'static str = "days of the month";
    const WIDTH: usize = 2;
    const MAX_LEN: usize = 64;
    const VALUES: &'static [RangeInclusive<u8>] = &[1..=30, 97..=99];
}

/// Ausführungstage pro Woche (`dig ..7`) [Messages D]: `0` (daily) or 1
/// (Monday) to 7 (Sunday).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Weekday;

impl ScheduleKind for Weekday {
    const WHAT: &'static str = "weekdays";
    const WIDTH: usize = 1;
    const MAX_LEN: usize = 7;
    const VALUES: &'static [RangeInclusive<u8>] = &[1..=7];
}

/// The values a bank allows for one schedule element: all of them, or the
/// listed ones in ascending order.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScheduleList<K> {
    /// Empty for "all".
    values: Vec<u8>,
    kind: PhantomData<K>,
}

/// Turnus in Monaten.
pub type MonthlyRhythms = ScheduleList<MonthlyRhythm>;
/// Turnus in Wochen.
pub type WeeklyRhythms = ScheduleList<WeeklyRhythm>;
/// Ausführungstage pro Monat.
pub type MonthDays = ScheduleList<MonthDay>;
/// Ausführungstage pro Woche.
pub type Weekdays = ScheduleList<Weekday>;

impl<K: ScheduleKind> ScheduleList<K> {
    /// Every value (wire form zero: `00`, or `0` for weekdays).
    pub fn all() -> Self {
        Self { values: Vec::new(), kind: PhantomData }
    }

    /// Only `values`.
    ///
    /// # Errors
    ///
    /// `values` is empty, longer than the element allows, not strictly
    /// ascending, or holds a value outside [`ScheduleKind::VALUES`].
    pub fn only(values: &[u8]) -> Result<Self, InvalidValue> {
        if values.is_empty() {
            return Err(InvalidValue::new(K::WHAT, InvalidReason::Empty));
        }
        if K::MAX_LEN.checked_div(K::WIDTH).is_none_or(|max| values.len() > max) {
            return Err(InvalidValue::new(K::WHAT, InvalidReason::TooLong { max: K::MAX_LEN }));
        }
        let allowed = values.iter().all(|value| K::VALUES.iter().any(|range| range.contains(value)));
        let ascending = values.windows(2).all(|pair| matches!(pair, [lower, higher] if lower < higher));
        if !(allowed && ascending) {
            return Err(InvalidValue::new(K::WHAT, InvalidReason::OutOfRange));
        }
        Ok(Self { values: values.to_vec(), kind: PhantomData })
    }

    /// The listed values in ascending order; `None` for all.
    pub fn values(&self) -> Option<&[u8]> {
        if self.values.is_empty() { None } else { Some(&self.values) }
    }
}

impl<K: ScheduleKind> Element for ScheduleList<K> {
    /// `dig ..N`: the values with a fixed width each, in ascending order, or
    /// one value zero for all of them.
    const FORMAT: Format = Format::Digits;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let text = ascii(value)?;
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ElementError::InvalidCharacter);
        }
        if text.len() > K::MAX_LEN {
            return Err(ElementError::TooLong { max: K::MAX_LEN });
        }
        if text.len().checked_rem(K::WIDTH) != Some(0) {
            return Err(ElementError::InvalidCharacter);
        }
        if text.bytes().all(|byte| byte == b'0') && text.len() == K::WIDTH {
            return Ok(Self::all());
        }
        let values = text
            .as_bytes()
            .chunks(K::WIDTH)
            .map(|chunk| {
                chunk.iter().try_fold(0u8, |value, digit| value.checked_mul(10)?.checked_add(digit_value(*digit)?))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(ElementError::InvalidCharacter)?;
        Self::only(&values).map_err(|_| ElementError::OutOfRange)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        let text = match self.values() {
            None => "0".repeat(K::WIDTH),
            Some(values) => values.iter().map(|value| format!("{value:0width$}", width = K::WIDTH)).collect(),
        };
        owned_text(&text)
    }
}

/// [Messages D] "Ausführungstage pro Woche": M if "Turnus in Wochen" is set,
/// N otherwise.
pub(super) fn weekdays_with_weekly_rhythms(weekly_rhythms: bool, weekdays: bool) -> Result<(), Violation> {
    match (weekly_rhythms, weekdays) {
        (true, false) => Err(Violation::missing("weekdays")),
        (false, true) => Err(Violation::not_allowed("weekdays")),
        _ => Ok(()),
    }
}

/// The value of an ASCII digit.
fn digit_value(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(10).and_then(|digit| u8::try_from(digit).ok())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_values_of_each_list() {
        assert_eq!(MonthlyRhythms::only(&[1, 2, 3, 6, 12]).unwrap().values(), Some(&[1, 2, 3, 6, 12][..]));
        assert!(MonthDays::only(&[1, 10, 15, 20, 25, 98, 99]).is_ok());
        assert!(WeeklyRhythms::only(&[1, 52]).is_ok());
        assert!(Weekdays::only(&[1, 2, 3, 4, 5, 6, 7]).is_ok());
        assert_eq!(Weekdays::all().values(), None);
    }

    #[test]
    fn refuses_values_outside_the_list_or_out_of_order() {
        let reason = |result: Result<MonthDays, InvalidValue>| result.unwrap_err().reason();
        assert_eq!(reason(MonthDays::only(&[])), InvalidReason::Empty);
        assert_eq!(reason(MonthDays::only(&[31])), InvalidReason::OutOfRange);
        assert_eq!(reason(MonthDays::only(&[0])), InvalidReason::OutOfRange);
        assert_eq!(reason(MonthDays::only(&[10, 5])), InvalidReason::OutOfRange);
        assert_eq!(reason(MonthDays::only(&[5, 5])), InvalidReason::OutOfRange);
        assert!(MonthlyRhythms::only(&[13]).is_err());
        assert!(WeeklyRhythms::only(&[53]).is_err());
        assert!(Weekdays::only(&[8]).is_err());
    }

    #[test]
    fn refuses_more_values_than_the_element_holds() {
        // 30 days and three Ultimo codes are 66 digits; the element has 64.
        let every_day: Vec<u8> = (1..=30).chain(97..=99).collect();
        assert_eq!(MonthDays::only(&every_day).unwrap_err().reason(), InvalidReason::TooLong { max: 64 });
    }

    fn text(bytes: &[u8]) -> RawValue<'_> {
        RawValue::Text(bytes.into())
    }

    #[test]
    fn reads_and_writes_fixed_width_chains() {
        let months = MonthlyRhythms::decode(&text(b"0102030612")).unwrap();
        assert_eq!(months.values(), Some(&[1, 2, 3, 6, 12][..]));
        assert_eq!(months.encode().unwrap().as_bytes(), b"0102030612");
        assert_eq!(Weekdays::decode(&text(b"0")), Ok(Weekdays::all()));
        assert_eq!(MonthlyRhythms::all().encode().unwrap().as_bytes(), b"00");
        assert_eq!(MonthlyRhythms::decode(&text(b"010")), Err(ElementError::InvalidCharacter));
        assert_eq!(MonthlyRhythms::decode(&text(b"0201")), Err(ElementError::OutOfRange));
    }
}
