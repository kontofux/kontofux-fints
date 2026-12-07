//! The cryptography RAH-10 needs, as two traits the core calls and never
//! implements: the core has no cryptography of its own
//! (docs/ARCHITECTURE.md §6.1). `kontofux-fints-keys` implements both with
//! software keys; a test bank implements them for its side of the dialog.
//!
//! The traits are deliberately primitive-shaped, one method per operation
//! the specification names, so that the protocol (what is hashed, signed and
//! encrypted, in which order, under which name) stays in the core and is the
//! same for every implementation.

use std::fmt;

use zeroize::Zeroizing;

use super::keys::{PublicKey, SessionKey};
use crate::env::{Entropy, EntropyError};

/// Why a cryptographic operation failed.
///
/// Deliberately without detail: a failed decryption or padding check must
/// not tell why (HBCI B.2.2: "außer dem negativen Prüfergebnis selbst keine
/// weiteren Details"), and a failed signature check is just that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CryptoError {
    /// The operation failed: a signature that does not verify, a ciphertext
    /// or encrypted key that does not decrypt, a key that does not fit.
    Failed,
    /// The entropy source failed.
    Entropy(EntropyError),
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed => f.write_str("a cryptographic check failed"),
            Self::Entropy(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CryptoError {}

impl From<EntropyError> for CryptoError {
    fn from(error: EntropyError) -> Self {
        Self::Entropy(error)
    }
}

/// The key-less operations of RAH-10 (HBCI B.1.5, B.2): hashing, checking
/// a signature, encrypting for a public key, and the symmetric encryption
/// of the message.
///
/// Implementations must run in constant time where secrets are involved
/// (session keys, plaintext). Randomness: the session key comes from the
/// implementation's own secure generator ([`Cryptography::new_session_key`]);
/// nothing else here is random. `Send + Sync`: one instance serves every
/// access.
pub trait Cryptography: fmt::Debug + Send + Sync {
    /// SHA-256 (HBCI B.2.1.1).
    fn sha256(&self, data: &[u8]) -> [u8; 32];

    /// Checks a RAH-10 signature of `signed` made with the private key of
    /// `key`: RSASSA-PSS with MGF1 and SHA-256, salt length 32 (the length
    /// of the hash), over the SHA-256 hash of `signed` ("SHA-256 /
    /// SHA-256": the message is hashed, and PSS hashes that hash again;
    /// HBCI B.1.5, B.2.1.2, D "Hashalgorithmus, kodiert" value 6).
    ///
    /// `signature` is as long as the modulus (HBCI D "Validierungsresultat").
    fn verify(&self, key: &PublicKey, signed: &[u8], signature: &[u8]) -> Result<(), CryptoError>;

    /// A fresh session key for one message (HBCI B.2.2.1: AES-256, a new
    /// key per message).
    ///
    /// The 32 bytes must come from a cryptographically secure generator
    /// that the implementation owns (the operating system's): never from a
    /// deterministic source outside tests. With CBC and the zero
    /// initialisation vector a repeated key also reveals equal plaintext
    /// prefixes, so the key is not taken from the caller's
    /// [`Entropy`](crate::env::Entropy), which a test set-up may make
    /// deterministic.
    fn new_session_key(&self) -> Result<SessionKey, CryptoError>;

    /// Encrypts a session key for the owner of `key` (HBCI B.2.2.1,
    /// Abbildung 3; C.1.3.2.5 step 8): the 32 bytes, padded with leading
    /// zero bytes to the length of the modulus ("Pad=Zero"), raw RSA, the
    /// result padded with leading zero bytes to the length of the modulus.
    fn encrypt_session_key(&self, key: &PublicKey, session_key: &SessionKey) -> Result<Vec<u8>, CryptoError>;

    /// Encrypts the data of a message (HBCI B.2.2.1, Abbildung 1): AES-256
    /// in CBC mode with the initialisation vector 0, after the ZKA padding
    /// (`80`, then `00` up to a multiple of 16 bytes; always at least the
    /// `80`).
    fn encrypt(&self, session_key: &SessionKey, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError>;

    /// The inverse of [`Cryptography::encrypt`]. Fails with
    /// [`CryptoError::Failed`], without saying why, on a length that is not
    /// a multiple of 16 or a padding that is not the ZKA padding; the
    /// padding check runs in constant time.
    fn decrypt(&self, session_key: &SessionKey, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError>;
}

/// An RSA private key of RAH-10. The key never leaves its implementation:
/// the core asks it to sign or to decrypt, and it holds the secret.
///
/// `Debug` must not print the key; `Send + Sync`: a medium is shared by the
/// calls of one access.
pub trait PrivateKey: fmt::Debug + Send + Sync {
    /// The public half.
    fn public_key(&self) -> &PublicKey;

    /// Signs `signed` as [`Cryptography::verify`] checks it. The 32 bytes of
    /// the PSS salt come from `entropy`, so that a recorded dialog with a
    /// deterministic entropy source is reproduced byte for byte.
    fn sign(&self, signed: &[u8], entropy: &mut dyn Entropy) -> Result<Vec<u8>, CryptoError>;

    /// Decrypts a session key that was encrypted for this key as
    /// [`Cryptography::encrypt_session_key`] does: raw RSA, then a check in
    /// constant time that all but the last 32 bytes are zero. Fails with
    /// [`CryptoError::Failed`] and nothing else (HBCI B.2.2).
    fn decrypt_session_key(&self, encrypted: &[u8]) -> Result<SessionKey, CryptoError>;
}
