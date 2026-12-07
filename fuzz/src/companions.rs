//! The readers of untrusted bytes in the companion crates: the HTTP answer
//! of `kontofux-fints-http`, the key file of `kontofux-fints-keys` (its
//! envelope and its decrypted content), RAH-10's session key and message
//! decryption with a real RSA key, and the record file of
//! `kontofux-fints-store-fs`. The keys are the synthetic ones of
//! `crates/kontofux-fints-keys/tests/vectors/rah`.
//!
//! Each function is one fuzz target's body: it never panics on any input
//! except to report a broken invariant.

use std::sync::{Arc, OnceLock};

use kontofux_fints::rah::{Cryptography as _, KeyOwner, PrivateKey as _, SessionKey, VerifiedBankKeys};
use kontofux_fints_keys::{KdfParams, KeyFile, Passphrase, SoftwareCryptography, SoftwareKey};
use kontofux_fints_testkit::bank::RahBank;
use kontofux_fints_testkit::fixtures;

use crate::Input;

/// A synthetic key of `crates/kontofux-fints-keys/tests/vectors/rah`.
macro_rules! key {
    ($name:literal) => {
        SoftwareKey::from_pkcs8_der(::std::include_bytes!(::std::concat!(
            ::std::env!("CARGO_MANIFEST_DIR"),
            "/../crates/kontofux-fints-keys/tests/vectors/rah/",
            $name,
            ".p8.der"
        )))
        .expect("a vector key")
    };
}

/// `http_response`: the first byte bounds the body (in units of 64 bytes),
/// the rest is what the server sent. The body read is within its bound
/// and never longer than the input.
pub fn http_response(data: &[u8]) {
    let Some((&bound, answer)) = data.split_first() else { return };
    let max_body_len = usize::from(bound) * 64;
    if let Ok(body) = kontofux_fints_http::fuzzing::read_answer(answer, max_body_len) {
        assert!(body.len() <= max_body_len, "a body beyond its bound");
        assert!(body.len() <= answer.len(), "a body longer than the answer");
    }
}

/// `store_record`: a record file that reads is written back into the same
/// bytes.
pub fn store_record(data: &[u8]) {
    if let Some(written) = kontofux_fints_store_fs::fuzzing::record_file(data) {
        assert_eq!(written, data, "a record file that does not write back the same");
    }
}

/// What the key-file target reads. The selector picks one (modulo 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFilePart {
    /// The whole file, with [`KeyFile::unlock`] and the right passphrase.
    File,
    /// The plaintext after decryption: decoded and restored to a medium.
    Content,
}

impl KeyFilePart {
    /// Both parts.
    pub const ALL: [Self; 2] = [Self::File, Self::Content];

    /// The part of a selector.
    pub fn of(selector: u8) -> Self {
        Self::ALL[usize::from(selector) % Self::ALL.len()]
    }

    /// The known-good bytes of the part.
    pub fn base(self) -> &'static [u8] {
        match self {
            Self::File => &golden_key_file().0,
            Self::Content => &golden_key_file().1,
        }
    }

    /// Reads `bytes`; whether they were accepted.
    pub fn read(self, bytes: &[u8]) -> bool {
        match self {
            Self::File => KeyFile::unlock(bytes, &passphrase()).is_ok(),
            Self::Content => kontofux_fints_keys::fuzzing::decode_content(bytes).is_ok(),
        }
    }
}

/// `keyfile`: the selector picks the [`KeyFilePart`].
pub fn key_file(data: &[u8]) {
    let Some(input) = Input::split(data) else { return };
    let part = KeyFilePart::of(input.selector);
    let _accepted = part.read(&input.bytes(part.base()));
}

/// What the RAH-10 cryptography target decrypts. The selector picks one
/// (modulo 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decryption {
    /// An encrypted session key, with the user's private key (raw RSA, the
    /// zero padding checked in constant time).
    SessionKey,
    /// A message, with a fixed session key (AES-256-CBC, ZKA padding).
    Message,
}

impl Decryption {
    /// Both kinds.
    pub const ALL: [Self; 2] = [Self::SessionKey, Self::Message];

    /// The kind of a selector.
    pub fn of(selector: u8) -> Self {
        Self::ALL[usize::from(selector) % Self::ALL.len()]
    }

