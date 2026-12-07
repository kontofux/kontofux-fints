//! The key file: the medium at rest, protected by a passphrase (crate
//! documentation, "The key file"; HBCI B.2.3: "Es ist zwingend
//! erforderlich, die Daten auf dem Sicherheitsmedium (kryptographisch) zu
//! schützen").

use kontofux_fints::rah::{KeyRole, PrivateKey as _, SignatureId, VerifiedBankKeys};
use kontofux_fints_keys::{KdfParams, KeyFile, KeyFileError, Passphrase};

use crate::support::fixtures::{owner, params, passphrase, rah_bank, ready, user_signing};

/// The bytes of the ready key file.
fn saved() -> Vec<u8> {
    ready().2.to_bytes().unwrap()
}

fn unlock(bytes: &[u8]) -> Result<(), KeyFileError> {
    KeyFile::unlock(bytes, &passphrase()).map(|_| ())
}

#[test]
fn a_key_file_opens_with_its_passphrase_as_it_was_written() {
    let (_, rah, file) = ready();
    let restored = KeyFile::unlock(&file.to_bytes().unwrap(), &passphrase()).unwrap();
    let medium = restored.medium();
    assert_eq!(medium.owner(), file.medium().owner());
    assert_eq!(medium.bank_keys(), Some(rah.bank_keys()));
    assert_eq!(medium.user_key(KeyRole::Signing).public_key(), user_signing().public_key());
    assert_eq!(medium.next_signature_id(), SignatureId::FIRST);
    assert!(!medium.is_locked());
}

#[test]
fn a_wrong_passphrase_is_refused() {
    let wrong = Passphrase::new("Correct horse battery staple".to_owned()).unwrap();
    assert_eq!(KeyFile::unlock(&saved(), &wrong).map(|_| ()), Err(KeyFileError::WrongPassphrase));
}

#[test]
fn an_empty_passphrase_is_refused() {
    assert_eq!(Passphrase::new(String::new()).map(|_| ()), Err(KeyFileError::EmptyPassphrase));
}

#[test]
fn one_key_pair_for_both_roles_is_refused() {
    let verified = VerifiedBankKeys::from_trusted_storage(rah_bank(true).bank_keys());
    let refused = KeyFile::from_keys(owner(), verified, user_signing(), user_signing(), &passphrase(), params());
    assert_eq!(refused.map(|_| ()).err(), Some(KeyFileError::SameKeyPair));
}

#[test]
fn the_header_names_format_derivation_and_cipher() {
    // Format 1: "KFXK", version 1, Argon2id (1) with m, t, p, the salt, then
    // XChaCha20-Poly1305 (1) with its 24-byte nonce.
    let bytes = saved();
    assert_eq!(&bytes[..6], b"KFXK\x01\x01");
    let params = params();
    assert_eq!(bytes[6..10], params.memory_kib().to_be_bytes());
    assert_eq!(bytes[10..14], params.iterations().to_be_bytes());
    assert_eq!(bytes[14..18], params.parallelism().to_be_bytes());
    let salt = usize::from(bytes[18]);
    assert!((16..=64).contains(&salt));
    assert_eq!(bytes[19 + salt], 1, "the AEAD");
}

#[test]
fn a_changed_byte_is_refused_like_a_wrong_passphrase() {
    // The header is associated data, the rest authenticated ciphertext: no
    // change goes unnoticed, and none is told apart from a wrong passphrase.
    let bytes = saved();
    let salt = 19;
    let nonce = 20 + usize::from(bytes[18]);
    let ciphertext = bytes.len() - 1;
    for position in [salt, nonce, nonce + 30, ciphertext] {
        let mut changed = bytes.clone();
        changed[position] ^= 0x01;
        assert_eq!(unlock(&changed), Err(KeyFileError::WrongPassphrase), "byte {position}");
    }
}

#[test]
fn a_changed_parameter_within_the_limits_is_refused_like_a_wrong_passphrase() {
    // The header is associated data: a derivation parameter changed to
    // another allowed value (here one more pass) is noticed, not used.
    let mut bytes = saved();
    bytes[10..14].copy_from_slice(&(KdfParams::MIN_ITERATIONS + 1).to_be_bytes());
    assert_eq!(unlock(&bytes), Err(KeyFileError::WrongPassphrase));
}

#[test]
fn a_shortened_file_is_refused_like_a_wrong_passphrase() {
    // A file cut off while it was written: the tag no longer authenticates.
    let bytes = saved();
    assert_eq!(unlock(&bytes[..bytes.len() - 1]), Err(KeyFileError::WrongPassphrase));
}

#[test]
fn an_unknown_cipher_or_a_salt_of_another_length_is_refused_before_deriving() {
    let mut bytes = saved();
    let aead = 19 + usize::from(bytes[18]);
    bytes[aead] = 2;
    assert_eq!(unlock(&bytes), Err(KeyFileError::UnsupportedParameters), "an unknown AEAD");
    for length in [15, 65] {
        let mut bytes = saved();
        bytes[18] = length;
        assert_eq!(unlock(&bytes), Err(KeyFileError::UnsupportedParameters), "salt of {length} bytes");
    }
}

#[test]
fn foreign_bytes_are_not_a_key_file() {
    for bytes in [&b""[..], b"KFX", b"HBCI\x01\x00", &saved()[..20]] {
        assert_eq!(unlock(bytes), Err(KeyFileError::NotAKeyFile), "{bytes:?}");
    }
}

#[test]
fn a_newer_format_is_refused_by_version() {
    let mut bytes = saved();
    bytes[4] = 2;
    assert_eq!(unlock(&bytes), Err(KeyFileError::UnsupportedVersion(2)));
}

