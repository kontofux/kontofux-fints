//! Setup through the facade (docs/API.md §3.2): `Bank::builder`, the
//! synchronisation, the choice of a TAN method (none for a bank without
//! strong customer authentication over FinTS), the TAN media, and the state
//! an application keeps itself.

use kontofux_fints_banking::{Error, Step};
use kontofux_fints_testkit::bank::{MockBank, MockTanMedium, MockTanMethod, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, answer, done, ready};
use crate::support::{Facade, Flavour};

both_facades!(
    a_first_time_setup_synchronises_and_chooses_a_tan_method,
    a_bank_without_strong_authentication_needs_no_tan_method,
    the_tan_media_are_listed_in_a_dialog_of_their_own_or_the_open_one,
    the_state_is_handed_out_when_it_changed_and_restores_the_access,
    a_synchronisation_while_logged_in_is_busy,
    a_refused_synchronisation_without_parameters_fetches_them_anonymously,
);

/// A facade over an access to `mock` that was never synchronised.
fn fresh<F: Flavour>(mock: &MockBank) -> F::Bank<kontofux_fints::store::MemoryStore> {
    F::bank(mock, kontofux_fints::state::AccessState::new())
}

fn synchronised<B: Facade>(bank: &mut B) {
    let credentials = fixtures::credentials();
    let mut step = bank.synchronize(&credentials).unwrap();
    while let Step::Challenge(challenge) = step {
        step = bank.resume(&credentials, answer(challenge)).unwrap();
    }
}

fn a_first_time_setup_synchronises_and_chooses_a_tan_method<F: Flavour>() {
    let methods = vec![
        MockTanMethod::two_step(fixtures::tan_method(), "TAN per SMS"),
        MockTanMethod::decoupled(fixtures::decoupled_method(), "App"),
    ];
    let mock = MockBank::new(Scenario::new().tan_methods(methods));
    let mut bank = fresh::<F>(&mock);
    let early = bank.login(&fixtures::credentials());
    assert!(matches!(early, Err(Error::Setup(_))), "not synchronised yet: {early:?}");

    synchronised(&mut bank);
    assert!(bank.tan_method_required(), "two methods: the user chooses");
    let method = bank.tan_methods()[0].id();
    bank.select_tan_method(method).unwrap();

    assert!(!bank.tan_method_required());
    done(bank.login(&fixtures::credentials()));
    assert!(!bank.known_accounts().is_empty(), "the user parameter data list the accounts");
}

fn a_bank_without_strong_authentication_needs_no_tan_method<F: Flavour>() {
    // No TAN-method choice when `uses_one_step()`: ING in 2025.
    let mock = MockBank::new(Scenario::new().without_strong_authentication());
    let mut bank = fresh::<F>(&mock);

    synchronised(&mut bank);

    assert!(!bank.tan_method_required());
    done(bank.login(&fixtures::credentials()));
}

fn the_tan_media_are_listed_in_a_dialog_of_their_own_or_the_open_one<F: Flavour>() {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "pushTAN").medium_required();
    let scenario = Scenario::new().tan_method(method).tan_media(vec![MockTanMedium::active(fixtures::tan_medium())]);
    let (mock, mut bank) = ready::<F>(scenario);
    let opened = mock.ledger().dialogs_opened();

    let media = done(bank.tan_media(&fixtures::credentials())).into_value();

    assert_eq!(media.len(), 1);
    assert_eq!(mock.ledger().dialogs_opened(), opened + 1, "a dialog of its own");
    assert!(!bank.is_logged_in(), "and ended");
}

fn the_state_is_handed_out_when_it_changed_and_restores_the_access<F: Flavour>() {
    let mock = MockBank::new(Scenario::new());
    let mut bank = fresh::<F>(&mock);
    assert!(bank.state_changed(), "never taken");
    let _ = bank.state_bytes();
    assert!(!bank.state_changed());

    synchronised(&mut bank);
    bank.select_tan_method(bank.tan_methods()[0].id()).unwrap();
    assert!(bank.state_changed(), "synchronised and chosen");
    let saved = bank.state_bytes();

    let state = kontofux_fints::state::AccessState::from_bytes(&saved).unwrap();
    let mut restored = F::bank(&mock, state);
    done(restored.login(&fixtures::credentials()));
    let _ = flow::first_account(&mut restored);
}

fn a_synchronisation_while_logged_in_is_busy<F: Flavour>() {
    let (mock, mut bank) = flow::logged_in::<F>(Scenario::new());
    let sent = flow::messages(&mock);

    let result = bank.synchronize(&fixtures::credentials());

    assert!(matches!(result, Err(Error::Busy)), "{result:?}");
    assert_eq!(flow::messages(&mock), sent);
}

fn a_refused_synchronisation_without_parameters_fetches_them_anonymously<F: Flavour>() {
    // Banks without a personalised one-step dialog
    // (Deutsche Bank, Postbank, norisbank) refuse it without 3920; their
    // methods come from the bank parameter data [PINTAN B.4.3.1], which an
    // anonymous dialog fetches [Formals C.5] when the refusal brought none.
    use kontofux_fints::feedback::ReturnCode;
    use kontofux_fints_testkit::bank::{At, Fault};
    let refused = Fault::Refused(ReturnCode::new(9010).unwrap());
    let mock = MockBank::new(Scenario::new().fault(At::Message(1), refused));
    let mut bank = fresh::<F>(&mock);

    let error = bank.synchronize(&fixtures::credentials()).unwrap_err();

    assert!(matches!(error, Error::Protocol(_)), "the synchronisation's own error: {error:?}");
    assert_eq!(mock.ledger().anonymous_dialogs(), 1);
    assert!(!bank.tan_methods().is_empty(), "the methods of the parameter data can be chosen");
}
