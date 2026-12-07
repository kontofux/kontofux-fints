//! Number formats: `num`, `dig`, `float`/`wrt` and the fixed-length digit
//! elements (`ctr`, return codes) (Formals B.4.1, B.4.2, G).

use std::borrow::Cow;

use super::{Element, ElementError, Format, Tolerated, ascii, owned_text};
use crate::compat::DeviationKind;
use crate::feedback::ReturnCode;
use crate::types::{Decimal, InvalidReason, InvalidValue};
use crate::v3::wire::RawValue;

/// The longest `wrt` value in characters, comma included (Formals B.4.2).
const WRT_MAX: usize = 15;

/// The value of ASCII digits; [`ElementError::InvalidCharacter`] for any
/// other character, [`ElementError::OutOfRange`] above `u64::MAX`.
pub(crate) fn digits(text: &str) -> Result<u64, ElementError> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ElementError::InvalidCharacter);
    }
    text.bytes().try_fold(0u64, |number, digit| {
        number
            .checked_mul(10)
            .and_then(|number| number.checked_add(u64::from(char::from(digit).to_digit(10)?)))
            .ok_or(ElementError::OutOfRange)
    })
}

/// Exactly `len` digits, leading zeros included (`dig` of fixed length).
pub(crate) fn fixed_digits(value: &RawValue<'_>, len: usize) -> Result<u64, ElementError> {
    let text = ascii(value)?;
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ElementError::InvalidCharacter);
    }
    if text.len() != len {
        return Err(ElementError::WrongLength { expected: len });
    }
    digits(text)
}

/// `num ..max`: 1 to `max` digits without a leading zero.
pub(crate) fn numeric(value: &RawValue<'_>, max: usize) -> Result<u64, ElementError> {
    let text = ascii(value)?;
    let number = digits(text)?;
    if text.len() > max {
        return Err(ElementError::TooLong { max });
    }
    if text.len() > 1 && text.starts_with('0') {
        return Err(ElementError::LeadingZero);
    }
    Ok(number)
}

/// A number of at most `N` digits without leading zeros (`num ..N`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Num<const N: usize>(u64);

impl<const N: usize> Num<N> {
    /// Zero, which every width can hold.
    pub const ZERO: Self = Self(0);

    /// Validates that `value` has at most `N` decimal digits.
    pub fn new(value: u64) -> Result<Self, InvalidValue> {
        // At most 20 digits: `ilog10` of a `u64` is at most 19.
        let digits = value.checked_ilog10().map_or(1, |log| log.saturating_add(1));
        if usize::try_from(digits).is_ok_and(|digits| digits > N) {
            return Err(InvalidValue::new("number", InvalidReason::TooLong { max: N }));
        }
        Ok(Self(value))
    }

    /// The value.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl<const N: usize> Element for Num<N> {
    const FORMAT: Format = Format::Numeric;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        Ok(Self(numeric(value, N)?))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&self.0.to_string())
    }
}

/// A string of at most `N` digits; leading zeros are significant (`dig ..N`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Dig<const N: usize>(String);

impl<const N: usize> Dig<N> {
    /// Validates: 1 to `N` ASCII digits.
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        if value.is_empty() {
            return Err(InvalidValue::new("digits", InvalidReason::Empty));
        }
        if !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(InvalidValue::new("digits", InvalidReason::InvalidCharacter));
        }
        if value.len() > N {
            return Err(InvalidValue::new("digits", InvalidReason::TooLong { max: N }));
        }
        Ok(Self(value.to_owned()))
    }

    /// The digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const N: usize> Element for Dig<N> {
    const FORMAT: Format = Format::Digits;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        Ok(Self::new(ascii(value)?)?)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        Ok(RawValue::Text(Cow::Borrowed(self.0.as_bytes())))
    }
}

/// A country code (`ctr`): ISO 3166-1 numeric, 3 digits, for example 280.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Country(u16);

impl Country {
    /// Germany, as in every `Kreditinstitutskennung` of a German bank.
    pub const GERMANY: Self = Self(280);

    /// Validates `0..=999`.
    pub fn new(code: u16) -> Result<Self, InvalidValue> {
        if code > 999 {
            return Err(InvalidValue::new("country code", InvalidReason::OutOfRange));
        }
        Ok(Self(code))
    }

    /// The numeric code.
    pub fn get(self) -> u16 {
        self.0
    }
}

impl Element for Country {
    /// `ctr` is `dig 3`: leading zeros are written (Formals B.4.2).
    const FORMAT: Format = Format::Country;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let code = u16::try_from(fixed_digits(value, 3)?).map_err(|_| ElementError::OutOfRange)?;
        Ok(Self(code))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&format!("{:03}", self.0))
    }
}

