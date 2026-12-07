//! [HBCI B.5] The RAH-10 envelope of customer messages: [B.5.1] signature
//! head, [B.5.2] signature tail, [B.5.3] encryption head, [B.5.4] encrypted
//! data, in the order of [B.5] (sign, then encrypt), with the values of the
//! profile [B.1.5] and the key names of [B.3.1].

use kontofux_fints::dialog::Dialog;
use kontofux_fints::error::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::state::AccessState;
use kontofux_fints::v3::segment::element::Bin;
use kontofux_fints::v3::segment::security::{
    Compression, EncryptionAlgorithm, HnvskV3, KeyKind, SecurityFunction, SecurityIdentification, SecurityParty,
    SecurityRole,
};

use super::{Sealed, code, crypto, key_name, profile, unseal};
use crate::support::envelope::timestamp;
use crate::support::fixture::{SequenceEntropy, credentials as pin_credentials, env, setup};
use crate::support::rah::{self, KEY_LEN, USER_SIGNING};
use crate::support::segments::system;
use crate::support::wire::assert_wire_eq;

/// The synchronisation request [Formals C.8.1.1] of a fresh access under
/// RAH-10, with the stand-in cryptography, built with entropy 0, 1, 2, …;
/// and how many bytes of entropy it drew.
fn synchronisation_drawing() -> (Sealed, std::sync::Arc<rah::FakeCrypto>, u8) {
    let crypto = crypto();
    let (_, credentials) = rah::credentials(crypto.clone(), Some(true));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::synchronize(&setup(), &AccessState::new(), &credentials, &mut env(&mut entropy)).expect("built");
    (unseal(transmit.request()), crypto, entropy.drawn())
}

/// [`synchronisation_drawing`] without the count.
fn synchronisation() -> (Sealed, std::sync::Arc<rah::FakeCrypto>) {
    let (sealed, crypto, _) = synchronisation_drawing();
    (sealed, crypto)
}

/// The first session key of the stand-in cryptography.
const FIRST_SESSION_KEY: [u8; 32] = [0x40; 32];

#[test]
fn the_message_is_head_encryption_head_encrypted_data_tail() {
    // [Formals B.8] HNHBK, HNVSK (998), HNVSD (999), HNHBS.
    let (sealed, _) = synchronisation();
    assert_eq!(sealed.ids, ["HNHBK", "HNVSK", "HNVSD", "HNHBS"]);
}

#[test]
fn the_encryption_head_has_the_values_of_rah_10() {
    // [HBCI B.5.3] function 4, role 1; [D "Verschlüsselungsalgorithmus"]
    // 2 (OSY) : 2 (CBC) : 14 (AES-256) : encrypted session key : 6 (KYP) :
    // 1 (IVC), no IV value [D "Wert des Algorithmusparameters, IV"]; the
    // bank's encryption key by the name HIISA gave [B.3.1, B.6.1.3];
    // compression 0; no certificate [B.5.3 "N: sonst"]; party 0 while the
    // system id is synchronised [Formals C.8].
    let (sealed, _) = synchronisation();
    let mut key = vec![0; KEY_LEN - 32];
    key.extend_from_slice(&FIRST_SESSION_KEY);
    let expected = HnvskV3 {
        profile: profile(),
        function: SecurityFunction::Encryption,
        role: SecurityRole::Issuer,
        identification: SecurityIdentification { party: SecurityParty::Sender, cid: None, party_id: Some(system("0")) },
        timestamp: timestamp(),
        encryption: EncryptionAlgorithm {
            usage: code(2),
            mode: code(2),
            algorithm: code(14),
            key: Bin::new(key).unwrap(),
            key_kind: code(6),
            iv_kind: code(1),
            iv: None,
        },
        key: key_name(rah::BANK_HOLDER, KeyKind::Encryption, 1, 1),
        compression: Compression::None,
        certificate: None,
    };
    assert_eq!(sealed.hnvsk, expected);
}

#[test]
fn the_session_key_comes_from_the_cryptography_never_from_the_entropy() {
    // [HBCI B.2.2, B.3.1 "Generierung von Nachrichtenschlüsseln"] a fresh
    // 32-byte key per message, padded with leading zeros to the modulus
    // length [B.2.2.1 Abbildung 3]. The key is made by
    // `Cryptography::new_session_key`, so a deterministic `Entropy` cannot
    // make it predictable; the entropy gives the 4 bytes of the control
    // reference and the 32 of the PSS salt, nothing else.
    let (sealed, _, drawn) = synchronisation_drawing();
    let key = sealed.hnvsk.encryption.key.as_bytes();
    assert_eq!(key.len(), KEY_LEN);
    assert!(key[..KEY_LEN - 32].iter().all(|byte| *byte == 0));
    assert_eq!(&key[KEY_LEN - 32..], FIRST_SESSION_KEY);
    assert_eq!(drawn, 36);
}

#[test]
fn the_signature_head_names_the_users_signing_key_and_signature_id() {
    // [HBCI B.5.1] RAH:10, function 2, control reference, area 1 (SHM),
    // role 1 (ISS), party 1 with system id 0 [Formals C.8], signature id 1
    // (the medium's first), security timestamp, 1:6:1 (OHA, SHA-256/SHA-256,
    // IVC), 6:10:19 (OSG, RSA, PSS), the user's signing key 1:1; no
    // certificate ("N: bei RAH-10").
    let (sealed, _) = synchronisation();
    assert_wire_eq(
        sealed.segment("HNSHK").as_bytes(),
        b"HNSHK:2:4+RAH:10+2+66052+1+1+1::0+1+1:20261204:120000+1:6:1+6:10:19+280:12345678:testuser:S:1:1'",
    );
}

