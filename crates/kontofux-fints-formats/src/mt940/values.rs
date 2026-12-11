//! The value formats of MT fields: dates, amounts, debit/credit marks and
//! balances ([DK 8.1] "Formats", [DK 8.2.2]).

use crate::model::{BalanceKind, DateTime};
use crate::swift::values::digits;
pub(super) use crate::swift::values::{amount_or_integer, money};
use crate::types::{Amount, Date, Time, Timestamp};

/// The calendar year of a two-digit year: "If YY > 79 then YYMMDD =
/// 19YYMMDD else YYMMDD = 20YYMMDD" ([DK 8.1] rule 10).
#[allow(clippy::arithmetic_side_effects, reason = "a two-digit year: at most 2079")]
pub(super) fn century(year: u16) -> u16 {
    if year > 79 { 1900 + year } else { 2000 + year }
}

/// Two digits as a number.
fn two(text: &str) -> Option<u8> {
    u8::try_from(digits(text, 2)?).ok()
}

/// A date as written: the day, and whether the day was beyond the end of
/// its month and taken as its last day.
pub(super) type Day = (Date, bool);

/// The day `year`-`month`-`day`. A day beyond the end of a month that has
/// it in other months (29 to 31) is that month's last day, flagged: German
/// banks count interest in months of 30 days and write value dates such as
/// 30 February (AqBanking reads them so, naming Hamburger Sparkasse).
fn day(year: u16, month: u8, day: u8) -> Option<Day> {
    if let Ok(date) = Date::new(year, month, day) {
        return Some((date, false));
    }
    if !(29..=31).contains(&day) {
        return None;
    }
    (28..day).rev().find_map(|last| Date::new(year, month, last).ok()).map(|date| (date, true))
}

/// A date `YYMMDD`; `None` if it is not six digits or no day of a month.
pub(super) fn date(digits: &str) -> Option<Day> {
    let year = century(u16::from(two(digits.get(..2)?)?));
    day(year, two(digits.get(2..4)?)?, two(digits.get(4..)?)?)
}

/// A date and time `YYMMDDhhmm` with the offset from UTC `+hhmm` or
/// `-hhmm`, which older reports lack (`:13D:`, [DK 8.3.2]). A letter before
/// it, as in the example of [DK 8.3.3], is skipped.
pub(super) fn date_time(text: &str) -> Option<DateTime> {
    let text = text.strip_prefix(|character: char| character.is_ascii_alphabetic()).unwrap_or(text);
    let (date, _) = date(text.get(..6)?).filter(|(_, clamped)| !clamped)?;
    let time = Time::new(two(text.get(6..8)?)?, two(text.get(8..10)?)?, 0).ok()?;
    let offset = text.get(10..)?;
    let utc_offset = if offset.is_empty() {
        None
    } else {
        let digits = offset.strip_prefix(['+', '-'])?;
        let (hours, minutes) = (two(digits.get(..2)?)?, two(digits.get(2..)?)?);
        if hours > 14 || minutes > 59 {
            return None;
        }
        let minutes = i16::from(hours).checked_mul(60)?.checked_add(i16::from(minutes))?;
        Some(if offset.starts_with('-') { minutes.checked_neg()? } else { minutes })
    };
    Some(DateTime { local: Timestamp::new(date, time), utc_offset })
}

/// The entry date `MMDD` of field `:61:`, which has no year, completed
/// with the year that puts it closest to `value`: booked on 31 December
/// with value 2 January is the old year, booked on 2 January with value 31
/// December the new one. `None` if it is not four digits or no day of a
/// month in the years around `value`.
pub(super) fn entry_date(digits: &str, value: Date) -> Option<Day> {
    let (month, day_of_month) = (two(digits.get(..2)?)?, two(digits.get(2..)?)?);
    let year = value.year();
    [year.checked_sub(1), Some(year), year.checked_add(1)]
        .into_iter()
        .flatten()
        .filter_map(|year| day(year, month, day_of_month))
        .min_by_key(|(date, _)| value.days_until(*date).abs())
}

/// Splits `text` after its leading amount characters (digits and commas).
pub(super) fn split_amount(text: &str) -> (&str, &str) {
    let end = text.find(|character: char| !character.is_ascii_digit() && character != ',').unwrap_or(text.len());
    text.split_at(end)
}

/// Whether a debit/credit mark of a balance is a debit: `C` or `D`.
fn debit(mark: &str) -> Option<bool> {
    match mark {
        "C" => Some(false),
        "D" => Some(true),
        _ => None,
    }
}

/// The value of a balance field (`:60a:`, `:62a:`, `:64:`, `:65:`): mark,
/// date `YYMMDD` (`000000` for the first statement), currency and amount
/// ([DK 8.2.2]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BalanceValue {
    pub kind: BalanceKind,
    pub amount: Amount,
    /// The date as written; `Some(None)` for `000000`, `None` if it is no
    /// day.
    pub date: Option<Option<Day>>,
}

