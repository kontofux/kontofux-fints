//! Validated value types shared by the `kontofux-fints` family: exact
//! decimals, currencies and amounts, IBAN, BIC, bank codes, dates and times.
//!
//! The protocol library (`kontofux-fints`), the statement and payment formats
//! (`kontofux-fints-formats`) and the bank directory (`kontofux-fints-banks`)
//! all re-export these types, so that a balance, a booked transaction and a
//! directory entry speak about the same `Amount`, `Iban` or `Date`
//! (docs/API.md §6 of the core). The crate has no dependencies.
//!
//! # Rules
//!
//! - Every constructor validates; there is no unchecked constructor, and
//!   the fields are private (except [`Amount`]'s, a pair of values that are
//!   each valid on their own).
//! - Text forms are strict: [`Decimal::parse`] reads the ISO form only
//!   (`-12.50`), never a comma; [`Date::parse`] reads `2026-12-06`. The
//!   protocol and SWIFT readers translate their own forms before they call
//!   these.
//! - No floating point anywhere: amounts are an `i64` mantissa and a scale.
//! - Personal data is not printed: [`Iban`] has no `Display`, and its
//!   `Debug` shows the country only.
//! - Nothing here reads a clock.
//!
//! ```
//! use kontofux_fints_types::{Amount, Decimal, Iban};
//!
//! let paid = Amount::eur("12.5")?;
//! let fee = Amount::eur("-0.50")?;
//! assert_eq!(paid.checked_add(&fee), Some(Amount::eur("12.00")?));
//! assert_eq!(Decimal::parse("12.5")?, Decimal::parse("12.50")?);
//! assert!(Decimal::parse("1,50").is_err());
//! let iban = Iban::parse("DE89 3704 0044 0532 0130 00")?;
//! assert_eq!(iban.as_str(), "DE89370400440532013000");
//! assert_eq!(format!("{iban:?}"), "Iban(DE…)");
//! # Ok::<(), kontofux_fints_types::InvalidValue>(())
//! ```

// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

mod amount;
mod bank;
mod date;
mod decimal;
mod iban;

use std::fmt;

pub use crate::amount::{Amount, Currency};
pub use crate::bank::{BankCode, Bic};
pub use crate::date::{Date, Time, Timestamp, Weekday};
pub use crate::decimal::Decimal;
pub use crate::iban::Iban;

/// Why a constructor refused a value.
///
/// The family's other crates describe their own values (user ids, segment
/// names, creditor identifiers) with the same error, so that an
/// application handles one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidValue {
    kind: &'static str,
    reason: InvalidReason,
}

/// The rule a refused value broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidReason {
    /// The value is empty.
    Empty,
    /// The value is longer than allowed.
    TooLong {
        /// The maximum length in characters.
        max: usize,
    },
    /// The value has a fixed or minimum length that was not met.
    WrongLength,
    /// A character is outside the allowed set.
    InvalidCharacter,
    /// The characters are allowed, but not in this arrangement (for
    /// example `3.` or `.5` for a decimal).
    Malformed,
    /// A number is outside the allowed range.
    OutOfRange,
    /// A check digit does not match.
    Checksum,
}

impl InvalidValue {
    /// A refused value of the kind `kind` (for example `"IBAN"`), for the
    /// value types of this family's crates.
    pub const fn new(kind: &'static str, reason: InvalidReason) -> Self {
        Self { kind, reason }
    }

    /// The kind of value that was refused, for example `"IBAN"`.
    pub fn kind(&self) -> &'static str {
        self.kind
    }

    /// The rule that was broken.
    pub fn reason(&self) -> InvalidReason {
        self.reason
    }
}

impl fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.kind;
        match self.reason {
            InvalidReason::Empty => write!(f, "{kind} is empty"),
            InvalidReason::TooLong { max } => write!(f, "{kind} is longer than {max} characters"),
            InvalidReason::WrongLength => write!(f, "{kind} has the wrong length"),
            InvalidReason::InvalidCharacter => write!(f, "{kind} contains a character that is not allowed"),
            InvalidReason::Malformed => write!(f, "{kind} is not in the expected form"),
            InvalidReason::OutOfRange => write!(f, "{kind} is out of range"),
            InvalidReason::Checksum => write!(f, "{kind} has a wrong check digit"),
        }
    }
}

impl std::error::Error for InvalidValue {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_name_the_kind_and_the_rule() {
        let error = InvalidValue::new("IBAN", InvalidReason::Checksum);
        assert_eq!((error.kind(), error.reason()), ("IBAN", InvalidReason::Checksum));
        assert_eq!(error.to_string(), "IBAN has a wrong check digit");
        assert_eq!(
            InvalidValue::new("purpose", InvalidReason::TooLong { max: 140 }).to_string(),
            "purpose is longer than 140 characters"
        );
    }
}