#[test]
fn derivation_parameters_outside_the_limits_are_refused_before_deriving() {
    // Neither unbounded memory (a file as a denial of service) nor a weak
    // derivation (a file talked down) is accepted.
    let cases = [
        (6, (KdfParams::MAX_MEMORY_KIB + 1).to_be_bytes()),
        (6, (KdfParams::MIN_MEMORY_KIB - 1).to_be_bytes()),
        (10, (KdfParams::MAX_ITERATIONS + 1).to_be_bytes()),
        (14, 0u32.to_be_bytes()),
    ];
    for (offset, value) in cases {
        let mut bytes = saved();
        bytes[offset..offset + 4].copy_from_slice(&value);
        assert_eq!(unlock(&bytes), Err(KeyFileError::UnsupportedParameters), "offset {offset}");
    }
    let mut bytes = saved();
    bytes[5] = 2;
    assert_eq!(unlock(&bytes), Err(KeyFileError::UnsupportedParameters), "an unknown derivation");
}

#[test]
fn an_oversized_file_is_refused_before_anything_else() {
    let mut bytes = saved();
    bytes.resize(1024 * 1024 + 1, 0);
    assert_eq!(unlock(&bytes), Err(KeyFileError::TooLarge));
}

#[test]
fn every_write_has_a_fresh_nonce() {
    let (_, _, file) = ready();
    let first = file.to_bytes().unwrap();
    let second = file.to_bytes().unwrap();
    assert_ne!(first, second);
    assert!(unlock(&first).is_ok() && unlock(&second).is_ok());
}

#[test]
fn the_passphrase_can_be_changed() {
    let (_, _, mut file) = ready();
    let new = Passphrase::new("a new passphrase".to_owned()).unwrap();
    file.change_passphrase(&new, params()).unwrap();
    let bytes = file.to_bytes().unwrap();
    assert_eq!(unlock(&bytes), Err(KeyFileError::WrongPassphrase));
    assert!(KeyFile::unlock(&bytes, &new).is_ok());
}

#[test]
fn derivation_parameters_have_limits() {
    assert_eq!(KdfParams::new(1024, 3, 4), Err(KeyFileError::UnsupportedParameters));
    assert_eq!(KdfParams::new(KdfParams::MIN_MEMORY_KIB, 1, 1), Err(KeyFileError::UnsupportedParameters));
    assert_eq!(KdfParams::new(KdfParams::MIN_MEMORY_KIB, 2, 17), Err(KeyFileError::UnsupportedParameters));
    let default = KdfParams::default();
    assert_eq!((default.memory_kib(), default.iterations(), default.parallelism()), (65_536, 3, 4));
}

#[test]
fn secrets_and_identities_are_not_printed() {
    assert_eq!(format!("{:?}", passphrase()), "Passphrase(***)");
    let (_, _, file) = ready();
    let printed = format!("{file:?}");
    assert!(!printed.contains("test-user") && !printed.contains("00000000"), "{printed}");
}

#[test]
fn a_key_file_names_its_owner() {
    // Bound to one user at one bank, like the access state
    // (docs/ARCHITECTURE.md §11): the owner is part of the file.
    let (_, _, file) = ready();
    let restored = KeyFile::unlock(&file.to_bytes().unwrap(), &passphrase()).unwrap();
    assert_eq!(restored.medium().owner().user().as_str(), "test-user");
}

/// The salt and the nonce of a written key file.
fn salt_and_nonce(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let salt_end = 19 + usize::from(bytes[18]);
    (bytes[19..salt_end].to_vec(), bytes[salt_end + 1..salt_end + 25].to_vec())
}

#[test]
fn files_never_repeat_a_salt_or_a_nonce() {
    // XChaCha20-Poly1305 must never see a key and nonce twice: a repeated
    // pair leaks the keystream and Poly1305's key, so that files could be
    // forged (crate documentation, "The key file"). Salt and nonce come
    // from the operating system.
    let rah = rah_bank(true);
    let verified = || kontofux_fints::rah::VerifiedBankKeys::from_trusted_storage(rah.bank_keys());
    let create = || KeyFile::create(owner(), verified(), &passphrase(), params());
    let (first, second) = (create().unwrap(), create().unwrap());
    let writes = [first.to_bytes().unwrap(), first.to_bytes().unwrap(), second.to_bytes().unwrap()];
    let parts: Vec<_> = writes.iter().map(|bytes| salt_and_nonce(bytes)).collect();
    assert_ne!(parts[0].0, parts[2].0, "two files share a salt");
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        assert_ne!(parts[a].1, parts[b].1, "writes {a} and {b} share a nonce");
    }
}

#[test]
fn every_change_of_the_passphrase_gets_a_salt_of_its_own() {
    let (_, _, mut file) = ready();
    let mut salts = Vec::new();
    for _ in 0..2 {
        file.change_passphrase(&passphrase(), params()).unwrap();
        salts.push(salt_and_nonce(&file.to_bytes().unwrap()).0);
    }
    assert_ne!(salts[0], salts[1]);
}

#[test]
fn a_header_cannot_demand_more_memory_than_small_devices_have() {
    // The header is untrusted input: a file asking for 1 GiB would make the
    // reader allocate it (and on a small device be killed for it) before
    // the passphrase is even checked. 256 MiB is the most accepted.
    assert!(KdfParams::new(256 * 1024, KdfParams::MIN_ITERATIONS, 1).is_ok());
    assert_eq!(KdfParams::new(256 * 1024 + 1, KdfParams::MIN_ITERATIONS, 1), Err(KeyFileError::UnsupportedParameters));
    let mut bytes = saved();
    bytes[6..10].copy_from_slice(&(1024 * 1024_u32).to_be_bytes());
    assert_eq!(unlock(&bytes), Err(KeyFileError::UnsupportedParameters), "refused before deriving");
}