/// The kind of balance a tag carries; `None` for other tags.
pub(super) fn balance_kind(tag: &str) -> Option<BalanceKind> {
    match tag {
        ":60F:" => Some(BalanceKind::Opening),
        ":60M:" => Some(BalanceKind::InterimOpening),
        ":62M:" => Some(BalanceKind::InterimClosing),
        ":62F:" => Some(BalanceKind::Closing),
        ":64:" => Some(BalanceKind::Available),
        ":65:" => Some(BalanceKind::ForwardAvailable),
        _ => None,
    }
}

/// Reads the value of a balance field; `None` if mark, currency or amount
/// cannot be read.
pub(super) fn balance(kind: BalanceKind, text: &str) -> Option<BalanceValue> {
    let text = text.trim_end();
    let debit = debit(text.get(..1)?)?;
    let digits = text.get(1..7)?;
    let date = if digits == "000000" { Some(None) } else { date(digits).map(Some) };
    let Amount { value, currency } = money(text.get(7..)?)?;
    let value = if debit { value.negated() } else { value };
    Some(BalanceValue { kind, amount: Amount { value, currency }, date })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Decimal;

    fn day(year: u16, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    #[test]
    fn two_digit_years_lie_between_1980_and_2079() {
        assert_eq!((century(80), century(99), century(0), century(79)), (1980, 1999, 2000, 2079));
        assert_eq!(date("261118"), Some((day(2026, 11, 18), false)));
        assert_eq!(date("800101"), Some((day(1980, 1, 1), false)));
        for invalid in ["261132", "261301", "261100", "26111", "2611180", "26-118", "", "２６１１"] {
            assert_eq!(date(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn a_creation_time_has_an_offset_from_utc() {
        let read = |text: &str| date_time(text).map(|at| (at.local().to_string(), at.utc_offset_minutes()));
        let local = "2026-11-18T11:45:00".to_owned();
        assert_eq!(read("2611181145+0100"), Some((local.clone(), Some(60))));
        assert_eq!(read("C2611181145-0330"), Some((local.clone(), Some(-210))));
        assert_eq!(read("2611181145"), Some((local, None)));
        for invalid in ["2611181145+01", "2611181145+010", "2611182545+0100", "2611321145+0100", "261118", "X", ""] {
            assert_eq!(read(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn a_day_beyond_the_end_of_its_month_is_its_last_day_and_flagged() {
        // Interest is counted in months of 30 days.
        assert_eq!(date("260230"), Some((day(2026, 2, 28), true)));
        assert_eq!(date("280230"), Some((day(2028, 2, 29), true)));
        assert_eq!(date("260229"), Some((day(2026, 2, 28), true)));
        assert_eq!(date("261131"), Some((day(2026, 11, 30), true)));
        assert_eq!(date("260228"), Some((day(2026, 2, 28), false)));
    }

    #[test]
    fn an_entry_date_takes_the_year_closest_to_the_value_date() {
        let exact = |date: Date| Some((date, false));
        assert_eq!(entry_date("1231", day(2027, 1, 2)), exact(day(2026, 12, 31)));
        assert_eq!(entry_date("0102", day(2026, 12, 31)), exact(day(2027, 1, 2)));
        assert_eq!(entry_date("1118", day(2026, 11, 18)), exact(day(2026, 11, 18)));
        assert_eq!(entry_date("0630", day(2026, 1, 1)), exact(day(2026, 6, 30)));
        // 29 February exists only in a leap year near the value date; in
        // the others it is the 28th, flagged.
        assert_eq!(entry_date("0229", day(2028, 3, 1)), exact(day(2028, 2, 29)));
        assert_eq!(entry_date("0229", day(2026, 3, 1)), Some((day(2026, 2, 28), true)));
        assert_eq!(entry_date("1301", day(2026, 3, 1)), None);
        assert_eq!(entry_date("12", day(2026, 3, 1)), None);
    }

    #[test]
    fn an_amount_ends_where_its_digits_and_comma_end() {
        assert_eq!(split_amount("20,50NDDT"), ("20,50", "NDDT"));
        assert_eq!(split_amount("1,"), ("1,", ""));
    }

    #[test]
    fn balances_have_a_sign_a_date_and_a_currency() {
        let opening = balance(BalanceKind::Opening, "D261117EUR12,50").unwrap();
        assert_eq!(opening.amount.value, Decimal::new(-1_250, 2).unwrap());
        assert_eq!(opening.date, Some(Some((day(2026, 11, 17), false))));
        assert_eq!(balance(BalanceKind::Opening, "C000000EUR0,").unwrap().date, Some(None));
        assert_eq!(balance(BalanceKind::Closing, "C261132EUR1,00").unwrap().date, None);
        for invalid in ["X261117EUR1,00", "C261117EU1,00", "C261117EUR12,34,56", "C26", ""] {
            assert_eq!(balance(BalanceKind::Closing, invalid), None, "{invalid}");
        }
    }
}
