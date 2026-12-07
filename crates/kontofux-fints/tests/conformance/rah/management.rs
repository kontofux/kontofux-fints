//! [HBCI B.6.2] The key-management messages: the first request of the
//! bank's keys [B.6.2.2], the first submission of the user's keys
//! [B.6.2.3], the key change [B.6.2.1], the lock [B.6.2.4], and the
//! signature-id synchronisation [Formals C.8], with what is signed and
//! encrypted in each [Formals C.1.3, I.2.6 to I.2.8].

use std::sync::Arc;

use kontofux_fints::dialog::{Authenticated, ChangeKeys, Dialog, KeyDone, KeyFlow, Progress, Transmit};
use kontofux_fints::error::SecurityError;
use kontofux_fints::error::{Error, ProtocolError};
use kontofux_fints::rah::{
    KeyHash, KeyId, KeyRole, KeyVerificationError, KeysLocked, LockReason, SecurityMedium, SignatureId, UserKey,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::DialogId;
use kontofux_fints::v3::segment::codec;
use kontofux_fints::v3::segment::element::{Bin, Num};
use kontofux_fints::v3::segment::security::{
    HiisaV3, HksakV3, KeyFunction, KeyKind, KeyMessageRelation, PublicKeyGroup, PublicKeyUsage,
};

use super::{Answer, BankSignature, bank_answer, bank_hnvsk, code, crypto, key_name, profile, unseal};
use crate::dialogs::synchronised;
use crate::support::fixture::{SequenceEntropy, USER, env, setup};
use crate::support::rah::{
    self, BANK_ENCRYPTION, BANK_HOLDER, BANK_SIGNING, FakeCrypto, FakeKey, USER_ENCRYPTION, USER_SIGNING, public_key,
};
use crate::support::segments::decode;
use crate::support::wire::assert_wire_eq;

const SESSION_KEY: [u8; 32] = [0x5A; 32];

/// The outer segment ids of a message.
fn outer_ids(message: &[u8]) -> Vec<String> {
    let (parsed, _) = crate::support::wire::parse(message).unwrap();
    parsed.segments().map(|segment| segment.head().id.as_str().to_owned()).collect()
}

/// The outer segment `index` of a message, as bytes.
fn outer_segment(message: &[u8], index: usize) -> Vec<u8> {
    let (parsed, _) = crate::support::wire::parse(message).unwrap();
    parsed.segment(index).unwrap().as_bytes().to_vec()
}

/// `segment` encoded as number 99, with `{n}` in place of the number.
fn templated(bytes: Vec<u8>) -> Vec<u8> {
    let at = bytes.windows(4).position(|window| window == b":99:").unwrap();
    [&bytes[..at], b":{n}:", &bytes[at + 4..]].concat()
}

/// `Öffentlicher Schlüssel` of a stand-in key [HBCI D]: a signing key with
/// PSS (19), an encryption key with mode 2 [B.1.5].
fn public_key_group(role: KeyRole, tag: u8) -> PublicKeyGroup {
    let (usage, mode) = match role {
        KeyRole::Signing => (PublicKeyUsage::Signing, 19),
        KeyRole::Encryption => (PublicKeyUsage::Encryption, 2),
    };
    PublicKeyGroup {
        usage,
        mode: code(mode),
        algorithm: code(10),
        modulus: Bin::new(public_key(tag).modulus().to_vec()).unwrap(),
        modulus_kind: code(12),
        exponent: Bin::new(vec![0x01, 0x00, 0x01]).unwrap(),
        exponent_kind: code(13),
    }
}

/// The bank's `HIISA` for its key `role`, answering the `HKISA` numbered
/// `reference` of message 1 of dialog `0` [HBCI B.6.1.3].
fn hiisa(role: KeyRole, tag: u8, reference: u16) -> Vec<u8> {
    hiisa_named(role, tag, KeyId::FIRST, reference)
}

/// [`hiisa`] for the bank's key named `id`.
fn hiisa_named(role: KeyRole, tag: u8, id: KeyId, reference: u16) -> Vec<u8> {
    let segment = HiisaV3 {
        relation: KeyMessageRelation::Answer,
        exchange_reference: DialogId::new("0").unwrap(),
        message_reference: Num::new(1).unwrap(),
        function: KeyFunction::StatusNotice,
        key: key_name(BANK_HOLDER, role.kind(), u64::from(id.number()), u64::from(id.version())),
        public_key: public_key_group(role, tag),
        certificate: None,
    };
    templated(codec::to_bytes(&segment, 99, Some(reference)).unwrap())
}

/// The answer to the first key request: in clear text [Formals C.1.3],
/// signed if the bank signs [HBCI B.6.2.2 b)].
fn keys_answer(signs: bool) -> Vec<u8> {
    let mut content = vec![b"HIRMG:{n}:2+0020::Auftrag ausgefuehrt.'".to_vec()];
    match signs {
        true => content.push(hiisa(KeyRole::Signing, BANK_SIGNING, 4)),
        false => content.push(b"HIRMS:{n}:2:4+3300::Keine Signatur von Kreditinstitutsnachrichten.'".to_vec()),
    }
    content.push(hiisa(KeyRole::Encryption, BANK_ENCRYPTION, 5));
    let signature = if signs { BankSignature::By(BANK_SIGNING) } else { BankSignature::None };
    Answer { dialog: "DIALOG0002", number: 1, content, signature, encryption: None }.build()
}

fn request_bank_keys() -> Transmit<kontofux_fints::dialog::FetchKeys> {
    let mut entropy = SequenceEntropy::new();
    Dialog::request_bank_keys(&setup(), &AccessState::new(), &mut env(&mut entropy)).expect("built")
}

fn fetched(signs: bool) -> kontofux_fints::rah::FetchedBankKeys {
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::new();
    match request_bank_keys().receive(&keys_answer(signs), (), &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done.reply.into_value(),
        other => panic!("expected the keys, got {other:?}"),
    }
}

#[test]
fn the_first_key_request_is_neither_signed_nor_encrypted() {
    // [HBCI B.6.2.2 a)] HNHBK, HKIDN as in the anonymous dialog [Formals
    // C.5], HKVVB, HKISA for each key of the bank, HNHBS: "weder signiert
    // noch verschlüsselt" [Formals I.2.6].
    let request = request_bank_keys();
    assert_eq!(outer_ids(request.request()), ["HNHBK", "HKIDN", "HKVVB", "HKISA", "HKISA", "HNHBS"]);
    assert_wire_eq(&outer_segment(request.request(), 1), b"HKIDN:2:2+280:12345678+9999999999+0+0'");
}

#[test]
fn the_first_key_request_names_no_key_and_no_user() {
    // [HBCI B.6.1.2] number and version 999 while no key is known; [B.6.2.2]
    // "für die Benutzerkennung der Standardwert '999'"; the signing key
    // first, then the encryption key; "stets alle Schlüssel eines
    // Sicherheitsprofils anzufordern, auch wenn das Kreditinstitut nicht
    // signiert".
    let request = request_bank_keys();
    assert_wire_eq(&outer_segment(request.request(), 3), b"HKISA:4:3+2+124+RAH:10+280:12345678:999:S:999:999'");
    assert_wire_eq(&outer_segment(request.request(), 4), b"HKISA:5:3+2+124+RAH:10+280:12345678:999:V:999:999'");
}

#[test]
fn the_banks_keys_arrive_untrusted_with_their_names() {
    // [HBCI B.6.1.3] HIISA: name (with the bank's own user id) and key;
    // [B.6.2.2 b)] signed by a bank that signs.
    let fetched = fetched(true);
    assert_eq!(fetched.keys(), &rah::bank_keys(true));
    assert!(fetched.is_signed());
}

#[test]
fn a_bank_that_does_not_sign_delivers_its_encryption_key_only() {
    // [HBCI B.6.2.2 b)] "Falls das Kreditinstitut seine Nachrichten nicht
    // signiert, erhält der Kunde nur den öffentlichen Chiffrierschlüssel";
    // [Codes] 3300.
    let fetched = fetched(false);
    assert_eq!(fetched.keys(), &rah::bank_keys(false));
    assert!(fetched.keys().signing().is_none());
    assert!(!fetched.is_signed());
}

#[test]
fn the_letter_confirms_the_signing_key_of_a_bank_that_signs() {
    // [HBCI B.3.1.1.2 case A] the letter holds the hash of the signing key;
    // the encryption key is authentic through the signature.
    let crypto = FakeCrypto::default();
    let fetched = fetched(true);
    let letter = public_key(BANK_SIGNING).hash(&crypto).unwrap();
    assert_eq!(fetched.hash(&crypto).unwrap(), letter);
    let verified = fetched.verify(&letter, &crypto).expect("verified");
    assert_eq!(verified.keys(), &rah::bank_keys(true));
}

#[test]
fn the_letter_confirms_the_encryption_key_of_a_bank_that_does_not_sign() {
    // [HBCI B.3.1.1.2 case B].
    let crypto = FakeCrypto::default();
    let letter = public_key(BANK_ENCRYPTION).hash(&crypto).unwrap();
    let verified = fetched(false).verify(&letter, &crypto).expect("verified");
    assert_eq!(verified.keys(), &rah::bank_keys(false));
}

#[test]
fn a_hash_value_that_is_not_the_keys_is_refused() {
    // [HBCI B.3.1.1.2] "Bei Übereinstimmung der Hashwerte gelten … als
    // authentisiert" - and only then.
    let crypto = FakeCrypto::default();
    let wrong = KeyHash::from_bytes([0x11; 32]);
    assert_eq!(fetched(true).verify(&wrong, &crypto), Err(KeyVerificationError::HashMismatch));
}

#[test]
fn a_signing_key_in_an_unsigned_answer_is_refused() {
    // [HBCI B.6.2.2 b)] a bank with a signing key "hat auch diese Nachricht
    // zu signieren, um die Authentizität des Chiffrierschlüssels zu
    // sichern": without the signature the encryption key is unproven.
    let crypto = FakeCrypto::default();
    let mut content = vec![b"HIRMG:{n}:2+0020::Auftrag ausgefuehrt.'".to_vec()];
    content.push(hiisa(KeyRole::Signing, BANK_SIGNING, 4));
    content.push(hiisa(KeyRole::Encryption, BANK_ENCRYPTION, 5));
    let answer = Answer { dialog: "DIALOG0002", number: 1, content, signature: BankSignature::None, encryption: None };
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::new();
    let fetched = match request_bank_keys().receive(&answer.build(), (), &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done.reply.into_value(),
        other => panic!("expected the keys, got {other:?}"),
    };
    let letter = public_key(BANK_SIGNING).hash(&crypto).unwrap();
    assert_eq!(fetched.verify(&letter, &crypto), Err(KeyVerificationError::BadSignature));
}

/// The first submission of the stand-in medium's keys on a fresh access.
fn submission(crypto: Arc<FakeCrypto>) -> (Transmit<KeyFlow<kontofux_fints::dialog::SubmitKeys>>, Credentials) {
    let (_, credentials) = rah::credentials(crypto, Some(true));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::submit_keys(&setup(), &AccessState::new(), &credentials, &mut env(&mut entropy)).expect("built");
    (transmit, credentials)
}

#[test]
fn the_first_submission_carries_both_public_keys_signed_and_encrypted() {
    // [HBCI B.6.2.3 a)] HNHBK, HNSHK, HKIDN, HKSAK (2-3), HNSHA, HNHBS,
    // "signiert und verschlüsselt", in place of a dialog initialisation;
    // [B.6.1.1] HKSAK 2:112:RAH:10, the key's name and the key.
    let (transmit, _) = submission(crypto());
    let sealed = unseal(transmit.request());
    assert_eq!(sealed.inner_ids(), ["HNSHK", "HKIDN", "HKSAK", "HKSAK", "HNSHA"]);
    let hksak: Vec<HksakV3> = sealed
        .segments()
        .iter()
        .filter(|segment| segment.head().id.as_str() == "HKSAK")
        .map(|segment| decode::<HksakV3>(segment.as_bytes()).unwrap().segment)
        .collect();
    let expected = |role: KeyRole, tag: u8| HksakV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::Replacement,
        profile: profile(),
        key: key_name(USER, role.kind(), 1, 1),
        public_key: public_key_group(role, tag),
        certificate: None,
    };
    assert_eq!(hksak, [expected(KeyRole::Signing, USER_SIGNING), expected(KeyRole::Encryption, USER_ENCRYPTION)]);
}

