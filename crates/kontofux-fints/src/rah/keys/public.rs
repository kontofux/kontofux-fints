//! Public keys as RAH-10 transports them, and their hash values for the
//! INI letter (HBCI B.3.1.1.2, D "Öffentlicher Schlüssel").

use std::fmt;

use super::InvalidKey;
use crate::rah::crypto::{CryptoError, Cryptography};
use crate::types::{InvalidReason, InvalidValue};

/// An RSA public key as RAH-10 transports it: modulus and exponent,
/// big-endian, without leading zero bytes (HBCI D "Öffentlicher Schlüssel",
/// "Wert für Modulus", "Wert für Exponent").
///
/// Only what RAH-10 allows is constructed: the exponent 65537 (HBCI
/// B.3.1.1) and a modulus of 2048 to 4096 bits. The specification fixes the
/// upper bound (HBCI B.1.2, change log 2024: "bis zu 4096 Bit"); the lower
/// bound is this library's policy, following the example key of the INI
/// letter (HBCI B.3.1.1.2, Abbildung 5) and the DK crypto catalogue the
/// specification refers to.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct PublicKey {
    modulus: Vec<u8>,
    exponent: Vec<u8>,
}

impl PublicKey {
    /// The only public exponent of RAH (HBCI B.3.1.1): 2^16 + 1.
    pub const EXPONENT: u32 = 65_537;
    /// The shortest modulus accepted, in bits.
    pub const MIN_BITS: usize = 2048;
    /// The longest modulus RAH allows, in bits (HBCI B.1.2).
    pub const MAX_BITS: usize = 4096;

    /// The key with this modulus and exponent (big-endian; leading zero
    /// bytes are allowed and dropped, HBCI D "Wert für Modulus").
    pub fn new(modulus: &[u8], exponent: &[u8]) -> Result<Self, InvalidKey> {
        let modulus = without_leading_zeros(modulus);
        let exponent = without_leading_zeros(exponent);
        let bits = bit_len(modulus).ok_or(InvalidKey::Size { bits: usize::MAX })?;
        if !(Self::MIN_BITS..=Self::MAX_BITS).contains(&bits) {
            return Err(InvalidKey::Size { bits });
        }
        if exponent != EXPONENT_BYTES {
            return Err(InvalidKey::Exponent);
        }
        Ok(Self { modulus: modulus.to_vec(), exponent: exponent.to_vec() })
    }

    /// The modulus, big-endian, without leading zero bytes.
    pub fn modulus(&self) -> &[u8] {
        &self.modulus
    }

    /// The public exponent, big-endian, without leading zero bytes.
    pub fn exponent(&self) -> &[u8] {
        &self.exponent
    }

    /// The length of the modulus in bytes ("reale Moduluslänge", HBCI
    /// B.3.1.1.2): the length of signatures and encrypted session keys.
    pub fn len(&self) -> usize {
        self.modulus.len()
    }

    /// Always `false`: a key has a modulus. For symmetry with
    /// [`PublicKey::len`].
    pub fn is_empty(&self) -> bool {
        self.modulus.is_empty()
    }

    /// The length of the modulus in bits.
    pub fn bits(&self) -> usize {
        // Checked when the key was made.
        bit_len(&self.modulus).unwrap_or(usize::MAX)
    }

    /// The hash value of the key that the INI letter shows (HBCI B.3.1.1.2):
    /// SHA-256 over the exponent, padded with leading zero bytes to the
    /// length of the modulus, followed by the modulus.
    pub fn hash(&self, crypto: &dyn Cryptography) -> Result<KeyHash, CryptoError> {
        let mut input = self.padded_exponent();
        input.extend_from_slice(&self.modulus);
        Ok(KeyHash(crypto.sha256(&input)))
    }

    /// The exponent padded with leading zero bytes to the length of the
    /// modulus, as the INI letter shows it (HBCI B.3.1.1.2). Never longer
    /// than the modulus: [`PublicKey::new`] allows the exponent 65537 only.
    pub(in crate::rah) fn padded_exponent(&self) -> Vec<u8> {
        let mut padded = vec![0; self.modulus.len().saturating_sub(self.exponent.len())];
        padded.extend_from_slice(&self.exponent);
        padded
    }
}

/// A public key is not secret, but its bytes say nothing to a reader:
/// `Debug` prints its size.
impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublicKey").field("bits", &self.bits()).finish()
    }
}

/// [`PublicKey::EXPONENT`], big-endian, without leading zero bytes.
const EXPONENT_BYTES: [u8; 3] = [0x01, 0x00, 0x01];

fn without_leading_zeros(bytes: &[u8]) -> &[u8] {
    let start = bytes.iter().position(|byte| *byte != 0).unwrap_or(bytes.len());
    bytes.get(start..).unwrap_or_default()
}

/// The SHA-256 hash value of a public key, as the INI letter prints it
/// (HBCI B.3.1.1.2, Abbildung 5).
///
/// `Display` writes the 32 bytes as upper-case hexadecimal pairs separated
/// by spaces, like the letter; [`KeyHash::parse`] reads what a user types
/// from a letter: hexadecimal digits in either case, with any whitespace.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyHash([u8; 32]);

impl KeyHash {
    /// The hash value with these bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Reads a hash value as printed on a letter: 64 hexadecimal digits,
    /// upper or lower case, whitespace anywhere ignored.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        let digits: Vec<u8> = text.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
        if digits.len() != 64 {
            return Err(InvalidValue::new("key hash", InvalidReason::WrongLength));
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(digits.chunks_exact(2)) {
            let text = std::str::from_utf8(pair).map_err(|_| invalid_digit())?;
            *byte = u8::from_str_radix(text, 16).map_err(|_| invalid_digit())?;
        }
        Ok(Self(bytes))
    }
}

fn invalid_digit() -> InvalidValue {
    InvalidValue::new("key hash", InvalidReason::InvalidCharacter)
}

impl fmt::Display for KeyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, byte) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{byte:02X}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for KeyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyHash({self})")
    }
}

/// The length in bits of a big-endian number without leading zero bytes:
/// 0 for none; `None` beyond `usize`.
fn bit_len(number: &[u8]) -> Option<usize> {
    let Some(first) = number.first() else { return Some(0) };
    let unused = usize::try_from(first.leading_zeros()).ok()?;
    number.len().checked_mul(8)?.checked_sub(unused)
}
