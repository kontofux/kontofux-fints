//! RSA key pairs in memory.

use std::fmt;

use kontofux_fints::env::{Entropy, OsEntropy};
use kontofux_fints::rah::{CryptoError, InvalidKey, PrivateKey, PublicKey, SessionKey};
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use rsa::traits::{PrivateKeyParts, PublicKeyParts};
use zeroize::Zeroizing;

use crate::rng::EntropyRng;
use crate::{session, signature};

/// Why a key could not be made or read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyError {
    /// The bytes are not a PKCS#8 RSA private key.
    Encoding,
    /// The key is not one RAH-10 allows (size, exponent).
    Invalid(InvalidKey),
    /// The size asked for is not one RAH-10 allows.
    Size {
        /// The size asked for, in bits.
        bits: usize,
    },
    /// The entropy source failed.
    Entropy,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encoding => f.write_str("not a PKCS#8 RSA private key"),
            Self::Invalid(error) => error.fmt(f),
            Self::Size { bits } => write!(f, "RSA keys of {bits} bits are not supported"),
            Self::Entropy => f.write_str("no entropy available"),
        }
    }
}

impl std::error::Error for KeyError {}

/// An RSA key pair of RAH-10 in memory (HBCI B.1.5, B.3.1.1 "Schlüsselgenerierung
/// bei RAH"). The private key is erased when the value is dropped; `Debug`
/// prints the size of the key only.
pub struct SoftwareKey {
    key: rsa::PrivateKey,
    public: PublicKey,
}

impl SoftwareKey {
    /// Generates a key pair with a modulus of exactly `bits` bits (2048 to
    /// 4096, a multiple of 8) and the exponent 65537 (HBCI B.3.1.1). The
    /// randomness comes from the operating system, always: a long-term
    /// private key made from a deterministic source could be recomputed by
    /// anybody (crate documentation, "Randomness"). Tests that need fixed
    /// keys read them with [`SoftwareKey::from_pkcs8_der`].
    ///
    /// RAH-10 wants the user's keys as long as the bank's signing key, or
    /// its encryption key if it does not sign (HBCI B.3.1.1
    /// "Schlüsselgenerierung bei RAH10"); [`crate::KeyFile::create`] picks
    /// that size.
    ///
    /// # Errors
    ///
    /// [`KeyError::Size`] for a size RAH-10 does not allow;
    /// [`KeyError::Entropy`] if the operating system's generator fails, or
    /// the key comes out degenerate (two equal primes).
    pub fn generate(bits: usize) -> Result<Self, KeyError> {
        Self::generate_from(bits, &mut OsEntropy)
    }

    /// [`SoftwareKey::generate`] from `entropy`: private, so that only the
    /// unit tests can give a broken source.
    fn generate_from(bits: usize, entropy: &mut dyn Entropy) -> Result<Self, KeyError> {
        if !(PublicKey::MIN_BITS..=PublicKey::MAX_BITS).contains(&bits) || !bits.is_multiple_of(8) {
            return Err(KeyError::Size { bits });
        }
        let key = rsa::PrivateKey::new(&mut EntropyRng(entropy), bits).map_err(|_| KeyError::Entropy)?;
        if let [first, second] = key.primes()
            && first == second
        {
            return Err(KeyError::Entropy);
        }
        let generated = Self::from_rsa(key)?;
        if generated.public.bits() == bits { Ok(generated) } else { Err(KeyError::Size { bits }) }
    }

    /// Reads a key pair from PKCS#8 DER: to import a key, and for tests with
    /// synthetic keys.
    pub fn from_pkcs8_der(bytes: &[u8]) -> Result<Self, KeyError> {
        Self::from_rsa(rsa::PrivateKey::from_pkcs8_der(bytes).map_err(|_| KeyError::Encoding)?)
    }

    /// The key pair, if RAH-10 allows its public half.
    fn from_rsa(key: rsa::PrivateKey) -> Result<Self, KeyError> {
        let public = PublicKey::new(&key.n_bytes(), &key.e_bytes()).map_err(KeyError::Invalid)?;
        Ok(Self { key, public })
    }

    /// The key pair as PKCS#8 DER, for the key file. Erased when dropped.
    pub fn to_pkcs8_der(&self) -> Result<Zeroizing<Vec<u8>>, KeyError> {
        let document = self.key.to_pkcs8_der().map_err(|_| KeyError::Encoding)?;
        Ok(Zeroizing::new(document.as_bytes().to_vec()))
    }
}

impl fmt::Debug for SoftwareKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoftwareKey").field("bits", &self.public.bits()).finish()
    }
}

impl PrivateKey for SoftwareKey {
    fn public_key(&self) -> &PublicKey {
        &self.public
    }

    fn sign(&self, signed: &[u8], entropy: &mut dyn Entropy) -> Result<Vec<u8>, CryptoError> {
        signature::sign(&self.key, signed, entropy)
    }

    fn decrypt_session_key(&self, encrypted: &[u8]) -> Result<SessionKey, CryptoError> {
        session::decrypt(&self.key, encrypted)
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints_testkit::env::FailingEntropy;

    use super::*;

    #[test]
    fn a_failing_generator_gives_no_key() {
        assert_eq!(SoftwareKey::generate_from(2048, &mut FailingEntropy).map(|_| ()), Err(KeyError::Entropy));
    }
}