#[test]
fn the_first_submission_names_system_id_zero_before_a_synchronisation() {
    // [HBCI B.6.2.3 a)] "Falls zu diesem Zeitpunkt noch keine
    // Synchronisierung durchgeführt wurde, ist als Kundensystem-ID der Wert
    // '0' einzustellen".
    let (transmit, _) = submission(crypto());
    let sealed = unseal(transmit.request());
    assert_wire_eq(sealed.segment("HKIDN").as_bytes(), b"HKIDN:3:2+280:12345678+testuser+0+1'");
}

/// Sends the submission and receives the bank's answer with `codes`.
fn submitted(codes: &[&str]) -> (KeyDone<kontofux_fints::dialog::SubmitKeys>, Credentials) {
    let (transmit, credentials) = submission(crypto());
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::new();
    let answer = bank_answer(codes, BankSignature::By(BANK_SIGNING), bank_hnvsk(1, &SESSION_KEY));
    match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => (done, credentials),
        other => panic!("expected the bank's answer, got {other:?}"),
    }
}

#[test]
fn the_bank_says_whether_it_needs_the_ini_letter() {
    // [HBCI B.3.1.1.2 step 3] 3310 "Ini-Brief erforderlich", 3320 not;
    // [B.6.2.3 b)] 0010 received, 0020 activated.
    let (done, _) = submitted(&[
        "HIRMG:{n}:2+0010::Nachricht entgegengenommen.'",
        "HIRMS:{n}:2:3+3310::Ini-Brief erforderlich.+0010::Oeffentlicher Schluessel wurde entgegengenommen.'",
    ]);
    assert_eq!(done.reply.value().letter_required, Some(true));
    assert!(!done.reply.value().activated);
}