    /// The known-good ciphertext of the kind.
    pub fn base(self) -> &'static [u8] {
        let golden = golden_ciphertexts();
        match self {
            Self::SessionKey => &golden.0,
            Self::Message => &golden.1,
        }
    }

    /// Decrypts `ciphertext`; whether it was accepted. A message that
    /// decrypts encrypts again into the same ciphertext: the ZKA padding
    /// has one form only.
    pub fn decrypt(self, ciphertext: &[u8]) -> bool {
        match self {
            Self::SessionKey => user_encryption().decrypt_session_key(ciphertext).is_ok(),
            Self::Message => match SoftwareCryptography.decrypt(&session_key(), ciphertext) {
                Ok(plaintext) => {
                    let again = SoftwareCryptography.encrypt(&session_key(), &plaintext).expect("encryption");
                    assert_eq!(again, ciphertext, "a padding that is not the one form");
                    true
                }
                Err(_) => false,
            },
        }
    }
}

/// `rah_crypto`: the selector picks the [`Decryption`].
pub fn rah_crypto(data: &[u8]) {
    let Some(input) = Input::split(data) else { return };
    let kind = Decryption::of(input.selector);
    let _accepted = kind.decrypt(&input.bytes(kind.base()));
}

fn passphrase() -> Passphrase {
    Passphrase::new("fuzzing passphrase".to_owned()).expect("not empty")
}

fn session_key() -> SessionKey {
    SessionKey::from_bytes([7; 32])
}

/// The user's encryption key, which opens the session keys.
fn user_encryption() -> &'static SoftwareKey {
    static KEY: OnceLock<SoftwareKey> = OnceLock::new();
    KEY.get_or_init(|| key!("user-encryption"))
}

/// An encrypted session key and an encrypted message, both valid.
fn golden_ciphertexts() -> &'static (Vec<u8>, Vec<u8>) {
    static GOLDEN: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
    GOLDEN.get_or_init(|| {
        let public = user_encryption().public_key();
        let key = SoftwareCryptography.encrypt_session_key(public, &session_key()).expect("session key");
        let message =
            SoftwareCryptography.encrypt(&session_key(), b"HNHBK:1:3+000000000042+300+0+1'").expect("message");
        (key, message)
    })
}

/// A key file with the vectors' keys and the cheapest derivation, and its
/// plaintext.
fn golden_key_file() -> &'static (Vec<u8>, Vec<u8>) {
    static GOLDEN: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
    GOLDEN.get_or_init(|| {
        let rah = RahBank::new(Arc::new(SoftwareCryptography), Arc::new(key!("bank-encryption")))
            .signing(Arc::new(key!("bank-signing")));
        let bank = VerifiedBankKeys::from_trusted_storage(rah.bank_keys());
        let owner = KeyOwner::new(fixtures::bank_code(), fixtures::user());
        let params = KdfParams::new(KdfParams::MIN_MEMORY_KIB, KdfParams::MIN_ITERATIONS, 1).expect("parameters");
        let file =
            KeyFile::from_keys(owner, bank, key!("user-signing"), key!("user-encryption"), &passphrase(), params)
                .and_then(|file| file.to_bytes())
                .expect("a key file");
        let plaintext = kontofux_fints_keys::fuzzing::plaintext(&file, &passphrase()).expect("it opens");
        (file, plaintext.to_vec())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_good_value_is_accepted() {
        for part in KeyFilePart::ALL {
            assert!(part.read(part.base()), "{part:?}");
        }
        for kind in Decryption::ALL {
            assert!(kind.decrypt(kind.base()), "{kind:?}");
        }
    }

    #[test]
    fn the_readers_hold_their_invariants_on_examples() {
        http_response(b"\x01HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd");
        http_response(b"\x00HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n0\r\n\r\n");
        let mut record = b"HBFS\x01".to_vec();
        record.extend_from_slice(&7u64.to_be_bytes());
        record.extend_from_slice(&3u64.to_be_bytes());
        record.extend_from_slice(b"abc");
        store_record(&record);
        assert!(kontofux_fints_store_fs::fuzzing::record_file(&record).is_some());
        // Damaged values are refused, not accepted.
        assert!(!KeyFilePart::Content.read(&KeyFilePart::Content.base()[1..]));
        assert!(!Decryption::Message.decrypt(&Decryption::Message.base()[1..]));
    }
}
