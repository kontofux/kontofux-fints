//! PIN/TAN and key-file accesses side by side: one bank offers both
//! (Formals D.4 "HISHV"), and neither changes the other.

use kontofux_fints::Error;
use kontofux_fints::error::NotOffered;
use kontofux_fints::op::{Balance, ChangePin};
use kontofux_fints::sca::SecurityMethod;
use kontofux_fints::sca::Step;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::Pin;
use kontofux_fints_testkit::fixtures;

use crate::support::fixtures::{ready, synchronised};
use crate::support::{Flavour, KeyDriver};

both_drivers!(
    pin_tan_and_key_file_accesses_work_side_by_side,
    a_pin_change_is_refused_for_a_key_file,
    a_key_dialog_takes_no_pin,
);

/// Whether `error` refuses `given` credentials where `required` ones are
/// needed.
fn wrong_credentials(error: &Error, required: SecurityMethod, given: SecurityMethod) -> bool {
    matches!(
        error,
        Error::NotOffered(NotOffered::WrongCredentials { required: r, given: g }) if *r == required && *g == given
    )
}

fn pin_tan_and_key_file_accesses_work_side_by_side<F: Flavour>() {
    let (bank, _, file) = ready();
    let mut with_key = synchronised::<F>(&bank, &file);
    let mut with_pin = F::build(bank.setup(), &bank, AccessState::new());
    let pin = fixtures::credentials();
    assert_eq!(pin.method(), SecurityMethod::Pin);
    assert!(matches!(with_pin.synchronize(&pin), Ok(Step::Done(_))));

    for (access, credentials) in [(&mut with_key, file.credentials()), (&mut with_pin, pin)] {
        let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("login") };
        let balance = access.execute(&credentials, Balance::of(fixtures::account()));
        assert!(matches!(balance, Ok(Step::Done(_))), "{balance:?}");
        access.end(&credentials).unwrap();
    }

    assert!(with_pin.state().selected_tan_method().is_some(), "PIN/TAN chose its method as before");
    assert!(with_key.state().selected_tan_method().is_none(), "RAH-10 has none");
    let ledger = bank.rah().unwrap();
    assert!(!ledger.signature_ids().is_empty(), "the key access signed");
}

fn a_pin_change_is_refused_for_a_key_file<F: Flavour>() {
    // [PINTAN C.1.1] HKPAE belongs to the PIN/TAN procedure: with a key file
    // the new PIN would travel in a RAH-10 dialog, and `manage` would end
    // that dialog with PIN credentials. Refused before anything is sent.
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let sent = bank.ledger().messages().len();
    let new_pin = Pin::new("54321".to_owned());
    let refused = access.manage(&file.credentials(), ChangePin::new(&new_pin)).unwrap_err();
    assert!(wrong_credentials(&refused, SecurityMethod::Pin, SecurityMethod::Rah), "{refused:?}");
    assert_eq!(bank.ledger().messages().len(), sent, "nothing was sent");
}

fn a_key_dialog_takes_no_pin<F: Flavour>() {
    // [HBCI B.1.1] a dialog opened with the key file is sealed with it to its
    // end: PIN credentials can neither send a request in it nor end it.
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let (key, pin) = (file.credentials(), fixtures::credentials());
    let Ok(Step::Done(_)) = access.open(&key) else { panic!("login") };
    let sent = bank.ledger().messages().len();
    let refused = access.execute(&pin, Balance::of(fixtures::account())).unwrap_err();
    assert!(wrong_credentials(&refused, SecurityMethod::Rah, SecurityMethod::Pin), "{refused:?}");
    assert_eq!(bank.ledger().messages().len(), sent, "nothing was sent");
    let balance = access.execute(&key, Balance::of(fixtures::account()));
    assert!(matches!(balance, Ok(Step::Done(_))), "the session is as usable as before: {balance:?}");
    access.end(&key).unwrap();
}