#[test]
fn the_dialog_end_after_the_submission_is_encrypted_but_not_signed() {
    // [HBCI B.6.2.3 a)] "Die Dialogendenachricht ist nicht zu signieren, da
    // der übermittelte Kundenschlüssel … noch nicht freigeschaltet ist";
    // [Formals I.2.7] HNVSK and HNVSD, no HNSHK.
    let (done, credentials) = submitted(&["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'"]);
    let mut entropy = SequenceEntropy::new();
    let end = done.dialog.end(&credentials, &mut env(&mut entropy)).expect("built");
    let sealed = unseal(end.request());
    assert_eq!(sealed.inner_ids(), ["HKEND"]);
}

/// An open dialog under RAH-10 with `medium`, after a login.
fn open_dialog(medium: &Arc<SecurityMedium>) -> (Dialog<Authenticated>, AccessState) {
    let mut state = synchronised(912);
    let credentials = Credentials::key(Arc::clone(medium));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(opened)) => (opened.dialog, state),
        other => panic!("expected an open dialog, got {other:?}"),
    }
}

/// The stand-in medium with new keys `1:2` staged for both roles, tagged 5
/// (signing) and 6 (encryption).
pub(super) fn medium_with_staged_keys(crypto: &Arc<FakeCrypto>) -> Arc<SecurityMedium> {
    let medium = Arc::new(rah::medium(Arc::clone(crypto), Some(true)));
    let new = KeyId::new(1, 2).unwrap();
    medium.stage_key(KeyRole::Signing, UserKey::new(new, Arc::new(FakeKey::new(5, crypto)))).expect("staged");
    medium.stage_key(KeyRole::Encryption, UserKey::new(new, Arc::new(FakeKey::new(6, crypto)))).expect("staged");
    medium
}

