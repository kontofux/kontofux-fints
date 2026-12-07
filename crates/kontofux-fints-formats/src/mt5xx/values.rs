//! The values of the securities messages: dates and times (`:98a:`,
//! `:69a:`), signed numbers, quantities (`:93a:`, `:36B:`), amounts
//! (`:19A:`), prices (`:90a:`), exchange rates (`:92B:`) and day counts
//! (`:99A:`) [Datenformate C.1 to C.5].

use crate::securities::{ExchangeRate, PriceValue, Quantity, QuantityKind, TimeOfDay, Timestamp};
use crate::swift::values::{amount, digits, money};
use crate::types::{Amount, Currency, Date, Decimal};

/// A date `JJJJMMTT`; `None` if it is not eight digits or not a day.
pub(crate) fn date(text: &str) -> Option<Date> {
    let year = u16::try_from(digits(text.get(..4)?, 4)?).ok()?;
    let month = u8::try_from(digits(text.get(4..6)?, 2)?).ok()?;
    let day = u8::try_from(digits(text.get(6..)?, 2)?).ok()?;
    Date::new(year, month, day).ok()
}

/// A time `hhmmss`.
fn time(text: &str) -> Option<TimeOfDay> {
    let part = |range| u8::try_from(digits(text.get(range)?, 2)?).ok();
    if text.len() != 6 {
        return None;
    }
    TimeOfDay::new(part(0..2)?, part(2..4)?, part(4..6)?)
}

/// A date `JJJJMMTT` (option A) or a date with a time `JJJJMMTThhmmss`
/// (option C, and the halves of `:69B:`).
pub(crate) fn timestamp(text: &str) -> Option<Timestamp> {
    match text.len() {
        8 => Some(Timestamp::new(date(text)?, None)),
        14 => Some(Timestamp::new(date(text.get(..8)?)?, Some(time(text.get(8..)?)?))),
        _ => None,
    }
}

/// A number that may start with the sign `N` ("nur wenn … negativ"):
/// whether it does, and the rest.
fn sign(text: &str) -> (bool, &str) {
    match text.strip_prefix('N') {
        Some(rest) => (true, rest),
        None => (false, text),
    }
}

/// `value` negated where `negative`; `None` on overflow.
fn signed(value: Decimal, negative: bool) -> Option<Decimal> {
    Some(if negative { value.negated() } else { value })
}

/// A number in the format `d` with the optional sign `N`.
pub(crate) fn signed_amount(text: &str) -> Option<Decimal> {
    let (negative, rest) = sign(text);
    signed(amount(rest)?, negative)
}

/// What is wrong with a quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuantityProblem {
    /// Neither `UNIT` nor `FAMT`.
    Kind,
    /// Not a number.
    Amount,
}

/// The kind of a quantity: `UNIT` or `FAMT`.
pub(crate) fn quantity_kind(code: &str) -> Option<QuantityKind> {
    match code {
        "UNIT" => Some(QuantityKind::Units),
        "FAMT" => Some(QuantityKind::FaceAmount),
        _ => None,
    }
}

/// A quantity `UNIT/100,` or `FAMT/N2500,` (`:93B:`, `:36B:`).
pub(crate) fn quantity(text: &str) -> Result<Quantity, QuantityProblem> {
    let (kind, number) = text.split_once('/').ok_or(QuantityProblem::Amount)?;
    let kind = quantity_kind(kind).ok_or(QuantityProblem::Kind)?;
    let value = signed_amount(number).ok_or(QuantityProblem::Amount)?;
    Ok(Quantity::new(kind, value))
}

/// An amount with the optional sign `N` before its currency:
/// `NEUR5270,` (`:19A:`).
pub(crate) fn signed_money(text: &str) -> Option<Amount> {
    let (negative, rest) = sign(text);
    let money = money(rest)?;
    Some(Amount { value: signed(money.value, negative)?, currency: money.currency })
}

/// A number of days `n3` with the optional sign `N` (`:99A::DAAC//`).
pub(crate) fn days(text: &str) -> Option<i32> {
    let (negative, rest) = sign(text);
    let days = i32::try_from(digits(rest, rest.len().clamp(1, 3))?).ok()?;
    if negative { days.checked_neg() } else { Some(days) }
}

/// What a price says and whether it deviates from its option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PriceRead {
    /// The price.
    pub value: PriceValue,
    /// Option B with the percent code `PRCT`: read as a percentage.
    pub percent_in_option_b: bool,
}