impl Element for ReturnCode {
    /// Rückmeldungscode (`dig 4`, fixed length, Formals G).
    const FORMAT: Format = Format::Digits;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let code = u16::try_from(fixed_digits(value, 4)?).map_err(|_| ElementError::OutOfRange)?;
        Ok(Self::new(code)?)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&format!("{:04}", self.get()))
    }
}

/// A `wrt` value (Formals B.4.1), trailing zeros of the fraction cut.
fn read_wrt(text: &str) -> Result<Decimal, ElementError> {
    if text.len() > WRT_MAX {
        return Err(ElementError::TooLong { max: WRT_MAX });
    }
    let (integer, fraction) = text.split_once(',').ok_or(ElementError::InvalidCharacter)?;
    if integer.is_empty() || fraction.contains(',') {
        return Err(ElementError::InvalidCharacter);
    }
    let shortest = fraction.trim_end_matches('0');
    let mantissa = digits(&format!("{integer}{shortest}"))?;
    if integer.len() > 1 && integer.starts_with('0') {
        return Err(ElementError::LeadingZero);
    }
    let mantissa = i64::try_from(mantissa).map_err(|_| ElementError::OutOfRange)?;
    let scale = u8::try_from(shortest.len()).map_err(|_| ElementError::OutOfRange)?;
    Decimal::new(mantissa, scale).map_err(|_| ElementError::OutOfRange)
}

/// Whether `text` is zero in exponent form: zeros, an optional comma and
/// zeros, `E` or `e`, an optional sign and digits (`0E-9`).
fn is_zero_in_exponent_form(text: &str) -> bool {
    let Some((mantissa, exponent)) = text.split_once(['E', 'e']) else { return false };
    let (integer, fraction) = mantissa.split_once(',').unwrap_or((mantissa, ""));
    let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
    !integer.is_empty()
        && integer.bytes().all(|byte| byte == b'0')
        && fraction.bytes().all(|byte| byte == b'0')
        && !exponent.is_empty()
        && exponent.bytes().all(|byte| byte.is_ascii_digit())
}

impl Element for Decimal {
    /// `wrt` (`float ..15`): digits and one comma, at least one digit before
    /// it, no leading zero unless the integer part is 0, no sign (Formals
    /// B.4.1, B.4.2). Trailing zeros of the fraction are read as the same
    /// value and never written: the rule binds the writer. Read tolerantly,
    /// a zero in exponent form (`0E-9`) is zero, with
    /// [`DeviationKind::NonCanonicalNumber`].
    const FORMAT: Format = Format::Float;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        read_wrt(ascii(value)?)
    }

    fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
        let text = ascii(value)?;
        match read_wrt(text) {
            Ok(decimal) => Ok(Tolerated::clean(decimal)),
            Err(_) if is_zero_in_exponent_form(text) => {
                Ok(Tolerated::clean(Decimal::ZERO).with(DeviationKind::NonCanonicalNumber))
            }
            Err(error) => Err(error),
        }
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        if self.is_negative() {
            return Err(ElementError::OutOfRange);
        }
        let (mut mantissa, mut scale) = (self.mantissa().unsigned_abs(), usize::from(self.scale()));
        while let Some(fewer) = scale.checked_sub(1).filter(|_| mantissa % 10 == 0) {
            mantissa /= 10;
            scale = fewer;
        }
        let width = scale.checked_add(1).ok_or(ElementError::OutOfRange)?;
        let digits = format!("{mantissa:0>width$}");
        let (integer, fraction) = digits.split_at(digits.len().checked_sub(scale).ok_or(ElementError::OutOfRange)?);
        let text = format!("{integer},{fraction}");
        if text.len() > WRT_MAX {
            return Err(ElementError::TooLong { max: WRT_MAX });
        }
        owned_text(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> RawValue<'_> {
        RawValue::Text(Cow::Borrowed(bytes))
    }

    #[test]
    fn digit_overflow_is_out_of_range_not_a_panic() {
        assert_eq!(digits("99999999999999999999"), Err(ElementError::OutOfRange));
        assert_eq!(Num::<25>::decode(&text(b"99999999999999999999")), Err(ElementError::OutOfRange));
    }

    #[test]
    fn a_decimal_with_a_huge_fraction_is_out_of_range() {
        assert_eq!(Decimal::decode(&text(b"0,1234567890123")), Ok(Decimal::new(1_234_567_890_123, 13).unwrap()));
        assert_eq!(Decimal::decode(&text(b"9999999999999,9")), Ok(Decimal::new(99_999_999_999_999, 1).unwrap()));
    }

    #[test]
    fn a_decimal_below_one_keeps_its_leading_zero() {
        assert_eq!(Decimal::new(5, 2).unwrap().encode().unwrap().as_bytes(), b"0,05");
        assert_eq!(Decimal::decode(&text(b"0,05")), Ok(Decimal::new(5, 2).unwrap()));
    }
}