#[test]
fn a_staged_key_must_be_newer_than_the_current_one() {
    // [HBCI B.6.2.1] "Es ist darauf zu achten, dass die Version des neuen
    // Schlüssels höher ist als die des alten Schlüssels."
    let crypto = crypto();
    let medium = rah::medium(Arc::clone(&crypto), Some(true));
    let same = UserKey::new(KeyId::FIRST, Arc::new(FakeKey::new(5, &crypto)));
    assert_eq!(medium.stage_key(KeyRole::Signing, same), Err(kontofux_fints::rah::MediumError::NotANewerKey));
}

#[test]
fn a_key_change_sends_the_staged_keys_signed_with_the_current_key() {
    // [HBCI B.6.2.1 a)] HNSHK, HKSAK (1..3), HNSHA in a dialog: "mit dem
    // alten Signierschlüssel signiert".
    let crypto = crypto();
    let medium = medium_with_staged_keys(&crypto);
    let (dialog, state) = open_dialog(&medium);
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut entropy = SequenceEntropy::new();
    let transmit = dialog.change_keys(&state, &credentials, &mut env(&mut entropy)).expect("built");
    let sealed = unseal(transmit.request());
    assert_eq!(sealed.inner_ids(), ["HNSHK", "HKSAK", "HKSAK", "HNSHA"]);
    assert!(String::from_utf8_lossy(sealed.segment("HNSHK").as_bytes()).ends_with(":S:1:1'"));
    let new_signing = decode::<HksakV3>(sealed.segment("HKSAK").as_bytes()).unwrap().segment;
    assert_eq!(new_signing.key, key_name(USER, KeyKind::Signing, 1, 2));
}

