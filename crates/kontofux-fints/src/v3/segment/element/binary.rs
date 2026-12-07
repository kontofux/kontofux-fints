//! The binary format `bin` (Formals B.4.1, H.1.4).

use std::fmt;

use super::{Element, ElementError, Format};
use crate::types::{InvalidReason, InvalidValue};
use crate::v3::wire::RawValue;

/// Binary data of at most `N` bytes (`bin ..N`). Transparent data such as
/// SEPA documents and statements: never interpreted, never transcoded.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Bin<const N: usize>(Vec<u8>);

/// Binary data without a length limit of its own (`bin ..`); bounded by
/// [`Limits::max_binary_len`](crate::limits::Limits::max_binary_len).
pub type Bytes = Bin<{ usize::MAX }>;

impl<const N: usize> Bin<N> {
    /// Validates that `value` has at most `N` bytes.
    pub fn new(value: Vec<u8>) -> Result<Self, InvalidValue> {
        if value.len() > N {
            return Err(InvalidValue::new("binary value", InvalidReason::TooLong { max: N }));
        }
        Ok(Self(value))
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The bytes, without copying.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

impl<const N: usize> fmt::Debug for Bin<N> {
    /// Prints the length only: binary data is payload, often personal.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bin({} bytes)", self.0.len())
    }
}

impl<const N: usize> Element for Bin<N> {
    const FORMAT: Format = Format::Binary;

    /// Binary data only; the one copy a payload makes when it leaves the
    /// message (docs/ARCHITECTURE.md §4).
    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        match value {
            RawValue::Binary(bytes) if bytes.len() > N => Err(ElementError::TooLong { max: N }),
            RawValue::Binary(bytes) => Ok(Self(bytes.to_vec())),
            RawValue::Text(_) => Err(ElementError::ExpectedBinary),
        }
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        Ok(RawValue::Binary(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_values_are_not_printed() {
        assert_eq!(format!("{:?}", Bin::<8>::new(b"secret".to_vec()).unwrap()), "Bin(6 bytes)");
        assert!(Bin::<2>::new(vec![0, 1, 2]).is_err());
    }
}
