//! The number format `d` of the SWIFT messages, read and written: digits,
//! a decimal comma that is always there, digits ([DK 8.1] "Formats";
//! [Datenformate C] "Formate": "Fließkommazahl. Der Vorkomma-Anteil muss
//! wenigstens ein Zeichen enthalten. Ein Dezimalkomma ist Pflicht und in der
//! maximalen Länge enthalten").

use crate::types::{Amount, Currency, Decimal};

/// The value of exactly `count` ASCII digits.
pub(crate) fn digits(text: &str, count: usize) -> Option<u32> {
    (text.len() == count && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

/// An amount in the format `d`: digits, one decimal comma, digits; the
/// integer part has at least one digit, the fraction may be empty (`25,`
/// is 25.00). A point is not a separator here.
pub(crate) fn amount(text: &str) -> Option<Decimal> {
    let (whole, fraction) = text.split_once(',')?;
    from_digits(whole, fraction)
}

/// The number with the digits `whole` before and `fraction` after the
/// separator: the SWIFT syntax is checked here (`whole` has at least one
/// digit, `fraction` may be empty, nothing but digits), then the value is
/// translated into the ISO form that [`Decimal::parse`] reads.
pub(crate) fn from_digits(whole: &str, fraction: &str) -> Option<Decimal> {
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) {
        return None;
    }
    if fraction.is_empty() { Decimal::parse(whole).ok() } else { Decimal::parse(&format!("{whole}.{fraction}")).ok() }
}

/// An amount in the format `d`, or, as a tolerated deviation, digits
/// without the decimal comma (`25` for `25,`), which leaves no doubt about
/// the value. The flag says whether the comma was missing.
pub(crate) fn amount_or_integer(text: &str) -> Option<(Decimal, bool)> {
    if text.contains(',') {
        return amount(text).map(|value| (value, false));
    }
    from_digits(text, "").map(|value| (value, true))
}

/// A currency code and an amount, `EUR20,50`: the form of `/OCMT/`,
/// `/CHGS/` and `:34F:` of an MT940 and of the amounts of the securities
/// messages.
pub(crate) fn money(text: &str) -> Option<Amount> {
    let currency = Currency::new(text.get(..3)?).ok()?;
    Some(Amount { value: amount(text.get(3..)?)?, currency })
}

/// `value` in the format `d`, in its one canonical form: no sign, no
/// leading zeros but the one before the comma, no trailing zeros after it
/// (`100,`, `52,7`, `0,5`). `None` for a negative number.
pub(crate) fn format(value: Decimal) -> Option<String> {
    if value.is_negative() {
        return None;
    }
    let plain = value.to_string();
    let (whole, fraction) = plain.split_once('.').unwrap_or((&plain, ""));
    Some(format!("{whole},{}", fraction.trim_end_matches('0')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_have_one_decimal_comma_and_a_whole_part() {
        let cents = |text: &str| amount(text).and_then(|value| value.to_minor_units(2));
        assert_eq!(
            (cents("155,34"), cents("25,"), cents("0,5"), cents("1234,56")),
            (Some(15_534), Some(2_500), Some(50), Some(123_456))
        );
        for invalid in ["", ",", ",5", "25", "12,34,56", "1.5", "1.5,0", "-1,0", "1 0,0", "1,0x"] {
            assert_eq!(amount(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn an_amount_without_its_comma_is_read_and_flagged() {
        assert_eq!(amount_or_integer("25"), Some((Decimal::new(25, 0).unwrap(), true)));
        assert_eq!(amount_or_integer("25,5"), Some((Decimal::new(255, 1).unwrap(), false)));
        for invalid in ["", "2.5", "25,5,0", ",5"] {
            assert_eq!(amount_or_integer(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn digits_are_exactly_that_many() {
        assert_eq!((digits("0230", 4), digits("023", 4), digits("02a0", 4)), (Some(230), None, None));
    }

    #[test]
    fn money_is_a_currency_and_an_amount() {
        let money = money("EUR20,50").unwrap();
        assert_eq!((money.currency, money.value), (Currency::EUR, Decimal::new(2_050, 2).unwrap()));
        for invalid in ["EU20,50", "EUR", "EUR20", "20,50"] {
            assert_eq!(super::money(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn numbers_are_written_with_a_comma_and_without_trailing_zeros() {
        let written = |text: &str| format(Decimal::parse(text).unwrap());
        assert_eq!(written("100"), Some("100,".to_owned()));
        assert_eq!(written("100.00"), Some("100,".to_owned()));
        assert_eq!(written("52.70"), Some("52,7".to_owned()));
        assert_eq!(written("0.5"), Some("0,5".to_owned()));
        assert_eq!(written("0"), Some("0,".to_owned()));
        assert_eq!(written("-1"), None);
        for text in ["100", "52.7", "0.000000001", "12345678901234"] {
            let value = Decimal::parse(text).unwrap();
            assert_eq!(amount(&format(value).unwrap()), Some(value), "{text}");
        }
    }
}
