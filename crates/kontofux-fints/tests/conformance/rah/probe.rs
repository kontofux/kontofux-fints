//! [HBCI B.6.2.1 Hinweis, B.3.1.1.3; Formals C.8] A key change whose answer
//! did not arrive: staged keys are never replaced, the bank's use of the
//! staged encryption key is noticed, and a dialog signed with the staged
//! signing key finds out whether the bank took the change.

use std::sync::Arc;

use kontofux_fints::dialog::{Authenticated, Dialog, Progress};
use kontofux_fints::error::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::rah::{KeyId, KeyRole, MediumError, UserKey};
use kontofux_fints::sca::Credentials;

use super::management::medium_with_staged_keys;
use super::{BankSignature, bank_answer, bank_hnvsk, crypto, unseal};
use crate::dialogs::synchronised;
use crate::support::fixture::{SequenceEntropy, env, setup};
use crate::support::rah::{self, BANK_SIGNING, FakeKey};

const SESSION_KEY: [u8; 32] = [0x5A; 32];

#[test]
fn a_staged_key_is_never_replaced() {
    // [HBCI B.3.1.1.3] the bank uses a new key "ab sofort": once a change
    // may have been sent, its keys are the only ones the bank may accept.
    let crypto = crypto();
    let medium = medium_with_staged_keys(&crypto);
    let other = UserKey::new(KeyId::new(1, 3).unwrap(), Arc::new(FakeKey::new(9, &crypto)));
    assert_eq!(medium.stage_key(KeyRole::Signing, other), Err(MediumError::AlreadyStaged));
    assert_eq!(medium.staged_key(KeyRole::Signing).unwrap().id(), KeyId::new(1, 2).unwrap());
}

#[test]
fn the_probe_is_signed_with_the_staged_key_and_the_reserved_id() {
    // [HBCI B.6.2.1 Hinweis] "ein erneuter Versuch auf Basis eines anderen
    // Schlüsselpaares"; [Formals C.8] HKSYN mode 2 with the reserved id,
    // which collides with no id the new key may have signed.
    let medium = medium_with_staged_keys(&crypto());
    let credentials = Credentials::key(Arc::clone(&medium));
    let state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit = Dialog::probe_key_change(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let sealed = unseal(transmit.request());
    let head = String::from_utf8_lossy(sealed.segment("HNSHK").as_bytes()).into_owned();
    assert!(head.ends_with(":S:1:2'"), "the staged key 1:2 signs: {head}");
    assert_eq!(head.split('+').nth(7), Some("9999999999999999"), "{head}");
    assert!(String::from_utf8_lossy(sealed.segment("HKSYN").as_bytes()).ends_with("+2'"));
    assert_eq!(medium.next_signature_id().get(), 1, "the counter is untouched");
}

#[test]
fn a_probe_needs_a_staged_signing_key() {
    let (_, credentials) = rah::credentials(crypto(), Some(true));
    let mut entropy = SequenceEntropy::new();
    let error = Dialog::probe_key_change(&setup(), &synchronised(912), &credentials, &mut env(&mut entropy))
        .expect_err("refused");
    assert!(matches!(error, Error::Security(SecurityError::Medium(MediumError::NothingStaged))), "{error:?}");
}

#[test]
fn an_accepted_probe_makes_the_staged_keys_current_and_counts_on() {
    // [HBCI B.6.2.1 Hinweis] "Aus der Reaktion des Kreditinstituts ist für
    // das Kundenprodukt ersichtlich, ob die Schlüsseländerung erfolgreich
    // war"; the counter goes on above the bank's highest id of the new key
    // [Formals C.8], it does not restart at 1: the new key may have signed.
    let medium = medium_with_staged_keys(&crypto());
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit = Dialog::probe_key_change(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", "HISYN:{n}:4:7+++1'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(2, &SESSION_KEY),
    );
    let done = match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(done)) => done,
        other => panic!("expected the bank's acceptance, got {other:?}"),
    };
    assert!(done.reply.value().already_in_effect);
    assert_eq!(done.reply.value().roles, [KeyRole::Signing, KeyRole::Encryption]);
    assert_eq!(medium.user_key(KeyRole::Signing).id(), KeyId::new(1, 2).unwrap());
    assert!(medium.staged_key(KeyRole::Encryption).is_none());
    assert_eq!(medium.next_signature_id().get(), 2);
    let end = done.dialog.end(&credentials, &mut env(&mut entropy)).expect("built");
    let head = String::from_utf8_lossy(unseal(end.request()).segment("HNSHK").as_bytes()).into_owned();
    assert_eq!(head.split('+').nth(7), Some("9999999999999999"), "{head}");
}

#[test]
fn an_answer_for_the_staged_encryption_key_forbids_discarding_it() {
    // [HBCI B.3.1.1.3] the bank uses the new encryption key "ab sofort …
    // für alle Verschlüsselungen": an answer encrypted for it shows that the
    // change took effect, and only that key opens the bank's answers.
    let medium = medium_with_staged_keys(&crypto());
    let credentials = Credentials::key(Arc::clone(&medium));
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(2, &SESSION_KEY),
    );
    assert!(transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)).is_ok());
    assert_eq!(medium.discard_staged(), Err(MediumError::StagedInUse));
}

#[test]
fn staged_keys_the_bank_never_used_can_be_discarded() {
    let medium = medium_with_staged_keys(&crypto());
    assert_eq!(medium.discard_staged(), Ok(()));
    assert!(medium.staged_key(KeyRole::Signing).is_none());
}
