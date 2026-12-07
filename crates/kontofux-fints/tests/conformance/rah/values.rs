//! [HBCI B.3.1, D] The values of RAH-10 key management, and the rules of
//! the security medium [B.2.3, B.3.1.1.2, B.4].

use std::sync::Arc;

use kontofux_fints::rah::{IniLetter, InvalidKey, KeyHash, KeyId, KeyRole, PublicKey, SessionKey, SignatureId};
use kontofux_fints::sca::{Credentials, SecurityMethod};
use kontofux_fints::types::InvalidReason;

use super::crypto;
use crate::support::fixture::now;
use crate::support::rah::{self, BANK_SIGNING, FakeCrypto, KEY_LEN, USER_SIGNING, public_key};

/// The hash value of the example INI letter [HBCI B.3.1.1.2, Abbildung 5],
/// as printed there.
const LETTER: &str = "BF C2 A1 01 7C 65 31 9C 8B 1B D8 26 09 85 E6 1F\n\
                      A9 99 1A 65 17 BF 67 86 17 D8 7C EE DC C3 61 11";

#[test]
fn a_hash_value_reads_as_the_letter_prints_it() {
    // [HBCI B.3.1.1.2, Abbildung 5] 32 bytes as hexadecimal pairs in two
    // lines; the user may type them in either case, with any spacing.
    let hash = KeyHash::parse(LETTER).unwrap();
    assert_eq!(hash.as_bytes()[..4], [0xBF, 0xC2, 0xA1, 0x01]);
    assert_eq!(KeyHash::parse(&LETTER.to_lowercase().replace(' ', "")).unwrap(), hash);
    assert_eq!(
        hash.to_string(),
        "BF C2 A1 01 7C 65 31 9C 8B 1B D8 26 09 85 E6 1F A9 99 1A 65 17 BF 67 86 17 D8 7C EE DC C3 61 11"
    );
}

#[test]
fn a_hash_value_has_exactly_64_hexadecimal_digits() {
    let cases =
        [("BF C2", InvalidReason::WrongLength), (&*LETTER.replace("BF", "BG"), InvalidReason::InvalidCharacter)];
    for (text, reason) in cases {
        assert_eq!(KeyHash::parse(text).unwrap_err().reason(), reason, "{text}");
    }
}

#[test]
fn public_keys_have_2048_to_4096_bits_and_the_exponent_65537() {
    // [HBCI B.3.1.1] e = 2^16 + 1, no leading zero bits in the modulus, at
    // most 4096 bits [B.1.2]; at least 2048 is this library's policy
    // (docs/ARCHITECTURE.md §6.1).
    let modulus = |bits: usize| {
        let mut bytes = vec![0xFF; bits.div_ceil(8)];
        bytes[0] = 0xFF >> ((8 - bits % 8) % 8);
        bytes
    };
    let e = [0x01, 0x00, 0x01];
    assert_eq!(PublicKey::new(&modulus(2047), &e), Err(InvalidKey::Size { bits: 2047 }));
    assert_eq!(PublicKey::new(&modulus(2048), &e).unwrap().bits(), 2048);
    assert_eq!(PublicKey::new(&modulus(4096), &e).unwrap().len(), 512);
    assert_eq!(PublicKey::new(&modulus(4097), &e), Err(InvalidKey::Size { bits: 4097 }));
    assert_eq!(PublicKey::new(&modulus(2048), &[0x03]), Err(InvalidKey::Exponent));
}

#[test]
fn leading_zero_bytes_of_a_public_key_are_dropped() {
    // [HBCI D "Wert für Modulus", "Wert für Exponent"] "Die Kürzung um
    // führende 0-Bytes ist empfehlenswert, aber nicht verbindlich".
    let key = public_key(BANK_SIGNING);
    let padded = [&[0, 0][..], key.modulus()].concat();
    assert_eq!(PublicKey::new(&padded, &[0, 0, 0x01, 0x00, 0x01]).unwrap(), key);
}

#[test]
fn the_hash_value_covers_the_padded_exponent_and_the_modulus() {
    // [HBCI B.3.1.1.2] a) exponent padded with X'00' to the length of the
    // modulus, b) exponent || modulus, c) SHA-256 of that.
    let crypto = FakeCrypto::default();
    let key = public_key(BANK_SIGNING);
    let mut input = vec![0; KEY_LEN - 3];
    input.extend_from_slice(&[0x01, 0x00, 0x01]);
    input.extend_from_slice(key.modulus());
    let expected = KeyHash::from_bytes(kontofux_fints::rah::Cryptography::sha256(&crypto, &input));
    assert_eq!(key.hash(&crypto).unwrap(), expected);
}

