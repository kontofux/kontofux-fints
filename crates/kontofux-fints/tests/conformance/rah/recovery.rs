//! [HBCI B.3.1.1.3, B.4, B.6.2; Formals C.8, I.2.7, I.2.8] What a key
//! dialog does where it leaves the ordinary path: the bank cannot decrypt
//! (9030), a signature id is used twice, and how the dialogs of key
//! management end.

use std::sync::Arc;

use kontofux_fints::dialog::{Authenticated, Dialog, Progress};
use kontofux_fints::error::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::rah::LockReason;
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::AccessState;

use super::{Answer, BankSignature, bank_answer, bank_hnvsk, crypto, unseal};
use crate::dialogs::synchronised;
use crate::support::fixture::{SequenceEntropy, env, setup};
use crate::support::rah::{self, BANK_SIGNING};

const SESSION_KEY: [u8; 32] = [0x5A; 32];

/// The answer to a login of a medium whose bank signs.
fn login(answer: &[u8]) -> Result<Progress<kontofux_fints::dialog::Open<Authenticated>>, Error> {
    let mut state = synchronised(912);
    let (_, credentials) = rah::credentials(crypto(), Some(true));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    transmit.receive(answer, &credentials, &mut state, &mut env(&mut entropy))
}

#[test]
fn a_message_the_bank_could_not_decrypt_says_its_keys_changed() {
    // [HBCI B.3.1.1.3] "Für den Fall, dass der alte Kreditinstitutsschlüssel
    // nicht mehr zur Verfügung steht … wird dem Kunden … der
    // Rückmeldungscode '9030' … gesendet. … Daraufhin sollte das
    // Kundenprodukt … die neuen Kreditinstitutsschlüssel anfordern"; the
    // bank cannot encrypt for a message it could not read, so it answers in
    // clear text.
    let content = vec![b"HIRMG:{n}:2+9800::Dialog abgebrochen.+9030::Fehler bei Entschluesselung.'".to_vec()];
    let signature = BankSignature::By(BANK_SIGNING);
    let answer = Answer { dialog: "DIALOG0002", number: 1, content, signature, encryption: None }.build();
    let error = login(&answer).expect_err("refused");
    assert!(matches!(error, Error::Security(SecurityError::BankKeysOutdated)), "{error:?}");
}

