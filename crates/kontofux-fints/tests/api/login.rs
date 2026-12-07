//! Opening a dialog: with and without strong customer authentication, and
//! the session that comes out of it (ARCHITECTURE §10.1, §12.2;
//! [PINTAN B.4.3]).

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::DialogFate;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::Accounts;
use kontofux_fints::sca::Challenge;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Sca, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, decoupled, done, ready, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_login_without_sca_opens_a_session_at_once,
    a_login_with_sca_is_a_challenge_and_the_session_comes_out_of_resume,
    a_login_with_decoupled_sca_is_polled_until_approved,
    a_login_exempt_from_sca_needs_no_challenge,
    the_login_names_the_chosen_tan_method,
    a_wrong_pin_is_refused_with_the_banks_codes,
    ending_a_session_ends_the_dialog_at_the_bank,
);

fn a_login_without_sca_opens_a_session_at_once<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);

    let opening = done(access.open(&fixtures::credentials()));

    assert_eq!(access.dialog_state(), DialogState::Open);
    assert!(!opening.feedback().is_empty(), "the bank's codes of the initialisation are kept");
}

fn a_login_with_sca_is_a_challenge_and_the_session_comes_out_of_resume<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().login_sca(Sca::Required));
    let mut access = ready::<F>(&bank);
    let credentials = fixtures::credentials();

    let challenge = tan(access.open(&credentials));
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));
    assert_eq!(access.dialog_state(), DialogState::Open);
    let accounts = done(access.execute(&credentials, Accounts::all()));
    assert_eq!(accounts.value().len(), 1);
}

fn a_login_with_decoupled_sca_is_polled_until_approved<F: Flavour>() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let bank = MockBank::new(Scenario::new().tan_method(method).login_sca(Sca::Required));
    let mut access = ready::<F>(&bank);
    let credentials = fixtures::credentials();

    let first = decoupled(access.open(&credentials));
    // Not approved yet: the answer to a poll is the same kind of challenge.
    let pending = flow::challenge(access.resume(&credentials, first.poll()));
    assert!(pending.not_sent().is_none(), "the poll was sent");
    let Challenge::Decoupled(second) = pending else { panic!("still a decoupled challenge") };
    done(access.resume(&credentials, second.poll()));
    assert_eq!(bank.ledger().status_requests(), 2);
    assert_eq!(access.dialog_state(), DialogState::Open);
}

fn a_login_exempt_from_sca_needs_no_challenge<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().login_sca(Sca::Exempt));
    let mut access = ready::<F>(&bank);

    let opening = done(access.open(&fixtures::credentials()));

    assert!(opening.feedback().contains(ReturnCode::SCA_EXEMPT));
}

fn the_login_names_the_chosen_tan_method<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);

    flow::login(&mut access);

    assert_eq!(bank.ledger().tan_methods_used().last(), Some(&fixtures::tan_method()));
}

fn a_wrong_pin_is_refused_with_the_banks_codes<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);

    let error = access.open(&fixtures::wrong_credentials()).unwrap_err();

    assert!(error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::PIN_INVALID)), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert!(!matches!(error, Error::NotOffered(_)));
}

fn ending_a_session_ends_the_dialog_at_the_bank<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);
    flow::login(&mut access);
    let ended = bank.ledger().dialogs_ended();

    let reply = access.end(&fixtures::credentials()).unwrap();

    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    assert!(!reply.feedback().is_empty(), "the end has a reply with the bank's codes too");
}
