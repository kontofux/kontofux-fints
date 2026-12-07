//! The key-less primitives of RAH-10 with RustCrypto.

use kontofux_fints::env::{Entropy, OsEntropy};
use kontofux_fints::rah::{CryptoError, Cryptography, PublicKey, SessionKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{session, signature, zka};

/// The primitives of RAH-10 in software (HBCI B.1.5, B.2): see
/// [`Cryptography`] for what each one does. Stateless; one value serves
/// every access.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SoftwareCryptography;

impl Cryptography for SoftwareCryptography {
    fn sha256(&self, data: &[u8]) -> [u8; 32] {
        Sha256::digest(data).into()
    }

    fn verify(&self, key: &PublicKey, signed: &[u8], signature: &[u8]) -> Result<(), CryptoError> {
        signature::verify(key, signed, signature)
    }

    /// 32 bytes from the operating system's generator.
    fn new_session_key(&self) -> Result<SessionKey, CryptoError> {
        let mut raw = Zeroizing::new([0; SessionKey::LEN]);
        OsEntropy.fill(raw.as_mut_slice())?;
        Ok(SessionKey::from_bytes(*raw))
    }

    fn encrypt_session_key(&self, key: &PublicKey, session_key: &SessionKey) -> Result<Vec<u8>, CryptoError> {
        session::encrypt(key, session_key)
    }

    fn encrypt(&self, session_key: &SessionKey, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        Ok(zka::encrypt(session_key, plaintext))
    }

    fn decrypt(&self, session_key: &SessionKey, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        zka::decrypt(session_key, ciphertext)
    }
}
