//! The one dialog of an access: the access owns it, a challenge holds it
//! until it is answered, and a call that needs another state of it is
//! refused before anything is sent (API.md §7).

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::DialogFate;
use kontofux_fints::op::{Accounts, Balance};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::UserId;
use kontofux_fints_testkit::bank::{At, Fault, MockBank, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, ready, session, transfer};
use crate::support::{Driver, Flavour};

/// Asserts that `result` is `Busy` and that the bank saw nothing.
fn busy<T: std::fmt::Debug>(bank: &MockBank, sent: usize, result: Result<T, Error>) {
    let error = result.unwrap_err();
    assert!(matches!(error, Error::Busy), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(bank), sent);
}

both_drivers!(
    a_second_dialog_is_refused_while_one_is_open,
    a_challenge_holds_the_dialog_until_it_is_answered,
    dropping_the_challenge_closes_the_dialog,
    ending_closes_the_dialog_and_without_one_sends_nothing,
    a_dialog_closed_by_an_error_refuses_every_request_in_it,
    ending_closes_the_dialog_even_when_it_fails,
    a_state_of_another_access_is_refused,
);

fn a_second_dialog_is_refused_while_one_is_open<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    let sent = flow::messages(&bank);

    busy(&bank, sent, access.open(&credentials));
    busy(&bank, sent, access.synchronize(&credentials));
    busy(&bank, sent, access.list_tan_media(&credentials));
    busy(&bank, sent, access.fetch_bank_parameters());
    assert_eq!(access.dialog_state(), DialogState::Open);
}

fn a_challenge_holds_the_dialog_until_it_is_answered<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    let challenge = flow::challenge(access.execute(&credentials, transfer(1)));
    let sent = flow::messages(&bank);

    assert_eq!(access.dialog_state(), DialogState::Suspended);
    busy(&bank, sent, access.open(&credentials));
    busy(&bank, sent, access.execute(&credentials, Accounts::all()));
    busy(&bank, sent, access.end(&credentials));

    done(access.resume(&credentials, flow::answer(challenge)));
    assert_eq!(access.dialog_state(), DialogState::Open, "the dialog is back with the access");
    done(access.execute(&credentials, Accounts::all()));
}

fn dropping_the_challenge_closes_the_dialog<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new());
    let challenge = flow::challenge(access.execute(&fixtures::credentials(), transfer(1)));

    drop(challenge);

    assert_eq!(access.dialog_state(), DialogState::Closed);
    flow::login(&mut access);
}

fn ending_closes_the_dialog_and_without_one_sends_nothing<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);
    let credentials = fixtures::credentials();
    flow::login(&mut access);

    access.end(&credentials).unwrap();

    assert_eq!(access.dialog_state(), DialogState::Closed);
    let sent = flow::messages(&bank);
    access.end(&credentials).unwrap();
    assert_eq!(flow::messages(&bank), sent, "nothing to end");
    busy(&bank, sent, access.execute(&credentials, Accounts::all()));
    flow::login(&mut access);
}

fn a_dialog_closed_by_an_error_refuses_every_request_in_it<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().fault(At::Transaction(Transaction::Balance), Fault::Garbage));
    let credentials = fixtures::credentials();
    access.execute(&credentials, Balance::of(fixtures::account())).unwrap_err();
    assert_eq!(access.dialog_state(), DialogState::Closed);
    let sent = flow::messages(&bank);

    busy(&bank, sent, access.execute(&credentials, Accounts::all()));

    flow::login(&mut access);
}

fn ending_closes_the_dialog_even_when_it_fails<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new().fault(At::DialogEnd, Fault::Garbage));

    access.end(&fixtures::credentials()).unwrap_err();

    assert_eq!(access.dialog_state(), DialogState::Closed);
    flow::login(&mut access);
}

fn a_state_of_another_access_is_refused<F: Flavour>() {
    let (bank, access) = session::<F>(Scenario::new());
    let state = AccessState::from_bytes(&access.state().to_bytes()).unwrap();
    let other_bank = MockBank::new(Scenario::new().user(UserId::new("other-user").unwrap()));
    let mut other = F::build(other_bank.setup(), &other_bank, state);
    let sent = (flow::messages(&bank), flow::messages(&other_bank));

    let error = other.open(&fixtures::credentials()).unwrap_err();

    assert!(matches!(error, Error::WrongAccess), "{error:?}");
    assert_eq!((flow::messages(&bank), flow::messages(&other_bank)), sent);
}