#[test]
fn the_ini_letter_shows_the_signing_key_as_abbildung_5_does() {
    // [HBCI B.3.1.1.2, Abbildung 5] the user's signing key: "Exponent und
    // Modulus sind dabei mit führenden Nullen (X'00') auf die reale Länge
    // des Modulus zu ergänzen", 16 pairs a line; the key's name, date
    // TT.MM.JJJJ, time hh:mm, HBCI version 3.0, profile RAH-10, the hash.
    let medium = rah::medium(crypto(), Some(true));
    let letter = IniLetter::new(&medium, now()).unwrap();
    assert_eq!(letter.public_key(), &public_key(USER_SIGNING));
    assert_eq!(letter.key(), KeyId::FIRST);
    assert_eq!(letter.hash(), &public_key(USER_SIGNING).hash(&FakeCrypto::default()).unwrap());
    let zeros = ["00"; 16].join(" ");
    let exponent = letter.exponent_lines();
    assert_eq!(exponent.len(), KEY_LEN / 16);
    assert!(exponent[..15].iter().all(|line| *line == zeros), "{exponent:?}");
    assert_eq!(exponent[15], "00 00 00 00 00 00 00 00 00 00 00 00 00 01 00 01");
    let modulus = letter.modulus_lines();
    assert_eq!(modulus.len(), KEY_LEN / 16);
    assert!(modulus[0].starts_with("C0 01 00 00"), "{modulus:?}");
    assert!(modulus[15].ends_with(" 00 01"), "{modulus:?}");
    let text = letter.to_text();
    let first_line_of_hash = letter.hash().to_string()[..47].to_owned();
    for expected in ["Ini-Brief", "04.12.2026", "12:00", "12345678", "testuser", "3.0", "RAH-10", &first_line_of_hash] {
        assert!(text.contains(expected), "{expected:?} missing in\n{text}");
    }
}

#[test]
fn key_names_reserve_999_for_the_current_key() {
    // [HBCI B.3.1 "Schlüsselnamen"] 999 while no bank key is known;
    // [B.6.2.4] 999 for the current key "dieser Wert reserviert ist und
    // nicht im Rahmen der Versionszählung belegt wird".
    assert!(KeyId::new(999, 1).is_err());
    assert!(KeyId::new(1, 999).is_err());
    assert!(KeyId::new(0, 1).is_err());
    assert!(KeyId::CURRENT.is_current_placeholder());
    assert_eq!(KeyId::FIRST.to_string(), "1:1");
}

#[test]
fn signature_ids_keep_the_synchronisation_value_free() {
    // [Formals C.8] 9999999999999999 is the reserved value of a signature-id
    // synchronisation; [HBCI B.3.1.1.3] the count starts at 1.
    assert!(SignatureId::new(0).is_err());
    assert!(SignatureId::new(SignatureId::SYNCHRONISATION.get()).is_err());
    assert_eq!(SignatureId::new(9_999_999_999_999_998).unwrap().get(), 9_999_999_999_999_998);
    assert_eq!(SignatureId::FIRST.get(), 1);
}

#[test]
fn secrets_and_identities_stay_out_of_debug_output() {
    // [ARCHITECTURE §15] secrets are redacted in `Debug`; personal data too.
    let session = SessionKey::from_bytes([0x42; 32]);
    assert_eq!(format!("{session:?}"), "SessionKey(***)");
    let medium = rah::medium(crypto(), Some(true));
    let printed = format!("{medium:?}");
    assert!(!printed.contains("testuser") && !printed.contains("12345678"), "{printed}");
    assert!(printed.contains("RAH"), "{printed}");
}

#[test]
fn key_credentials_name_rah() {
    let credentials = Credentials::key(Arc::new(rah::medium(crypto(), Some(true))));
    assert_eq!(credentials.method(), SecurityMethod::Rah);
}

#[test]
fn verified_bank_keys_go_onto_the_medium_and_change_its_revision() {
    // [HBCI B.2.3] the medium may hold the bank's public keys.
    let medium = rah::medium(crypto(), None);
    let revision = medium.revision();
    let keys = kontofux_fints::rah::VerifiedBankKeys::from_trusted_storage(rah::bank_keys(true));
    medium.trust_bank_keys(keys);
    assert_eq!(medium.bank_keys(), Some(rah::bank_keys(true)));
    assert_ne!(medium.revision(), revision);
}

#[test]
fn a_new_medium_has_no_staged_keys_and_counts_from_one() {
    let medium = rah::medium(crypto(), Some(true));
    assert!(KeyRole::ALL.iter().all(|role| medium.staged_key(*role).is_none()));
    assert_eq!(medium.next_signature_id(), SignatureId::FIRST);
    assert_eq!(medium.profile().to_string(), "RAH:10");
}

#[test]
fn the_stored_signature_id_keeps_a_reserve_above_the_counter() {
    // [HBCI B.4] the bank refuses an id it has seen, not a gap ("nicht in
    // derselben Reihenfolge eintreffen müssen"; a list of the ids
    // "eingereicht" or "noch nicht eingereicht"): the copy written to disk
    // continues above every id a crashed process may have signed after it.
    let (medium, credentials) = rah::credentials(crypto(), Some(true));
    assert_eq!(medium.signature_id_to_store(), SignatureId::FIRST, "nothing signed, nothing reserved");
    let state = crate::dialogs::synchronised(912);
    let mut entropy = crate::support::fixture::SequenceEntropy::new();
    let env = &mut crate::support::fixture::env(&mut entropy);
    let _signed = kontofux_fints::dialog::Dialog::<kontofux_fints::dialog::Authenticated>::open(
        &crate::support::fixture::setup(),
        &state,
        &credentials,
        env,
    )
    .expect("built");
    assert_eq!(medium.next_signature_id().get(), 2);
    assert_eq!(medium.signature_id_to_store().get(), 2 + 1000);
    let restored = rah::medium(crypto(), Some(true)).with_next_signature_id(medium.signature_id_to_store());
    assert_eq!(restored.next_signature_id().get(), 1002);
}
