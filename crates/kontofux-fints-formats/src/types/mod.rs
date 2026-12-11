//! The values the formats are made of: dates, exact amounts, currencies and
//! account identifiers.
//!
//! They are the family's shared value types of `kontofux-fints-types`,
//! re-exported here, so that this crate needs no protocol crate for its
//! public types and an application compares a camt or MT940 amount with a
//! FinTS balance directly (`kontofux-fints` docs/API.md §6). Construction
//! validates; use does not fail. Types that hold personal data ([`Iban`]) do
//! not print it in `Debug`.

pub use kontofux_fints_types::{
    Amount, BankCode, Bic, Currency, Date, Decimal, Iban, InvalidReason, InvalidValue, Time, Timestamp,
};

/// Whether the check digits of an ISO 11649 creditor reference (`RF…`)
/// hold (ISO 7064, mod 97): the first four characters move to the end,
/// letters count as 10 to 35, and the number must leave the remainder 1
/// when divided by 97. `bytes` are upper-case letters and digits.
#[cfg(feature = "xml")]
#[allow(clippy::arithmetic_side_effects, reason = "the remainder stays below 97, every term below 10 000")]
pub(crate) fn check_digits_hold(bytes: &[u8]) -> bool {
    let mut remainder: u32 = 0;
    for byte in bytes.iter().skip(4).chain(bytes.iter().take(4)) {
        remainder = match byte {
            b'0'..=b'9' => (remainder * 10 + u32::from(byte - b'0')) % 97,
            b'A'..=b'Z' => (remainder * 100 + u32::from(byte - b'A') + 10) % 97,
            _ => return false,
        };
    }
    remainder == 1
}

#[cfg(all(test, feature = "xml"))]
mod tests {
    use super::*;

    #[test]
    fn check_digits_of_a_creditor_reference_are_those_of_iso_7064() {
        assert!(check_digits_hold(b"RF18539007547034"));
        assert!(!check_digits_hold(b"RF19539007547034"));
        assert!(!check_digits_hold(b"RF18-539007547034"));
    }
}
