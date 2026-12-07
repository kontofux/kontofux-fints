//! [HBCI B.2.2.1 Abbildung 3, C.1.3.2.5 step 8] The session key of RAH-10:
//! 32 bytes, padded with leading zero bytes to the modulus length
//! ("Pad=Zero"), raw RSA, the result padded to the modulus length.

use kontofux_fints::rah::{CryptoError, Cryptography, PrivateKey, SessionKey};

use crate::support::{crypto, hex, key, public};

fn session_key() -> SessionKey {
    SessionKey::from_bytes(hex(vector!("session.key.hex")).try_into().unwrap())
}

#[test]
fn the_encryption_is_the_one_openssl_computed() {
    // Raw RSA is deterministic: the vector is the answer.
    let encrypted = crypto().encrypt_session_key(&public(vector!("bank-encryption.modulus.hex")), &session_key());
    assert_eq!(encrypted.unwrap(), hex(vector!("session.enc.hex")));
}

#[test]
fn an_encryption_below_the_modulus_length_keeps_its_leading_zero_byte() {
    // [HBCI C.1.3.2.5 step 8] "Das Ergebnis wird mit führenden Nullbits auf
    // die Schlüssellänge erweitert": a raw RSA result shorter than the
    // modulus (about one session key in 256) is still sent as 256 bytes, and
    // decrypts.
    let session = SessionKey::from_bytes(hex(vector!("session.lead0.key.hex")).try_into().unwrap());
    let expected = hex(vector!("session.lead0.enc.hex"));
    assert_eq!(expected[0], 0);
    let encrypted = crypto().encrypt_session_key(&public(vector!("bank-encryption.modulus.hex")), &session);
    assert_eq!(encrypted.unwrap(), expected);
    let decrypted = key(vector!("bank-encryption.p8.der")).decrypt_session_key(&expected);
    assert_eq!(decrypted.unwrap().as_bytes(), session.as_bytes());
}

#[test]
fn the_private_key_decrypts_what_openssl_encrypted() {
    let decrypted = key(vector!("bank-encryption.p8.der")).decrypt_session_key(&hex(vector!("session.enc.hex")));
    assert_eq!(decrypted.unwrap().as_bytes(), session_key().as_bytes());
}

#[test]
fn another_private_key_fails_without_detail() {
    // [HBCI B.2.2] "keine weiteren Details": the padding check is the only
    // answer.
    let decrypted = key(vector!("user-encryption.p8.der")).decrypt_session_key(&hex(vector!("session.enc.hex")));
    assert_eq!(decrypted.map(|_| ()), Err(CryptoError::Failed));
}

#[test]
fn an_encrypted_key_of_the_wrong_length_fails() {
    let encrypted = hex(vector!("session.enc.hex"));
    let decrypted = key(vector!("bank-encryption.p8.der")).decrypt_session_key(&encrypted[1..]);
    assert_eq!(decrypted.map(|_| ()), Err(CryptoError::Failed));
}

#[test]
fn a_value_beyond_the_modulus_fails() {
    let decrypted = key(vector!("bank-encryption.p8.der")).decrypt_session_key(&[0xFF; 256]);
    assert_eq!(decrypted.map(|_| ()), Err(CryptoError::Failed));
}

#[test]
fn encrypting_and_decrypting_round_trips() {
    let bank = key(vector!("bank-encryption.p8.der"));
    let key = SessionKey::from_bytes([0xA5; 32]);
    let encrypted = crypto().encrypt_session_key(bank.public_key(), &key).unwrap();
    assert_eq!(encrypted.len(), 256);
    assert_eq!(bank.decrypt_session_key(&encrypted).unwrap().as_bytes(), key.as_bytes());
}

#[test]
fn every_session_key_is_new() {
    // [HBCI B.3.1 "Generierung von Nachrichtenschlüsseln"] a fresh key per
    // message, from the operating system, not from the
    // caller's entropy.
    let (first, second) = (crypto().new_session_key().unwrap(), crypto().new_session_key().unwrap());
    assert_ne!(first.as_bytes(), second.as_bytes());
    assert_ne!(first.as_bytes(), &[0; 32]);
}
