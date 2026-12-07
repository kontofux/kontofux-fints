//! The session key of RAH-10 (HBCI B.2.2.1 Abbildung 3, C.1.3.2.5 step 8):
//! 32 bytes, padded with leading zero bytes to the length of the modulus
//! ("Pad=Zero"), raw RSA, the result padded with leading zero bytes to the
//! length of the modulus.

use kontofux_fints::env::OsEntropy;
use kontofux_fints::rah::{CryptoError, PublicKey, SessionKey};
use rsa::BoxedUint;
use rsa::hazmat::{rsa_decrypt_and_check, rsa_encrypt};
use rsa::traits::PublicKeyParts;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::rng::EntropyRng;
use crate::signature::{from_rsa, to_rsa};

/// Encrypts `session_key` for the owner of `key`.
pub(crate) fn encrypt(key: &PublicKey, session_key: &SessionKey) -> Result<Vec<u8>, CryptoError> {
    let public = to_rsa(key)?;
    // The 32 bytes are far below any modulus of 2048 bits or more, so the
    // representative is in range (RFC 8017 5.1.1 step 1) and no padding
    // beyond the leading zeros is needed.
    let message = Zeroizing::new(
        BoxedUint::from_be_slice(session_key.as_bytes(), public.n_bits_precision()).map_err(|_| CryptoError::Failed)?,
    );
    let encrypted = rsa_encrypt(&public, &message).map_err(from_rsa)?;
    modulus_length(&encrypted.to_be_bytes(), key.len()).map(<[u8]>::to_vec)
}

/// Decrypts a session key encrypted for `key`: raw RSA (blinded with the
/// operating system's randomness), then a check in constant time that all
/// but the last 32 bytes are zero. Every failure is the same
/// [`CryptoError::Failed`] (HBCI B.2.2).
pub(crate) fn decrypt(key: &rsa::PrivateKey, encrypted: &[u8]) -> Result<SessionKey, CryptoError> {
    if encrypted.len() != key.size() {
        return Err(CryptoError::Failed);
    }
    let ciphertext = BoxedUint::from_be_slice(encrypted, key.n_bits_precision()).map_err(|_| CryptoError::Failed)?;
    let mut blinding = OsEntropy;
    let plain = Zeroizing::new(
        rsa_decrypt_and_check(key, Some(&mut EntropyRng(&mut blinding)), &ciphertext).map_err(from_rsa)?,
    );
    let bytes = Zeroizing::new(plain.to_be_bytes());
    let (padding, session) =
        bytes.split_at_checked(bytes.len().saturating_sub(SessionKey::LEN)).ok_or(CryptoError::Failed)?;
    let zero_padded = padding.ct_eq(&vec![0; padding.len()]);
    let mut raw: [u8; SessionKey::LEN] = session.try_into().map_err(|_| CryptoError::Failed)?;
    let session = SessionKey::from_bytes(raw);
    raw.zeroize();
    // Branching on the outcome alone: it is what the caller learns anyway.
    if bool::from(zero_padded) { Ok(session) } else { Err(CryptoError::Failed) }
}

/// The last `length` bytes of a big-endian number whose storage may be
/// wider than the modulus; the bytes before them are zero, as the number is
/// below the modulus.
fn modulus_length(bytes: &[u8], length: usize) -> Result<&[u8], CryptoError> {
    bytes.get(bytes.len().checked_sub(length).ok_or(CryptoError::Failed)?..).ok_or(CryptoError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wider_storage_is_cut_to_the_modulus_length() {
        assert_eq!(modulus_length(&[0, 0, 1, 2], 2), Ok(&[1, 2][..]));
        assert_eq!(modulus_length(&[1, 2], 3), Err(CryptoError::Failed));
    }
}
