//! Exact decimal numbers.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use crate::{InvalidReason, InvalidValue};

const KIND: &str = "decimal";

/// An exact decimal number: `mantissa * 10^-scale`, with an `i64` mantissa
/// and a scale of 0 to [`Decimal::MAX_SCALE`] decimal places. Amounts are
/// never binary floating point.
///
/// Equality, ordering and hashing are **numeric**: `12.5 == 12.50`, as the
/// FinTS wire form, which cuts trailing zeros, and the camt and SWIFT forms,
/// which keep them, must compare alike. [`Decimal::mantissa`] and
/// [`Decimal::scale`] keep the exact form a value was made with, and
/// `Display` prints it.
///
/// The mantissa is never `i64::MIN`, so that [`Decimal::negated`] cannot
/// overflow.
#[derive(Clone, Copy)]
pub struct Decimal {
    mantissa: i64,
    scale: u8,
}

impl Decimal {
    /// The largest number of decimal places: FinTS allows 15 digits, camt
    /// 18 (`DecimalNumber`, `totalDigits` 18).
    pub const MAX_SCALE: u8 = 18;

    /// Zero.
    pub const ZERO: Self = Self { mantissa: 0, scale: 0 };

    /// `mantissa * 10^-scale`. Refuses a scale above [`Self::MAX_SCALE`]
    /// and the mantissa `i64::MIN`.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub const fn new(mantissa: i64, scale: u8) -> Result<Self, InvalidValue> {
        if scale > Self::MAX_SCALE || mantissa == i64::MIN {
            return Err(InvalidValue::new(KIND, InvalidReason::OutOfRange));
        }
        Ok(Self { mantissa, scale })
    }

    /// Reads the plain ISO form: an optional `-`, at least one digit, and
    /// optionally one `.` followed by at least one digit (`12.50`, `-0.5`,
    /// `7`). Nothing else: no `+`, no comma, no exponent, no grouping, no
    /// blanks, no `.5` and no `3.`.
    ///
    /// There is deliberately no parser for the comma form: `1,500` means
    /// 1.5 in one convention and 1500 in another. The FinTS and SWIFT
    /// readers check their own syntax and translate it.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        let error = |reason| InvalidValue::new(KIND, reason);
        if text.is_empty() {
            return Err(error(InvalidReason::Empty));
        }
        let (negative, unsigned) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if whole.is_empty() || (fraction.is_empty() && unsigned.contains('.')) {
            return Err(error(InvalidReason::Malformed));
        }
        if !whole.bytes().chain(fraction.bytes()).all(|byte| byte.is_ascii_digit()) {
            return Err(error(InvalidReason::InvalidCharacter));
        }
        let scale = u8::try_from(fraction.len()).map_err(|_| error(InvalidReason::OutOfRange))?;
        let mut mantissa: i64 = 0;
        for byte in whole.bytes().chain(fraction.bytes()) {
            let digit = char::from(byte).to_digit(10).map(i64::from).ok_or(error(InvalidReason::InvalidCharacter))?;
            mantissa = mantissa
                .checked_mul(10)
                .and_then(|value| value.checked_add(digit))
                .ok_or(error(InvalidReason::OutOfRange))?;
        }
        let signed = if negative { mantissa.checked_neg() } else { Some(mantissa) };
        Self::new(signed.ok_or(error(InvalidReason::OutOfRange))?, scale)
    }

    /// The digits as an integer, in the form the value was made with.
    pub const fn mantissa(self) -> i64 {
        self.mantissa
    }

    /// The number of decimal places, in the form the value was made with.
    pub const fn scale(self) -> u8 {
        self.scale
    }

    /// Whether the number is below zero.
    pub const fn is_negative(self) -> bool {
        self.mantissa < 0
    }

    /// Whether the number is zero, at any scale.
    pub const fn is_zero(self) -> bool {
        self.mantissa == 0
    }

    /// The same number without trailing zeros in its fraction: `12.50`
    /// gives `12.5`, `3.00` gives `3`.
    pub fn normalized(self) -> Self {
        let (mut mantissa, mut scale) = (self.mantissa, self.scale);
        while let Some(fewer) = scale.checked_sub(1).filter(|_| mantissa % 10 == 0) {
            mantissa /= 10;
            scale = fewer;
        }
        Self { mantissa, scale }
    }

    /// The same number with the opposite sign.
    #[allow(clippy::arithmetic_side_effects, reason = "`new` refuses i64::MIN, so the negation fits")]
    pub const fn negated(self) -> Self {
        Self { mantissa: -self.mantissa, scale: self.scale }
    }

    /// The same number without its sign.
    pub const fn abs(self) -> Self {
        if self.is_negative() { self.negated() } else { self }
    }

    /// The same number with `scale` decimal places, if that is exact and
    /// fits: `12.5` at scale 2 is `12.50`; `12.505` at scale 2 is `None`.
    pub fn rescale(self, scale: u8) -> Option<Self> {
        if scale > Self::MAX_SCALE {
            return None;
        }
        let mantissa = match scale.checked_sub(self.scale) {
            Some(more) => i128::from(self.mantissa).checked_mul(pow10(more))?,
            None => {
                let divisor = pow10(self.scale.checked_sub(scale)?);
                let wide = i128::from(self.mantissa);
                if wide.checked_rem(divisor)? != 0 {
                    return None;
                }
                wide.checked_div(divisor)?
            }
        };
        Self::from_wide(mantissa, scale)
    }

    /// The number in the smallest unit of a currency with `scale` decimal
    /// places (cents for `scale` 2), if that is exact and fits.
    pub fn to_minor_units(self, scale: u8) -> Option<i64> {
        self.rescale(scale).map(Self::mantissa)
    }

    /// The sum, at the larger scale of the two; `None` if it does not fit.
    pub fn checked_add(self, other: Self) -> Option<Self> {
        let scale = self.scale.max(other.scale);
        Self::from_wide(self.widened(scale).checked_add(other.widened(scale))?, scale)
    }

    /// The difference, at the larger scale of the two; `None` if it does
    /// not fit.
    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.checked_add(other.negated())
    }

    /// The mantissa at `scale` (at least the own scale) as a wide integer.
    /// Exact: `|mantissa| * 10^18` fits in an `i128`.
    fn widened(self, scale: u8) -> i128 {
        i128::from(self.mantissa).saturating_mul(pow10(scale.saturating_sub(self.scale)))
    }

    fn from_wide(mantissa: i128, scale: u8) -> Option<Self> {
        Self::new(i64::try_from(mantissa).ok()?, scale).ok()
    }
}

