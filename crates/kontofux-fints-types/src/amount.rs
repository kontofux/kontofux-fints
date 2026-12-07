//! Currencies and amounts of money.

use std::fmt;
use std::str::FromStr;

use crate::{Decimal, InvalidReason, InvalidValue};

/// An ISO 4217 alphabetic currency code: three upper-case ASCII letters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Currency([u8; 3]);

impl Currency {
    /// The euro.
    pub const EUR: Self = Self(*b"EUR");

    /// Validates a currency code: exactly three upper-case ASCII letters.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(code: &str) -> Result<Self, InvalidValue> {
        const KIND: &str = "currency";
        match <[u8; 3]>::try_from(code.as_bytes()) {
            Ok(bytes) if bytes.iter().all(u8::is_ascii_uppercase) => Ok(Self(bytes)),
            Ok(_) => Err(InvalidValue::new(KIND, InvalidReason::InvalidCharacter)),
            Err(_) => Err(InvalidValue::new(KIND, InvalidReason::WrongLength)),
        }
    }

    /// The three-letter code.
    pub fn as_str(&self) -> &str {
        // Only ASCII letters are ever stored.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Currency({})", self.as_str())
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Currency {
    type Err = InvalidValue;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        Self::new(code)
    }
}

/// A signed amount of money in one currency. In statements and balances a
/// negative value is a debit.
///
/// The fields are public: each is valid on its own, and every pair of them
/// is a valid amount. Equality is numeric in the value (`12.5 EUR ==
/// 12.50 EUR`). There is no ordering, because amounts in different
/// currencies cannot be ordered; compare the values of amounts in the same
/// currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Amount {
    /// The value; negative for a debit.
    pub value: Decimal,
    /// The currency.
    pub currency: Currency,
}

impl Amount {
    /// An amount of `value` in `currency`.
    pub const fn new(value: Decimal, currency: Currency) -> Self {
        Self { value, currency }
    }

    /// An amount in euro from the ISO form of [`Decimal::parse`]:
    /// `Amount::eur("12.50")`.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn eur(value: &str) -> Result<Self, InvalidValue> {
        Ok(Self::new(Decimal::parse(value)?, Currency::EUR))
    }

    /// The sum; `None` if the currencies differ or the value does not fit.
    pub fn checked_add(&self, other: &Self) -> Option<Self> {
        if self.currency != other.currency {
            return None;
        }
        Some(Self::new(self.value.checked_add(other.value)?, self.currency))
    }

    /// The difference; `None` if the currencies differ or the value does
    /// not fit.
    pub fn checked_sub(&self, other: &Self) -> Option<Self> {
        self.checked_add(&other.negated())
    }

    /// The same amount with the opposite sign.
    pub const fn negated(&self) -> Self {
        Self::new(self.value.negated(), self.currency)
    }

    /// Whether the value is below zero.
    pub const fn is_negative(&self) -> bool {
        self.value.is_negative()
    }
}

impl fmt::Display for Amount {
    /// The value in the ISO form and the currency: `-12.50 EUR`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.value, self.currency)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn currencies_are_three_upper_case_letters() {
        assert_eq!(Currency::new("EUR").unwrap(), Currency::EUR);
        assert_eq!(format!("{:?} {}", Currency::EUR, "CHF".parse::<Currency>().unwrap()), "Currency(EUR) CHF");
        assert_eq!(Currency::new("eur").unwrap_err().reason(), InvalidReason::InvalidCharacter);
        for wrong in ["", "EU", "EURO", "€UR"] {
            assert_eq!(Currency::new(wrong).unwrap_err().reason(), InvalidReason::WrongLength, "{wrong}");
        }
    }

    #[test]
    fn amounts_add_in_one_currency_only() {
        let chf = Amount::new(Decimal::parse("1").unwrap(), Currency::new("CHF").unwrap());
        let eur = Amount::eur("12.5").unwrap();
        assert_eq!(eur, Amount::eur("12.50").unwrap());
        assert_eq!(eur.checked_add(&Amount::eur("-0.75").unwrap()), Some(Amount::eur("11.75").unwrap()));
        assert_eq!(eur.checked_sub(&eur), Some(Amount::eur("0").unwrap()));
        assert_eq!(eur.checked_add(&chf), None);
        assert_eq!(Amount::eur("9223372036854775807").unwrap().checked_add(&Amount::eur("1").unwrap()), None);
        assert_eq!(Amount::eur("-12.50").unwrap().to_string(), "-12.50 EUR");
        assert!(eur.negated().is_negative());
        assert!(Amount::eur("1,5").is_err());
    }
}