/// A price after its qualifier: option A `PRCT/105,` (percent), option B
/// `ACTU/EUR52,7` (an amount) [Datenformate C.4]. Option B with `PRCT`, as
/// the example of [Datenformate C.5] writes it, is a percentage and marked.
pub(crate) fn price(option: char, text: &str) -> Option<PriceRead> {
    let (code, number) = text.split_once('/')?;
    let percent =
        |deviates| Some(PriceRead { value: PriceValue::Percent(amount(number)?), percent_in_option_b: deviates });
    match (option, code) {
        ('A', "PRCT") => percent(false),
        ('B', "PRCT") => percent(true),
        ('B', "ACTU") => Some(PriceRead { value: PriceValue::Amount(money(number)?), percent_in_option_b: false }),
        _ => None,
    }
}

/// An exchange rate `AUD/EUR/0,59949` (`:92B::EXCH//`).
pub(crate) fn exchange_rate(text: &str) -> Option<ExchangeRate> {
    let mut parts = text.splitn(3, '/');
    let from = Currency::new(parts.next()?).ok()?;
    let to = Currency::new(parts.next()?).ok()?;
    let rate = amount(parts.next()?)?;
    Some(ExchangeRate { from, to, rate })
}

/// A sum of quantities or amounts; `None` on overflow.
pub(crate) fn sum(values: impl IntoIterator<Item = Decimal>) -> Option<Decimal> {
    values.into_iter().try_fold(Decimal::ZERO, Decimal::checked_add)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn dates_have_eight_digits_and_times_six() {
        assert_eq!(date("19990529"), Date::new(1999, 5, 29).ok());
        for invalid in ["19990532", "1999052", "199905290", "1999-5-2", ""] {
            assert_eq!(date(invalid), None, "{invalid}");
        }
        let stamp = timestamp("19990530120538").unwrap();
        assert_eq!(stamp.time(), TimeOfDay::new(12, 5, 38));
        assert_eq!(timestamp("19990530").unwrap().time(), None);
        for invalid in ["19990530246000", "1999053012053", "19990530x20538"] {
            assert_eq!(timestamp(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn quantities_have_a_kind_a_sign_and_a_number() {
        assert_eq!(quantity("UNIT/100,"), Ok(Quantity::new(QuantityKind::Units, dec("100"))));
        assert_eq!(quantity("FAMT/N2500,5"), Ok(Quantity::new(QuantityKind::FaceAmount, dec("-2500.5"))));
        assert_eq!(quantity("PCS/1,"), Err(QuantityProblem::Kind));
        assert_eq!(quantity("UNIT/1OO,"), Err(QuantityProblem::Amount));
        assert_eq!(quantity("UNIT"), Err(QuantityProblem::Amount));
    }

    #[test]
    fn amounts_days_and_rates_carry_their_signs() {
        let money = signed_money("NEUR5270,").unwrap();
        assert_eq!((money.value, money.currency), (dec("-5270"), Currency::EUR));
        assert_eq!(signed_money("EUR2,71").unwrap().value, dec("2.71"));
        assert_eq!(signed_money("NEUR"), None);
        assert_eq!((days("004"), days("N090"), days("45"), days("x")), (Some(4), Some(-90), Some(45), None));
        assert_eq!(days("1234"), None);
        let rate = exchange_rate("AUD/EUR/0,59949").unwrap();
        assert_eq!((rate.from.as_str(), rate.to, rate.rate), ("AUD", Currency::EUR, dec("0.59949")));
        assert_eq!(exchange_rate("AUD/EUR"), None);
        assert_eq!(signed_amount("N6,25"), Some(dec("-6.25")));
    }

    #[test]
    fn a_price_is_a_percentage_or_an_amount() {
        assert_eq!(price('A', "PRCT/105,").unwrap().value, PriceValue::Percent(dec("105")));
        let amount = price('B', "ACTU/EUR52,7").unwrap();
        assert_eq!(amount.value, PriceValue::Amount(Amount { value: dec("52.7"), currency: Currency::EUR }));
        let deviating = price('B', "PRCT/105,").unwrap();
        assert!(deviating.percent_in_option_b);
        for (option, invalid) in [('A', "ACTU/EUR1,"), ('B', "ACTU/1,"), ('A', "PRCT/x"), ('C', "PRCT/1,")] {
            assert_eq!(price(option, invalid), None, "{option} {invalid}");
        }
    }
}
