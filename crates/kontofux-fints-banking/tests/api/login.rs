//! The explicit dialog: `login` (with or without a challenge), any number of
//! requests, `logout`; nothing is sent without a login (ARCHITECTURE §16.1,
//! "The dialog is explicit"; GUIDE "In banking terms").

use std::time::Duration;

use kontofux_fints::sca::Challenge;
use kontofux_fints_banking::{Error, Period, Speed, Transfer};
use kontofux_fints_testkit::bank::{MockTanMethod, Sca, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, logged_in, login, messages, ready, tan};
use crate::support::{Facade, Flavour};

both_facades!(
    a_login_without_a_challenge_opens_the_dialog,
    a_login_that_needs_a_tan_is_finished_with_resume,
    a_login_with_a_decoupled_approval_is_polled_until_approved,
    a_second_login_is_refused_and_nothing_is_sent,
    logout_ends_the_dialog_at_the_bank,
    every_request_without_a_login_fails_before_anything_is_sent,
    requests_after_logout_need_a_new_login,
    a_dialog_with_several_requests_is_one_dialog_at_the_bank,
    a_wrong_pin_is_reported_as_such_and_tried_once,
);

fn a_login_without_a_challenge_opens_the_dialog<F: Flavour>() {
    let (mock, mut bank) = ready::<F>(Scenario::new());
    let opened = mock.ledger().dialogs_opened();

    done(bank.login(&fixtures::credentials()));

    assert!(bank.is_logged_in());
    assert_eq!(mock.ledger().dialogs_opened(), opened + 1);
}

fn a_login_that_needs_a_tan_is_finished_with_resume<F: Flavour>() {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "TAN per SMS").challenge_text("TAN für die Anmeldung");
    let (_mock, mut bank) = ready::<F>(Scenario::new().tan_method(method).login_sca(Sca::Required));
    let credentials = fixtures::credentials();

    let challenge = tan(bank.login(&credentials));
    assert_eq!(challenge.prompt().text(), "TAN für die Anmeldung", "the bank's text, unaltered");
    assert!(!bank.is_logged_in(), "not logged in while the challenge is open");
    done(bank.resume(&credentials, challenge.answer(fixtures::tan())));

    assert!(bank.is_logged_in());
}

fn a_login_with_a_decoupled_approval_is_polled_until_approved<F: Flavour>() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App")
        .approve_after_polls(2)
        .wait(Duration::from_secs(1));
    let (mock, mut bank) = ready::<F>(Scenario::new().tan_method(method).login_sca(Sca::Required));
    let credentials = fixtures::credentials();

    let mut step = bank.login(&credentials).unwrap();
    while let kontofux_fints_banking::Step::Challenge(challenge) = step {
        let Challenge::Decoupled(challenge) = challenge else { panic!("{challenge:?}") };
        assert_eq!(challenge.prompt().wait(), Duration::from_secs(1));
        step = bank.resume(&credentials, challenge.poll()).unwrap();
    }

    assert!(bank.is_logged_in());
    assert_eq!(mock.ledger().status_requests(), 3, "two pending answers, then the approval");
}

fn a_second_login_is_refused_and_nothing_is_sent<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let sent = messages(&mock);

    let error = bank.login(&fixtures::credentials()).unwrap_err();

    assert!(matches!(error, Error::Busy), "{error:?}");
    assert_eq!(messages(&mock), sent);
    assert!(bank.is_logged_in(), "the open dialog is untouched");
}

fn logout_ends_the_dialog_at_the_bank<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let ended = mock.ledger().dialogs_ended();

    bank.logout(&fixtures::credentials()).unwrap();

    assert!(!bank.is_logged_in());
    assert_eq!(mock.ledger().dialogs_ended(), ended + 1);
    bank.logout(&fixtures::credentials()).unwrap();
    assert_eq!(mock.ledger().dialogs_ended(), ended + 1, "a closed dialog is not ended twice");
}

fn every_request_without_a_login_fails_before_anything_is_sent<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    bank.logout(&fixtures::credentials()).unwrap();
    let sent = messages(&mock);
    let credentials = fixtures::credentials();
    let transfer = Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250));

    let not_logged_in = |result: Result<(), Error>| matches!(result, Err(Error::NotLoggedIn));
    assert!(not_logged_in(bank.accounts(&credentials).map(drop)));
    assert!(not_logged_in(bank.balance(&credentials, &account).map(drop)));
    assert!(not_logged_in(bank.transactions(&credentials, &account, Period::all()).map(drop)));
    let order = bank.prepare_transfer(&account, &transfer, Speed::Standard).unwrap();
    assert!(not_logged_in(bank.submit(&credentials, order).map(drop)));
    let order = bank.prepare_scheduled_transfer(&account, &transfer, fixtures::date(2, 1)).unwrap();
    assert!(not_logged_in(bank.submit(&credentials, order).map(drop)));
    assert!(not_logged_in(bank.execute(&credentials, kontofux_fints_banking::ops::Accounts::all()).map(drop)));

    assert_eq!(messages(&mock), sent);
    assert!(mock.ledger().executed().is_empty());
}

fn requests_after_logout_need_a_new_login<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    bank.logout(&fixtures::credentials()).unwrap();

    login(&mut bank);

    done(bank.accounts(&fixtures::credentials()));
}

fn a_dialog_with_several_requests_is_one_dialog_at_the_bank<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let opened = mock.ledger().dialogs_opened();
    let account = flow::first_account(&mut bank);

    done(bank.accounts(&fixtures::credentials()));
    let _ = bank.balance(&fixtures::credentials(), &account);
    bank.logout(&fixtures::credentials()).unwrap();

    assert_eq!(mock.ledger().dialogs_opened(), opened, "no dialog per request");
}

fn a_wrong_pin_is_reported_as_such_and_tried_once<F: Flavour>() {
    // [Codes B.4] 9942 "PIN ungültig": every further attempt counts towards
    // the bank's lock, so the library never makes one on its own.
    let (mock, mut bank) = ready::<F>(Scenario::new());

    let error = bank.login(&fixtures::wrong_credentials()).unwrap_err();

    let Error::WrongPin(refused) = &error else { panic!("expected a wrong PIN, got {error:?}") };
    assert!(refused.feedback().contains(kontofux_fints::feedback::ReturnCode::PIN_INVALID));
    assert_eq!(mock.ledger().refused_pins(), 1);
    assert!(!bank.is_logged_in());
}
