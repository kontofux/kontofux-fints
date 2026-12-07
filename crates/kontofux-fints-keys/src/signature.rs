//! Signatures of RAH-10 (HBCI B.1.5, B.2.1.2): RSASSA-PSS with MGF1 and
//! SHA-256, salt length 32, over the SHA-256 hash of the signed data
//! ("SHA-256 / SHA-256", HBCI D "Hashalgorithmus, kodiert" value 6).

use kontofux_fints::env::{Entropy, EntropyError};
use kontofux_fints::rah::{CryptoError, PublicKey};
use rsa::{BoxedUint, Pss};
use sha2::{Digest, Sha256};

use crate::rng::SaltThenBlinding;

/// The hash PSS signs: RAH-10 hashes the signed data once ("Hashwert"), and
/// PSS hashes that message again (RFC 8017 9.1.1 step 2), so the value PSS
/// works on is SHA-256 of SHA-256 of the data.
fn message_hash(signed: &[u8]) -> [u8; 32] {
    Sha256::digest(Sha256::digest(signed)).into()
}

/// The PSS parameters of RAH-10: SHA-256, MGF1-SHA-256, salt length 32.
fn scheme() -> Pss<Sha256> {
    Pss::new_with_salt(SaltThenBlinding::SALT_LEN)
}

/// Signs `signed` with `key`; the salt comes from `entropy`, the blinding
/// of the private-key operation from the operating system.
pub(crate) fn sign(key: &rsa::PrivateKey, signed: &[u8], entropy: &mut dyn Entropy) -> Result<Vec<u8>, CryptoError> {
    let mut rng = SaltThenBlinding::new(entropy)?;
    key.sign_with_rng(&mut rng, scheme(), &message_hash(signed)).map_err(from_rsa)
}

/// Checks a signature of `signed` made with the private half of `key`. The
/// signature must be exactly as long as the modulus (HBCI D
/// "Validierungsresultat"); every failure is the same [`CryptoError::Failed`].
pub(crate) fn verify(key: &PublicKey, signed: &[u8], signature: &[u8]) -> Result<(), CryptoError> {
    to_rsa(key)?.verify(scheme(), &message_hash(signed), signature).map_err(|_| CryptoError::Failed)
}

/// The public key as `rsa` takes it. [`PublicKey`] admits only what RAH-10
/// allows, which `rsa`'s own checks accept as well.
pub(crate) fn to_rsa(key: &PublicKey) -> Result<rsa::PublicKey, CryptoError> {
    let modulus = BoxedUint::from_be_slice_vartime(key.modulus());
    let exponent = BoxedUint::from_be_slice_vartime(key.exponent());
    rsa::PublicKey::new(modulus, exponent).map_err(|_| CryptoError::Failed)
}

/// An error of `rsa` as the trait reports it: a failed random number
/// generator is an entropy failure, everything else fails without detail.
pub(crate) fn from_rsa(error: rsa::Error) -> CryptoError {
    match error {
        rsa::Error::Rng => CryptoError::Entropy(EntropyError),
        _ => CryptoError::Failed,
    }
}