#[test]
fn a_reused_signature_id_is_a_rejection_of_the_message() {
    // [HBCI B.4 "Doppeleinreichungskontrolle"; Codes 3390 "Doppeleinreichung
    // Signatur-ID", 9390] the bank refuses the message for its signature id:
    // nothing of it was executed, and a signature-id synchronisation
    // repairs the medium [Formals C.8].
    let answer = bank_answer(
        &["HIRMG:{n}:2+9800::Dialog abgebrochen.+3390::Doppeleinreichung Signatur-ID 1:1'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    match login(&answer) {
        Err(Error::Rejected(rejection)) => assert!(rejection.dialog_ended()),
        other => panic!("expected a rejection, got {other:?}"),
    }
}

/// The dialog of a first submission, after the bank's answer, and the
/// medium.
fn after_submission() -> (Dialog<Authenticated>, Credentials, Arc<kontofux_fints::rah::SecurityMedium>) {
    let (medium, credentials) = rah::credentials(crypto(), Some(true));
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::new();
    let transmit = Dialog::submit_keys(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => (done.dialog, credentials, medium),
        other => panic!("expected the bank's answer, got {other:?}"),
    }
}

#[test]
fn an_unsigned_dialog_end_numbers_its_segments_from_two() {
    // [Formals B.5.1, B.8] segments are numbered from 1 without gaps; without
    // a signature head the dialog end is segment 2 [Formals I.2.7].
    let (dialog, credentials, medium) = after_submission();
    let next = medium.next_signature_id();
    let mut entropy = SequenceEntropy::new();
    let end = dialog.end(&credentials, &mut env(&mut entropy)).expect("built");
    let sealed = unseal(end.request());
    let segments = sealed.segments();
    assert_eq!(segments.len(), 1);
    assert_eq!(segments[0].head().number, 2);
    assert!(String::from_utf8_lossy(end.request()).ends_with("HNHBS:3:1+2'"));
    assert_eq!(medium.next_signature_id(), next, "an unsigned message takes no signature id");
}

#[test]
fn the_dialog_of_a_signature_id_synchronisation_ends_with_the_reserved_id() {
    // [Formals C.8] the reserved id takes no id from the medium; the whole
    // synchronisation dialog carries it, so the counter stays where the
    // bank's highest id put it, for the next dialog.
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::synchronize_signature_id(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", "HISYN:{n}:4:7+++42'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    let done = match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done,
        other => panic!("expected the signature id, got {other:?}"),
    };
    let end = done.dialog.end(&credentials, &mut env(&mut entropy)).expect("built");
    let head = String::from_utf8_lossy(unseal(end.request()).segment("HNSHK").as_bytes()).into_owned();
    assert_eq!(head.split('+').nth(7), Some("9999999999999999"), "{head}");
    assert_eq!(medium.next_signature_id().get(), 43);
}

#[test]
fn after_a_lock_the_dialog_ends_encrypted_and_its_answer_comes_in_clear_text() {
    // [HBCI B.6.2.4] "die Antwortnachricht sowie die Dialogendenachricht des
    // Kreditinstituts nicht chiffriert, aber signiert … die
    // Dialogendenachricht des Kunden chiffriert, aber nicht signiert".
    let medium = Arc::new(rah::medium(crypto(), Some(true)));
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let opened = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    let Ok(Progress::Done(opened)) = transmit.receive(&opened, &credentials, &mut state, &mut env(&mut entropy)) else {
        panic!("expected an open dialog")
    };
    let transmit =
        opened.dialog.lock_keys(LockReason::Other, &state, &credentials, &mut env(&mut entropy)).expect("built");
    let content = vec![
        b"HIRMG:{n}:2+0010::Nachricht entgegengenommen.'".to_vec(),
        b"HISSP:{n}:3:3+1+DIALOG0002+2+231+280:12345678:testuser:S:1:1+999+6:20261204:120000'".to_vec(),
    ];
    let signature = BankSignature::By(BANK_SIGNING);
    let confirmation = Answer { dialog: "DIALOG0002", number: 2, content, signature, encryption: None }.build();
    let Ok(Progress::Done(locked)) = transmit.receive(&confirmation, &credentials, &mut state, &mut env(&mut entropy))
    else {
        panic!("expected the confirmation")
    };
    let end = locked.dialog.end(&credentials, &mut env(&mut entropy)).expect("built");
    assert_eq!(unseal(end.request()).inner_ids(), ["HKEND"]);
    let content = vec![b"HIRMG:{n}:2+0100::Dialog beendet.'".to_vec()];
    let ended = Answer { dialog: "DIALOG0002", number: 3, content, signature, encryption: None }.build();
    let reply = end.receive(&ended, &credentials, &mut state, &mut env(&mut entropy));
    assert!(matches!(reply, Ok(Progress::Done(_))), "{reply:?}");
}

#[test]
fn a_medium_whose_signature_ids_are_used_up_signs_nothing() {
    // [HBCI D "Sicherheitsreferenznummer"] `num ..16`, its largest value
    // reserved for the synchronisation [Formals C.8]: a counter that cannot
    // go on refuses before anything is built.
    let last = kontofux_fints::rah::SignatureId::new(9_999_999_999_999_998).unwrap();
    let medium = Arc::new(rah::medium(crypto(), Some(true)).with_next_signature_id(last));
    let credentials = Credentials::key(medium);
    let mut entropy = SequenceEntropy::new();
    let built = Dialog::synchronize(&setup(), &AccessState::new(), &credentials, &mut env(&mut entropy));
    let exhausted = kontofux_fints::rah::MediumError::SignatureIdsExhausted;
    assert!(matches!(built, Err(Error::Security(SecurityError::Medium(error))) if error == exhausted), "{built:?}");
}