#[test]
fn the_signature_covers_head_and_data_but_not_the_tail() {
    // [HBCI B.5] "Signaturkopf und HBCI-Nutzdaten" are signed; [B.5.2] the
    // tail repeats the control reference and carries the signature as
    // "Validierungsresultat", without user-defined signature ("N: bei
    // HBCI"); the PSS salt is entropy bytes 4..36.
    let (sealed, crypto) = synchronisation();
    let signed = sealed.signed_part();
    assert_eq!(*crypto.signed.lock().unwrap(), std::slice::from_ref(&signed));
    let mut tail = b"HNSHA:8:2+66052+@256@".to_vec();
    tail.extend_from_slice(&rah::signature(USER_SIGNING, &signed, &std::array::from_fn(|index| 4 + index as u8)));
    tail.push(b'\'');
    assert_wire_eq(sealed.segment("HNSHA").as_bytes(), &tail);
}

#[test]
fn an_initialisation_asks_for_the_banks_current_keys_and_has_no_tan() {
    // [Formals C.3.1, C.3.1.4] HKISA is mandatory with RAH, one per key of
    // the bank, with the number and version the customer knows [HBCI
    // B.6.1.2]; HKTAN belongs to PIN/TAN only [Formals C.3.1 "s. PINTAN"].
    let (sealed, _) = synchronisation();
    assert_eq!(sealed.inner_ids(), ["HNSHK", "HKIDN", "HKVVB", "HKISA", "HKISA", "HKSYN", "HNSHA"]);
    let isa: Vec<_> = sealed.segments().into_iter().filter(|segment| segment.head().id.as_str() == "HKISA").collect();
    assert_wire_eq(isa[0].as_bytes(), b"HKISA:5:3+2+124+RAH:10+280:12345678:bankkeys:S:1:1'");
    assert_wire_eq(isa[1].as_bytes(), b"HKISA:6:3+2+124+RAH:10+280:12345678:bankkeys:V:1:1'");
}

#[test]
fn each_signed_message_takes_the_next_signature_id() {
    // [HBCI B.4] "Doppeleinreichungskontrolle": a counter per signature
    // key; [D "Sicherheitsreferenznummer"] managed per system id and user
    // for software keys. The medium's revision tells the application to
    // write it back.
    let crypto = crypto();
    let (medium, credentials) = rah::credentials(crypto, Some(true));
    let revision = medium.revision();
    let mut ids = Vec::new();
    for _ in 0..2 {
        let mut entropy = SequenceEntropy::new();
        let transmit =
            Dialog::synchronize(&setup(), &AccessState::new(), &credentials, &mut env(&mut entropy)).expect("built");
        let head = unseal(transmit.request()).segment("HNSHK");
        ids.push(String::from_utf8_lossy(head.as_bytes()).split('+').nth(7).unwrap().to_owned());
    }
    assert_eq!(ids, ["1", "2"]);
    assert_eq!(medium.next_signature_id().get(), 3);
    assert_ne!(medium.revision(), revision);
}

#[test]
fn without_verified_bank_keys_no_message_is_built() {
    // [HBCI B.6.2.3] the customer must hold the bank's encryption key
    // before it can encrypt anything; [B.3.1.1.2] it is verified first.
    let (_, credentials) = rah::credentials(crypto(), None);
    let mut entropy = SequenceEntropy::new();
    let built = Dialog::synchronize(&setup(), &AccessState::new(), &credentials, &mut env(&mut entropy));
    assert!(matches!(built, Err(Error::Security(SecurityError::NoBankKeys))), "{built:?}");
}

#[test]
fn a_locked_medium_signs_nothing() {
    // [HBCI B.3.2] after a lock the keys are invalid until a new first
    // initialisation.
    let medium = std::sync::Arc::new(rah::medium(crypto(), Some(true)).with_locked());
    let credentials = kontofux_fints::sca::Credentials::key(medium);
    let mut entropy = SequenceEntropy::new();
    let built = Dialog::synchronize(&setup(), &AccessState::new(), &credentials, &mut env(&mut entropy));
    assert!(matches!(built, Err(Error::Security(SecurityError::Locked))), "{built:?}");
}

#[test]
fn pin_tan_credentials_keep_the_pin_tan_envelope() {
    // [PINTAN B.9] the PIN/TAN envelope is unchanged by the second
    // mechanism: the same engine call with a PIN writes PIN:1 and no HKISA
    // [Formals C.3.1.4 "N: bei DDV und PIN/TAN"].
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::synchronize(&setup(), &AccessState::new(), &pin_credentials(), &mut env(&mut entropy)).expect("built");
    let request = String::from_utf8_lossy(transmit.request()).into_owned();
    assert!(request.contains("HNVSK:998:3+PIN:1+998+"), "{request}");
    assert!(request.contains("HNSHK:2:4+PIN:1+999+"), "{request}");
    assert!(!request.contains("HKISA"), "{request}");
}
