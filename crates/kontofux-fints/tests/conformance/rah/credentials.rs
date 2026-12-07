//! [PINTAN B.1, C.1–C.3; HBCI B.1.1] Credentials that do not fit: the
//! transactions of the PIN/TAN procedure (PIN change, lock and unlock, TAN
//! media) need PIN credentials, and a dialog keeps the security procedure
//! of its initialisation to its end. Both are refused before anything is
//! built, with the dialog handed back.

use kontofux_fints::dialog::{Authenticated, Dialog, Progress};
use kontofux_fints::error::{Error, NotOffered};
use kontofux_fints::op::{Balance, ChangePin, LockPin};
use kontofux_fints::rah::{KeyOwner, KeyRole, SecurityMedium, VerifiedBankKeys};
use kontofux_fints::sca::{Credentials, SecurityMethod};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{Pin, UserId};

use super::{BankSignature, bank_answer, bank_hnvsk, crypto};
use crate::business::exchanges::{account, plain_bank};
use crate::support::fixture::{SequenceEntropy, credentials as pin_credentials, env, setup};
use crate::support::rah::{self, BANK_SIGNING};

const SESSION_KEY: [u8; 32] = [0x5A; 32];

/// Whether `error` refuses `given` credentials where `required` ones are
/// needed.
fn wrong_credentials(error: &Error, required: SecurityMethod, given: SecurityMethod) -> bool {
    matches!(
        error,
        Error::NotOffered(NotOffered::WrongCredentials { required: r, given: g }) if *r == required && *g == given
    )
}

/// A RAH-10 dialog opened with key credentials, and the access's state.
fn key_dialog() -> (Dialog<Authenticated>, Credentials, AccessState) {
    let mut state = plain_bank().state;
    let (_, credentials) = rah::credentials(crypto(), Some(true));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let answer = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", "HIRMS:{n}:2:3+0020::Dialoginitialisierung erfolgreich.'"],
        BankSignature::By(BANK_SIGNING),
        bank_hnvsk(1, &SESSION_KEY),
    );
    match transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(opened)) => (opened.dialog, credentials, state),
        other => panic!("expected the dialog, got {other:?}"),
    }
}

#[test]
fn a_pin_tan_transaction_is_refused_with_key_credentials() {
    // [PINTAN C.1.1, C.2.2] HKPAE and HKPSP belong to the PIN/TAN procedure:
    // in a RAH-10 dialog the new PIN would travel to a bank that does not
    // authenticate the user with it.
    let (dialog, credentials, state) = key_dialog();
    let mut entropy = SequenceEntropy::new();
    let new_pin = Pin::new("54321".to_owned());
    let refused =
        dialog.execute(ChangePin::new(&new_pin), &state, &credentials, &mut env(&mut entropy)).expect_err("refused");
    assert!(wrong_credentials(refused.error(), SecurityMethod::Pin, SecurityMethod::Rah), "{:?}", refused.error());
    let (dialog, _) = refused.into_parts();
    let refused = dialog.execute(LockPin::new(), &state, &credentials, &mut env(&mut entropy)).expect_err("refused");
    assert!(wrong_credentials(refused.error(), SecurityMethod::Pin, SecurityMethod::Rah), "{:?}", refused.error());
}

#[test]
fn a_pin_tan_transaction_in_a_dialog_of_its_own_is_refused_with_key_credentials() {
    // [PINTAN B.4.3.1] the dialog of its own is a PIN/TAN dialog.
    let state = plain_bank().state;
    let (_, credentials) = rah::credentials(crypto(), Some(true));
    let mut entropy = SequenceEntropy::new();
    let new_pin = Pin::new("54321".to_owned());
    let error = Dialog::<Authenticated>::open_for(
        &ChangePin::new(&new_pin),
        &setup(),
        &state,
        &credentials,
        &mut env(&mut entropy),
    )
    .expect_err("refused");
    assert!(wrong_credentials(&error, SecurityMethod::Pin, SecurityMethod::Rah), "{error:?}");
}

#[test]
fn a_key_dialog_is_not_continued_with_a_pin() {
    // [HBCI B.1.1] the dialog's messages are signed with the user's key:
    // PIN/TAN credentials can neither send an order in it nor end it.
    let (dialog, _, state) = key_dialog();
    let mut entropy = SequenceEntropy::new();
    let refused = dialog
        .execute(Balance::of(account()), &state, &pin_credentials(), &mut env(&mut entropy))
        .expect_err("refused");
    assert!(wrong_credentials(refused.error(), SecurityMethod::Rah, SecurityMethod::Pin), "{:?}", refused.error());
    let error = refused.into_parts().0.end(&pin_credentials(), &mut env(&mut entropy)).expect_err("refused");
    assert!(wrong_credentials(&error, SecurityMethod::Rah, SecurityMethod::Pin), "{error:?}");
}

#[test]
fn a_pin_tan_dialog_is_not_continued_with_a_key() {
    let (_, credentials) = rah::credentials(crypto(), Some(true));
    let mut session = plain_bank();
    let dialog = session.dialog.take().expect("the login's dialog");
    let mut entropy = SequenceEntropy::new();
    let refused = dialog
        .execute(Balance::of(account()), &session.state, &credentials, &mut env(&mut entropy))
        .expect_err("refused");
    assert!(wrong_credentials(refused.error(), SecurityMethod::Pin, SecurityMethod::Rah), "{:?}", refused.error());
}

#[test]
fn a_key_file_of_another_user_is_refused_before_anything_is_signed() {
    // [HBCI B.3.2] a message signed with the wrong key counts as a false
    // signature, and after a few the bank locks the keys.
    let state = plain_bank().state;
    let crypto = crypto();
    let own = rah::medium(std::sync::Arc::clone(&crypto), Some(true));
    let owner = KeyOwner::new(own.owner().bank().clone(), UserId::new("otheruser").unwrap());
    let medium = SecurityMedium::new(owner, crypto, own.user_key(KeyRole::Signing), own.user_key(KeyRole::Encryption));
    let keys = VerifiedBankKeys::from_trusted_storage(rah::bank_keys(true));
    let medium = std::sync::Arc::new(medium.with_bank_keys(keys));
    let credentials = Credentials::key(std::sync::Arc::clone(&medium));
    let before = medium.next_signature_id();
    let mut entropy = SequenceEntropy::new();

    let result = Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy));

    assert!(matches!(result, Err(Error::WrongAccess)), "{result:?}");
    assert_eq!(medium.next_signature_id(), before, "no signature id was taken");
}
