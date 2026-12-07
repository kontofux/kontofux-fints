//! A transparent stand-in for the cryptography of RAH-10, so that the
//! protocol of the envelope can be checked byte for byte in the core, which
//! has no cryptography of its own.
//!
//! **Not cryptography.** Every operation keeps the *shape* the
//! specification gives it and nothing of its security: "encryption" is the
//! identity (the ZKA padding is the real implementation's business), the
//! encrypted session key is the key padded with leading zero bytes to the
//! modulus length (the "Pad=Zero" of HBCI B.2.2.1 without the RSA), and a
//! "signature" is the signer's tag, a checksum of the signed bytes and the
//! salt drawn from the entropy, as long as the modulus. Real known-answer
//! tests of the primitives are in `kontofux-fints-keys`.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use kontofux_fints::env::Entropy;
use kontofux_fints::rah::{
    BankKey, BankKeys, CryptoError, Cryptography, KeyId, KeyOwner, PrivateKey, PublicKey, SecurityMedium, SessionKey,
    UserKey, VerifiedBankKeys,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::types::{BankCode, UserId};
use zeroize::Zeroizing;

use super::fixture::{BANK_CODE, USER};

/// The length of every stand-in key, in bytes (2048 bits).
pub const KEY_LEN: usize = 256;
/// The tags of the four keys: the user's signing and encryption key, the
/// bank's encryption and signing key.
pub const USER_SIGNING: u8 = 1;
pub const USER_ENCRYPTION: u8 = 2;
pub const BANK_ENCRYPTION: u8 = 3;
pub const BANK_SIGNING: u8 = 4;
/// The Benutzerkennung of the bank's key names.
pub const BANK_HOLDER: &str = "bankkeys";

/// A public key of 2048 bits that carries `tag` in its second byte.
pub fn public_key(tag: u8) -> PublicKey {
    let mut modulus = vec![0; KEY_LEN];
    modulus[0] = 0xC0;
    modulus[1] = tag;
    modulus[KEY_LEN - 1] = 0x01;
    PublicKey::new(&modulus, &[0x01, 0x00, 0x01]).unwrap()
}

/// The tag of a stand-in public key.
pub fn tag_of(key: &PublicKey) -> u8 {
    key.modulus()[1]
}

/// An order-sensitive checksum, 8 bytes: FNV-1a.
pub fn checksum(data: &[u8]) -> [u8; 8] {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash.to_be_bytes()
}

/// The stand-in signature of `signed` by the key tagged `tag` with `salt`:
/// tag, checksum, salt, zero bytes up to [`KEY_LEN`].
pub fn signature(tag: u8, signed: &[u8], salt: &[u8; 32]) -> Vec<u8> {
    let mut signature = vec![tag];
    signature.extend_from_slice(&checksum(signed));
    signature.extend_from_slice(salt);
    signature.resize(KEY_LEN, 0);
    signature
}

/// The stand-in primitives. Records every input it signs or encrypts.
#[derive(Debug, Default)]
pub struct FakeCrypto {
    /// What [`FakeKey::sign`] signed, in order (shared with the keys).
    pub signed: Arc<Mutex<Vec<Vec<u8>>>>,
    /// How many session keys it made: key `n` is 32 bytes of `0x40 + n`.
    sessions: AtomicU8,
}

impl Cryptography for FakeCrypto {
    /// Not SHA-256: the checksum, four times with a counter byte.
    fn sha256(&self, data: &[u8]) -> [u8; 32] {
        let mut digest = [0; 32];
        for (index, chunk) in digest.chunks_mut(8).enumerate() {
            let mut input = data.to_vec();
            input.push(index as u8);
            chunk.copy_from_slice(&checksum(&input));
        }
        digest
    }

    fn verify(&self, key: &PublicKey, signed: &[u8], signature: &[u8]) -> Result<(), CryptoError> {
        let ours = signature.get(..9).ok_or(CryptoError::Failed)?;
        let mut expected = vec![tag_of(key)];
        expected.extend_from_slice(&checksum(signed));
        if ours == expected.as_slice() && signature.len() == key.len() { Ok(()) } else { Err(CryptoError::Failed) }
    }

    /// Deterministic, so that a recorded exchange replays byte for byte.
    fn new_session_key(&self) -> Result<SessionKey, CryptoError> {
        let made = self.sessions.fetch_add(1, Ordering::Relaxed);
        Ok(SessionKey::from_bytes([0x40u8.wrapping_add(made); SessionKey::LEN]))
    }

    fn encrypt_session_key(&self, key: &PublicKey, session_key: &SessionKey) -> Result<Vec<u8>, CryptoError> {
        let mut encrypted = vec![0; key.len() - SessionKey::LEN];
        encrypted.extend_from_slice(session_key.as_bytes());
        Ok(encrypted)
    }

    fn encrypt(&self, _session_key: &SessionKey, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        Ok(plaintext.to_vec())
    }

    fn decrypt(&self, _session_key: &SessionKey, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        Ok(Zeroizing::new(ciphertext.to_vec()))
    }
}

/// A stand-in private key.
#[derive(Debug)]
pub struct FakeKey {
    tag: u8,
    public: PublicKey,
    signed: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl FakeKey {
    /// The key tagged `tag`, recording into `crypto`'s record.
    pub fn new(tag: u8, crypto: &FakeCrypto) -> Self {
        Self { tag, public: public_key(tag), signed: Arc::clone(&crypto.signed) }
    }
}

impl PrivateKey for FakeKey {
    fn public_key(&self) -> &PublicKey {
        &self.public
    }

    fn sign(&self, signed: &[u8], entropy: &mut dyn Entropy) -> Result<Vec<u8>, CryptoError> {
        let mut salt = [0; 32];
        entropy.fill(&mut salt)?;
        self.signed.lock().unwrap().push(signed.to_vec());
        Ok(signature(self.tag, signed, &salt))
    }

    /// Zero padding, then the last 32 bytes.
    fn decrypt_session_key(&self, encrypted: &[u8]) -> Result<SessionKey, CryptoError> {
        let split = encrypted.len().checked_sub(SessionKey::LEN).ok_or(CryptoError::Failed)?;
        let (padding, key) = encrypted.split_at(split);
        if encrypted.len() != KEY_LEN || padding.iter().any(|byte| *byte != 0) {
            return Err(CryptoError::Failed);
        }
        Ok(SessionKey::from_bytes(key.try_into().unwrap()))
    }
}

/// The bank's keys: encryption key tagged [`BANK_ENCRYPTION`], signing key
/// tagged [`BANK_SIGNING`] if `signs`, both named `1:1`.
pub fn bank_keys(signs: bool) -> BankKeys {
    let holder = UserId::new(BANK_HOLDER).unwrap();
    let encryption = BankKey::new(KeyId::FIRST, holder.clone(), public_key(BANK_ENCRYPTION));
    let signing = signs.then(|| BankKey::new(KeyId::FIRST, holder, public_key(BANK_SIGNING)));
    BankKeys::new(encryption, signing)
}

/// The test user's medium with the stand-in keys, named `1:1`, and the
/// bank's keys if `bank` says so (`Some(signs)`).
pub fn medium(crypto: Arc<FakeCrypto>, bank: Option<bool>) -> SecurityMedium {
    let owner = KeyOwner::new(BankCode::germany(BANK_CODE).unwrap(), UserId::new(USER).unwrap());
    let signing = UserKey::new(KeyId::FIRST, Arc::new(FakeKey::new(USER_SIGNING, &crypto)));
    let encryption = UserKey::new(KeyId::FIRST, Arc::new(FakeKey::new(USER_ENCRYPTION, &crypto)));
    let medium = SecurityMedium::new(owner, crypto, signing, encryption);
    match bank {
        Some(signs) => medium.with_bank_keys(VerifiedBankKeys::from_trusted_storage(bank_keys(signs))),
        None => medium,
    }
}

/// Credentials with [`medium`].
pub fn credentials(crypto: Arc<FakeCrypto>, bank: Option<bool>) -> (Arc<SecurityMedium>, Credentials) {
    let medium = Arc::new(medium(crypto, bank));
    (Arc::clone(&medium), Credentials::key(medium))
}