#[test]
fn a_key_change_without_staged_keys_is_refused_before_sending() {
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    let (dialog, state) = open_dialog(&medium);
    let credentials = Credentials::key(medium);
    let mut entropy = SequenceEntropy::new();
    let refused = dialog.change_keys(&state, &credentials, &mut env(&mut entropy)).expect_err("refused");
    let (_dialog, error) = refused.into_parts();
    assert!(
        matches!(error, Error::Security(SecurityError::Medium(kontofux_fints::rah::MediumError::NothingStaged))),
        "{error:?}"
    );
}

#[test]
fn the_confirmed_key_change_makes_the_new_keys_current() {
    // [HBCI B.3.1.1.3] the bank uses the new key "ab sofort (d. h. bereits
    // in der Antwortnachricht)"; the signature id restarts at 1.
    let crypto = crypto();
    let medium = medium_with_staged_keys(&crypto);
    let (dialog, mut state) = open_dialog(&medium);
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut entropy = SequenceEntropy::new();
    let transmit = dialog.change_keys(&state, &credentials, &mut env(&mut entropy)).expect("built");
    let content = vec![
        b"HIRMG:{n}:2+0010::Nachricht entgegengenommen.'".to_vec(),
        b"HIRMS:{n}:2:3+0020::Oeffentlicher Schluessel wurde geaendert.'".to_vec(),
    ];
    let answer = Answer {
        dialog: "DIALOG0002",
        number: 2,
        content,
        signature: BankSignature::By(BANK_SIGNING),
        encryption: Some(bank_hnvsk(2, &SESSION_KEY)),
    };
    let done = match transmit.receive(&answer.build(), &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done,
        other => panic!("expected the bank's confirmation, got {other:?}"),
    };
    assert_eq!(done.reply.value().roles, [KeyRole::Signing, KeyRole::Encryption]);
    assert_eq!(medium.user_key(KeyRole::Signing).id(), KeyId::new(1, 2).unwrap());
    assert_eq!(medium.next_signature_id().get(), 1);
    assert!(medium.staged_key(KeyRole::Signing).is_none());
}

