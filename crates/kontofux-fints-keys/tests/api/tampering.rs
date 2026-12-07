//! A bank answer that was changed on the way, or that is not the bank's, is
//! refused with a typed error, and nothing of it is applied (HBCI B.2.2,
//! B.5; docs/ARCHITECTURE.md §6.1).

use kontofux_fints::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::rah::PrivateKey as _;
use kontofux_fints::state::AccessState;
use kontofux_fints_testkit::bank::{At, Tamper};

use crate::support::fixtures::{bank, key_file, rah_bank, user_encryption, user_signing};
use crate::support::{Flavour, KeyDriver};

both_drivers!(
    a_changed_signature_is_refused,
    a_changed_ciphertext_is_refused,
    a_changed_session_key_is_refused,
    a_missing_signature_is_refused,
    a_signature_of_another_key_is_refused,
);

/// Synchronises with a bank that spoils its first answer as `tamper` says;
/// returns the error, after checking that the state learned nothing.
fn refused<F: Flavour>(tamper: Tamper) -> SecurityError {
    let rah = rah_bank(true)
        .user_keys(user_signing().public_key().clone(), user_encryption().public_key().clone())
        .tamper(At::Message(1), tamper);
    let file = key_file(&rah);
    let bank = bank(rah);
    let mut access = F::build(bank.setup(), &bank, AccessState::new());
    let error = access.synchronize(&file.credentials()).unwrap_err();
    assert!(access.state().system_id().is_none(), "nothing of the refused answer was applied");
    match error {
        Error::Security(error) => error,
        other => panic!("expected a security error, got {other:?}"),
    }
}

fn a_changed_signature_is_refused<F: Flavour>() {
    assert_eq!(refused::<F>(Tamper::Signature), SecurityError::BadSignature);
}

fn a_changed_ciphertext_is_refused<F: Flavour>() {
    // Either the ZKA padding no longer holds or the signature no longer
    // verifies; which one depends on the changed block, and must not be
    // told apart from outside (HBCI B.2.2).
    let error = refused::<F>(Tamper::Ciphertext);
    assert!(matches!(error, SecurityError::Undecryptable | SecurityError::BadSignature), "{error:?}");
}

fn a_changed_session_key_is_refused<F: Flavour>() {
    assert_eq!(refused::<F>(Tamper::SessionKey), SecurityError::Undecryptable);
}

fn a_missing_signature_is_refused<F: Flavour>() {
    assert_eq!(refused::<F>(Tamper::StripSignature), SecurityError::Unsigned);
}

fn a_signature_of_another_key_is_refused<F: Flavour>() {
    assert_eq!(refused::<F>(Tamper::ForeignSignature), SecurityError::BadSignature);
}