/// `10^exponent`; the exponents used are at most [`Decimal::MAX_SCALE`].
fn pow10(exponent: u8) -> i128 {
    10i128.saturating_pow(u32::from(exponent))
}

impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Decimal {}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let scale = self.scale.max(other.scale);
        self.widened(scale).cmp(&other.widened(scale))
    }
}

impl Hash for Decimal {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let normalized = self.normalized();
        (normalized.mantissa, normalized.scale).hash(state);
    }
}

impl fmt::Display for Decimal {
    /// The ISO form with all decimal places of the value: `-12.50`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.mantissa.unsigned_abs().to_string();
        let scale = usize::from(self.scale);
        let padded = format!("{digits:0>width$}", width = scale.checked_add(1).ok_or(fmt::Error)?);
        let (whole, fraction) = padded.split_at(padded.len().checked_sub(scale).ok_or(fmt::Error)?);
        if self.mantissa < 0 {
            f.write_str("-")?;
        }
        f.write_str(whole)?;
        if !fraction.is_empty() {
            write!(f, ".{fraction}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Decimal({self})")
    }
}

impl FromStr for Decimal {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn the_iso_form_is_read_exactly() {
        for (text, mantissa, scale) in [("12.50", 1250, 2), ("-12.5", -125, 1), ("0", 0, 0), ("007", 7, 0)] {
            let value = decimal(text);
            assert_eq!((value.mantissa(), value.scale()), (mantissa, scale), "{text}");
        }
        assert_eq!(decimal("9223372036854775807").mantissa(), i64::MAX);
        assert_eq!(decimal("-9223372036854775807").mantissa(), -i64::MAX);
        assert_eq!(decimal("0.000000000000000001").scale(), 18);
    }