/// A key change of `medium` in an open dialog, answered with `codes`
/// signed and encrypted by the bank: what the engine makes of it.
fn change_answered(medium: &Arc<SecurityMedium>, codes: &[&[u8]]) -> Result<Progress<KeyFlow<ChangeKeys>>, Error> {
    let (dialog, mut state) = open_dialog(medium);
    let credentials = Credentials::key(Arc::clone(medium));
    let mut entropy = SequenceEntropy::new();
    let transmit = dialog.change_keys(&state, &credentials, &mut env(&mut entropy)).expect("built");
    let content = codes.iter().map(|code| code.to_vec()).collect();
    let answer = Answer {
        dialog: "DIALOG0002",
        number: 2,
        content,
        signature: BankSignature::By(BANK_SIGNING),
        encryption: Some(bank_hnvsk(2, &SESSION_KEY)),
    };
    transmit.receive(&answer.build(), &credentials, &mut state, &mut env(&mut entropy))
}

#[test]
fn a_key_change_without_the_banks_success_code_keeps_the_keys_staged() {
    // A warning is no confirmation; committing on it would
    // lock the user out if the bank did not take the keys.
    let crypto = crypto();
    let medium = medium_with_staged_keys(&crypto);
    let codes: [&[u8]; 2] = [b"HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", b"HIRMS:{n}:2:3+3905::Hinweis.'"];
    let result = change_answered(&medium, &codes);
    assert!(matches!(result, Err(Error::Protocol(ProtocolError::Undecided(_)))), "{result:?}");
    assert_eq!(medium.user_key(KeyRole::Signing).id(), KeyId::FIRST);
    assert!(medium.staged_key(KeyRole::Signing).is_some(), "still staged for probe_key_change");
}

#[test]
fn a_change_of_the_encryption_key_alone_keeps_the_signature_counter() {
    // [HBCI B.4] the list of signature ids is kept "je
    // Signaturschlüsselpaar"; the signing key did not change.
    let crypto = crypto();
    let medium = Arc::new(rah::medium(Arc::clone(&crypto), Some(true)));
    let new = KeyId::new(1, 2).unwrap();
    medium.stage_key(KeyRole::Encryption, UserKey::new(new, Arc::new(FakeKey::new(6, &crypto)))).expect("staged");
    let codes: [&[u8]; 2] =
        [b"HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", b"HIRMS:{n}:2:3+0020::Schluessel geaendert.'"];
    let before = {
        let result = change_answered(&medium, &codes);
        assert!(matches!(result, Ok(Progress::Done(_))), "{result:?}");
        medium.next_signature_id().get()
    };
    assert_eq!(medium.user_key(KeyRole::Encryption).id(), new);
    assert!(before > 1, "the counter of the unchanged signing key goes on, at {before}");
}

#[test]
fn a_lock_names_the_signing_key_and_the_reason() {
    // [HBCI B.6.1.4] HKSSP 2:130:RAH:10, the signing key "unabhängig davon,
    // dass grundsätzlich immer sowohl Signier- als auch Chiffrierschlüssel
    // gesperrt werden", Sperrenkennzeichen 501; [B.6.2.4 a)] signed.
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    let (dialog, state) = open_dialog(&medium);
    let credentials = Credentials::key(medium);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        dialog.lock_keys(LockReason::SuspectedCompromise, &state, &credentials, &mut env(&mut entropy)).expect("built");
    let sealed = unseal(transmit.request());
    assert_eq!(sealed.inner_ids(), ["HNSHK", "HKSSP", "HNSHA"]);
    assert_wire_eq(sealed.segment("HKSSP").as_bytes(), b"HKSSP:3:3+2+130+RAH:10+280:12345678:testuser:S:1:1+501'");
}

