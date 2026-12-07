//! Secret text values other than PIN and TAN (an activation code): kept,
//! read and written without a copy that is not erased.

use std::borrow::Cow;

use zeroize::Zeroizing;

use super::{Element, ElementError, Format, text_bytes};
use crate::types::{InvalidReason, InvalidValue};
use crate::v3::wire::RawValue;

/// A secret `an ..N` value: its ISO 8859-1 bytes in memory that is erased
/// on drop, written into the message as they are (no transcoded copy), and
/// never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretAn<const N: usize>(Zeroizing<Vec<u8>>);

impl<const N: usize> std::fmt::Debug for SecretAn<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretAn(<secret>)")
    }
}

impl<const N: usize> SecretAn<N> {
    /// Validates: 1 to `N` characters of ISO 8859-1, no control
    /// characters, no blank at either end (Formals B.4.1).
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        let invalid = |reason| InvalidValue::new("secret value", reason);
        if value.is_empty() {
            return Err(invalid(InvalidReason::Empty));
        }
        if value.chars().count() > N {
            return Err(invalid(InvalidReason::TooLong { max: N }));
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(value.len()));
        for character in value.chars() {
            let byte = u8::try_from(u32::from(character)).map_err(|_| invalid(InvalidReason::InvalidCharacter))?;
            bytes.push(byte);
        }
        Self::checked(bytes).ok_or_else(|| invalid(InvalidReason::InvalidCharacter))
    }

    /// The value as ISO 8859-1 bytes.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    /// `bytes` if they are characters of the basic set without a blank at
    /// either end.
    fn checked(bytes: Zeroizing<Vec<u8>>) -> Option<Self> {
        let printable = |byte: &u8| *byte >= 0x20 && !(0x7F..=0x9F).contains(byte);
        let trimmed = bytes.first() != Some(&b' ') && bytes.last() != Some(&b' ');
        (trimmed && bytes.iter().all(printable)).then_some(Self(bytes))
    }
}

impl<const N: usize> Element for SecretAn<N> {
    const FORMAT: Format = Format::Alphanumeric;

    /// Strict: a secret is never repaired.
    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let bytes = text_bytes(value)?;
        if bytes.len() > N {
            return Err(ElementError::TooLong { max: N });
        }
        let mut copy = Zeroizing::new(Vec::with_capacity(bytes.len()));
        copy.extend_from_slice(bytes);
        Self::checked(copy).ok_or(ElementError::InvalidCharacter)
    }

    /// The stored bytes themselves: nothing to erase afterwards.
    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        Ok(RawValue::Text(Cow::Borrowed(self.0.as_slice())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_written_as_its_latin1_bytes_without_a_copy() {
        let secret = SecretAn::<64>::new("Fünf-4711").unwrap();
        let RawValue::Text(Cow::Borrowed(written)) = secret.encode().unwrap() else { panic!("a copy was made") };
        assert_eq!(written, b"F\xFCnf-4711");
        assert_eq!(SecretAn::<64>::decode(&RawValue::Text(Cow::Borrowed(written))).unwrap(), secret);
    }

    #[test]
    fn a_secret_is_never_printed() {
        assert_eq!(format!("{:?}", SecretAn::<8>::new("ACT-4711").unwrap()), "SecretAn(<secret>)");
    }

    #[test]
    fn what_the_format_cannot_hold_is_refused() {
        for value in ["", " lead", "trail ", "line\nbreak", "€", "123456789"] {
            assert!(SecretAn::<8>::new(value).is_err(), "{value:?}");
        }
        let long = RawValue::Text(Cow::Borrowed(b"123456789"));
        assert_eq!(SecretAn::<8>::decode(&long), Err(ElementError::TooLong { max: 8 }));
        let control = RawValue::Text(Cow::Borrowed(b"a\x01b"));
        assert_eq!(SecretAn::<8>::decode(&control), Err(ElementError::InvalidCharacter));
    }
}