    #[test]
    fn every_other_form_is_refused_with_its_reason() {
        let reason = |text: &str| Decimal::parse(text).unwrap_err().reason();
        assert_eq!(reason(""), InvalidReason::Empty);
        for malformed in ["-", ".", ".5", "3.", "-.5", "1.", "-"] {
            assert_eq!(reason(malformed), InvalidReason::Malformed, "{malformed}");
        }
        for character in ["1,500", "1,5", "+7", "1e3", "1 000", "1.2.3", "12a", "１２", "--1", "- 1", " 1"] {
            assert_eq!(reason(character), InvalidReason::InvalidCharacter, "{character}");
        }
        for range in ["9223372036854775808", "-9223372036854775808", "0.0000000000000000001"] {
            assert_eq!(reason(range), InvalidReason::OutOfRange, "{range}");
        }
        assert!(Decimal::new(1, 19).is_err());
        assert!(Decimal::new(i64::MIN, 0).is_err());
    }

    #[test]
    fn comparison_and_hashing_are_numeric() {
        use std::collections::HashSet;
        assert_eq!(decimal("12.5"), decimal("12.50"));
        assert_ne!(decimal("12.5"), decimal("12.51"));
        assert!(decimal("-1") < decimal("0.001") && decimal("0.001") < decimal("0.01"));
        assert!(decimal("9223372036854775807") > decimal("922337203685477580.7"));
        let set: HashSet<Decimal> = ["1", "1.0", "1.000", "-0", "0.00"].into_iter().map(decimal).collect();
        assert_eq!(set.len(), 2);
        assert_eq!(decimal("12.50").normalized().scale(), 1);
        assert_eq!(decimal("0.000").normalized(), Decimal::ZERO);
    }

    #[test]
    fn arithmetic_is_exact_and_refuses_to_overflow() {
        let sum = decimal("1.5").checked_add(decimal("-0.25")).unwrap();
        assert_eq!((sum.mantissa(), sum.scale()), (125, 2));
        assert_eq!(decimal("1").checked_sub(decimal("1.01")), Some(decimal("-0.01")));
        assert!(decimal("9223372036854775807").checked_add(decimal("1")).is_none());
        assert!(decimal("-9223372036854775807").checked_sub(decimal("1")).is_none());
        // Bringing both to scale 1 overflows although the operands are small.
        assert!(decimal("922337203685477581").checked_add(decimal("0.1")).is_none());
        assert_eq!(decimal("-9223372036854775807").negated().mantissa(), i64::MAX);
        assert_eq!(decimal("-0.05").abs(), decimal("0.05"));
    }

    #[test]
    fn rescaling_is_exact_only() {
        assert_eq!(decimal("12.5").to_minor_units(2), Some(1250));
        assert_eq!(decimal("12.505").to_minor_units(2), None);
        assert_eq!(decimal("12.500").to_minor_units(2), Some(1250));
        assert_eq!(decimal("922337203685477580.7").to_minor_units(2), None);
        assert_eq!(decimal("1").rescale(19), None);
        assert_eq!(decimal("1").rescale(18).map(Decimal::scale), Some(18));
    }

    #[test]
    fn values_print_in_the_iso_form() {
        for text in ["12.50", "-0.05", "0", "-7", "0.001", "1234567.89", "0.000000000000000001"] {
            assert_eq!(decimal(text).to_string(), text);
        }
        assert_eq!(format!("{:?}", decimal("-1.20")), "Decimal(-1.20)");
        assert_eq!("3.25".parse::<Decimal>(), Ok(decimal("3.25")));
    }
}