#[test]
fn the_lock_is_confirmed_signed_in_clear_text_and_the_medium_stops_signing() {
    // [HBCI B.6.2.4] "die Antwortnachricht … des Kreditinstituts nicht
    // chiffriert, aber signiert"; [B.6.1.5] HISSP; [B.3.2] the keys are
    // locked.
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    let (dialog, mut state) = open_dialog(&medium);
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        dialog.lock_keys(LockReason::SuspectedCompromise, &state, &credentials, &mut env(&mut entropy)).expect("built");
    let content = vec![
        b"HIRMG:{n}:2+0010::Nachricht entgegengenommen.'".to_vec(),
        b"HIRMS:{n}:2:3+0020::Schluessel wurde erfolgreich gesperrt.'".to_vec(),
        b"HISSP:{n}:3:3+1+DIALOG0002+2+231+280:12345678:testuser:S:1:1+501+6:20261204:120000'".to_vec(),
    ];
    let answer = Answer {
        dialog: "DIALOG0002",
        number: 2,
        content,
        signature: BankSignature::By(BANK_SIGNING),
        encryption: None,
    };
    let done = match transmit.receive(&answer.build(), &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done,
        other => panic!("expected the bank's confirmation, got {other:?}"),
    };
    let expected_reason = LockReason::SuspectedCompromise;
    let KeysLocked { reason, effective, .. } = done.reply.into_value();
    assert_eq!((reason, effective.is_some()), (expected_reason, true));
    assert!(medium.is_locked());
}

