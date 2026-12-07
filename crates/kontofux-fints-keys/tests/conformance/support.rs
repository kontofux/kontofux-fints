//! Reading the vectors.

use std::sync::Arc;

use kontofux_fints::env::{Entropy, EntropyError};
use kontofux_fints::rah::PublicKey;
use kontofux_fints_keys::{SoftwareCryptography, SoftwareKey};

/// The bytes of hexadecimal text (whitespace ignored).
pub fn hex(text: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = text.iter().copied().filter(|byte| !byte.is_ascii_whitespace()).collect();
    digits.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
}

/// The synthetic key pair `name` of the vectors.
pub fn key(der: &[u8]) -> SoftwareKey {
    SoftwareKey::from_pkcs8_der(der).unwrap()
}

/// A public key from the modulus of the vectors.
pub fn public(modulus_hex: &[u8]) -> PublicKey {
    PublicKey::new(&hex(modulus_hex), &[0x01, 0x00, 0x01]).unwrap()
}

/// The primitives under test.
pub fn crypto() -> Arc<SoftwareCryptography> {
    Arc::new(SoftwareCryptography)
}

/// Entropy that yields one byte value over and over: a fixed PSS salt.
pub struct Constant(pub u8);

impl Entropy for Constant {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
        buffer.fill(self.0);
        Ok(())
    }
}