#[test]
fn a_signature_id_synchronisation_carries_the_reserved_id() {
    // [Formals C.8] "ist in diesem Fall als Signatur-ID der reservierte Wert
    // '9999999999999999' zu verwenden … Der aktuelle Wert der Signatur-ID
    // bleibt von dieser Belegung unberührt"; HKSYN mode 2.
    let crypto = crypto();
    let (medium, credentials) = rah::credentials(crypto, Some(true));
    let state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::synchronize_signature_id(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let sealed = unseal(transmit.request());
    let head = String::from_utf8_lossy(sealed.segment("HNSHK").as_bytes()).into_owned();
    assert_eq!(head.split('+').nth(7), Some("9999999999999999"), "{head}");
    assert!(String::from_utf8_lossy(sealed.segment("HKSYN").as_bytes()).ends_with("+2'"));
    assert_eq!(medium.next_signature_id().get(), 1);
}

/// A signature-id synchronisation with `medium` whose answer reports
/// `highest` [Formals C.8.2.2, HISYN element 4]; the id the reply carries.
fn synchronise_signature_id(medium: &Arc<SecurityMedium>, highest: u64) -> Option<u64> {
    let credentials = Credentials::key(Arc::clone(medium));
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::synchronize_signature_id(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let hisyn = format!("HISYN:{{n}}:4:7+++{highest}'");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", &hisyn],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done.reply.value().map(SignatureId::get),
        other => panic!("expected the signature id, got {other:?}"),
    }
}

#[test]
fn the_banks_highest_signature_id_raises_the_counter_above_it() {
    // [Formals C.8] "Für zukünftige Signaturen ist dann der höchste aller
    // zurückgemeldeten Werte inkrementiert um 1 zu verwenden"; [C.8.2.2]
    // HISYN element 4.
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    assert_eq!(synchronise_signature_id(&medium, 42), Some(42));
    assert_eq!(medium.next_signature_id().get(), 43);
}

#[test]
fn a_bank_that_has_seen_no_signature_id_reports_zero() {
    // [Formals C.8.2.2] HISYN element 4 is `num ..16`: a bank that has seen
    // no signature of the key yet reports 0, and "der höchste … inkrementiert
    // um 1" is the first id, 1 [HBCI B.3.1.1.3: "Bei einer Schlüsseländerung
    // wird die Signatur-ID auf 1 zurückgesetzt"]. Not a missing value.
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    assert_eq!(synchronise_signature_id(&medium, 0), None);
    assert_eq!(medium.next_signature_id(), SignatureId::FIRST);
}

#[test]
fn a_lower_highest_signature_id_never_lowers_the_counter() {
    // [HBCI B.4] signature ids need not reach the bank in order ("offline
    // … generiert"), so ids between the bank's highest and the medium's
    // counter may be signed already; [Formals C.8] the synchronisation is
    // there to prevent double submissions, not to cause them. The counter
    // only rises (SecurityMedium: "raises the counter above it").
    let medium = Arc::new(rah::medium(crypto(), Some(true)).with_next_signature_id(SignatureId::new(50).unwrap()));
    assert_eq!(synchronise_signature_id(&medium, 42), Some(42));
    assert_eq!(medium.next_signature_id().get(), 50);
}

/// A login with a medium whose bank signs if `signs`, answered with the
/// bank's new encryption key `1:2` (tagged 7) in `HIISA` [HBCI B.3.1.1.3
/// "Routinemäßige Schlüsseländerung des Kreditinstituts"; Formals C.3.2],
/// signed with the trusted signing key if the bank signs.
fn login_announcing_a_new_bank_key(signs: bool) -> Arc<SecurityMedium> {
    let medium = Arc::new(rah::medium(crypto(), Some(signs)));
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let content = vec![
        b"HIRMG:{n}:2+0010::Nachricht entgegengenommen.'".to_vec(),
        hiisa_named(KeyRole::Encryption, NEW_BANK_ENCRYPTION, KeyId::new(1, 2).unwrap(), 6),
    ];
    let signature = if signs { BankSignature::By(BANK_SIGNING) } else { BankSignature::None };
    let answer =
        Answer { dialog: "DIALOG0002", number: 1, content, signature, encryption: Some(bank_hnvsk(1, &SESSION_KEY)) };
    match transmit.receive(&answer.build(), &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(_)) => medium,
        other => panic!("expected an open dialog, got {other:?}"),
    }
}

/// The tag of the bank's new encryption key.
const NEW_BANK_ENCRYPTION: u8 = 7;

#[test]
fn a_new_bank_key_in_an_answer_signed_with_the_trusted_key_is_adopted() {
    // [HBCI B.3.1.1.3] "Falls das Kreditinstitut über aktuellere öffentliche
    // Schlüssel verfügt, werden diese in der Kreditinstitutsnachricht
    // mitübertragen … Die neuen Schlüssel gelten ab sofort"; the answer
    // signed with the old, trusted signing key authenticates them
    // (docs/ARCHITECTURE.md §6.1). The medium changes, so it is written back.
    let medium = login_announcing_a_new_bank_key(true);
    let keys = medium.bank_keys().expect("bank keys");
    assert_eq!(keys.encryption().id(), KeyId::new(1, 2).unwrap());
    assert_eq!(rah::tag_of(keys.encryption().key()), NEW_BANK_ENCRYPTION);
    assert_eq!(keys.signing(), rah::bank_keys(true).signing(), "the signing key stays");
}

#[test]
fn a_new_bank_key_in_an_unsigned_answer_is_not_adopted() {
    // [HBCI B.4] a bank without signing key answers unsigned: nothing
    // authenticates a key in its answer (anyone can encrypt for the user's
    // public key), so it waits for the user and the bank's letter
    // (docs/ARCHITECTURE.md §6.1); the dialog itself goes on.
    let medium = login_announcing_a_new_bank_key(false);
    assert_eq!(medium.bank_keys(), Some(rah::bank_keys(false)));
}
