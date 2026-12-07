//! Verification of Payee through the facade: the outcomes are the protocol
//! library's challenges and results, passed through unchanged, and `resume`
//! continues them ([VOP C.10.7], [VOP E.8.1]; ARCHITECTURE §10.1, §16.1).

use kontofux_fints::sca::PayeeStatus;
use kontofux_fints_banking::statement::Limits;
use kontofux_fints_banking::{BatchOptions, Error, PayeeReport, Speed, Transfer};
use kontofux_fints_testkit::bank::{PayeeOutcome, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, logged_in, messages, payee, tan};
use crate::support::{Facade, Flavour};

/// The bank's notice about authorising despite a deviation.
const NOTICE: &str = "Wenn Sie den Auftrag trotz Abweichung freigeben, haftet die Bank nicht für eine Fehlleitung.";

fn checking(outcome: PayeeOutcome) -> Scenario {
    Scenario::new().payee_check(outcome).payee_notice(NOTICE)
}

fn transfer() -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250)).purpose("Rechnung 42")
}

both_facades!(
    a_match_travels_with_the_tan_prompt_and_the_receipt,
    a_close_match_is_a_challenge_with_the_name_and_the_notice,
    confirming_a_deviation_leads_to_the_tan_and_executes_once,
    declining_a_deviation_sends_nothing_and_keeps_the_dialog,
    a_result_still_being_computed_is_polled_with_resume,
    a_result_only_in_the_status_report_is_read_from_it,
    the_worst_result_of_a_batch_report_wins,
    the_validity_of_the_result_is_shown,
);

fn a_match_travels_with_the_tan_prompt_and_the_receipt<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(checking(PayeeOutcome::Match));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();

    let challenge = tan(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));
    assert_eq!(challenge.prompt().payee().map(|check| check.status()), Some(&PayeeStatus::Match));
    let receipt = done(bank.resume(&credentials, challenge.answer(fixtures::tan())));

    assert_eq!(receipt.value().payee().map(|check| check.status()), Some(&PayeeStatus::Match));
}

fn a_close_match_is_a_challenge_with_the_name_and_the_notice<F: Flavour>() {
    let outcome = PayeeOutcome::CloseMatch { actual_name: "Max Mustermann GmbH".to_owned() };
    let (mock, mut bank) = logged_in::<F>(checking(outcome));
    let account = flow::first_account(&mut bank);

    let challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));

    let check = challenge.check();
    assert_eq!(check.status(), &PayeeStatus::CloseMatch { actual_name: Some("Max Mustermann GmbH".to_owned()) });
    assert_eq!(check.notice(), Some(NOTICE), "the notice, unaltered");
    assert!(mock.ledger().executed().is_empty());
}

fn confirming_a_deviation_leads_to_the_tan_and_executes_once<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(checking(PayeeOutcome::NoMatch));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();

    let challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));
    let tan_challenge = tan(bank.resume(&credentials, challenge.confirm()));
    done(bank.resume(&credentials, tan_challenge.answer(fixtures::tan())));

    let ledger = mock.ledger();
    assert_eq!(ledger.executed().len(), 1);
    assert!(ledger.executed()[0].payee_confirmed());
    assert_eq!(ledger.submissions(Transaction::CreditTransfer), 2, "the identical order, resubmitted [VOP E.8.1]");
}

fn declining_a_deviation_sends_nothing_and_keeps_the_dialog<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(checking(PayeeOutcome::NoMatch));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));
    let sent = messages(&mock);

    let error = bank.resume(&credentials, challenge.cancel()).unwrap_err();

    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert_eq!(messages(&mock), sent, "cancelling sends nothing");
    assert!(bank.is_logged_in(), "the dialog is still open");
    assert!(mock.ledger().executed().is_empty());
}

fn a_result_still_being_computed_is_polled_with_resume<F: Flavour>() {
    let outcome = PayeeOutcome::pending(2, PayeeOutcome::NoMatch);
    let (mock, mut bank) = logged_in::<F>(checking(outcome));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();

    let mut challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));
    while matches!(challenge.check().status(), PayeeStatus::Pending { .. }) {
        challenge = payee(bank.resume(&credentials, challenge.poll()));
    }

    assert_eq!(challenge.check().status(), &PayeeStatus::NoMatch);
    assert_eq!(mock.ledger().payee_checks(), 3);
}

fn a_result_only_in_the_status_report_is_read_from_it<F: Flavour>() {
    // Atruvia and Commerzbank report only in the pain.002.
    let outcome = PayeeOutcome::CloseMatch { actual_name: "Max Mustermann GmbH".to_owned() };
    let (_mock, mut bank) = logged_in::<F>(checking(outcome).payee_report_only(true));
    let account = flow::first_account(&mut bank);

    let challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));
    assert_eq!(challenge.check().status(), &PayeeStatus::SeeReport, "the core leaves the report to the facade");
    let report = PayeeReport::read(challenge.check(), &Limits::default()).unwrap();

    let expected = PayeeStatus::CloseMatch { actual_name: Some("Max Mustermann GmbH".to_owned()) };
    assert_eq!(report.status(), &expected);
    assert_eq!(report.transactions().len(), 1);
}

fn the_worst_result_of_a_batch_report_wins<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(checking(PayeeOutcome::NoMatch));
    let account = flow::first_account(&mut bank);
    let other = Transfer::new("Erika Mustermann", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(500));
    let order = bank.prepare_batch(&account, &[transfer(), other], BatchOptions::new()).unwrap();

    let challenge = payee(bank.submit(&fixtures::credentials(), order));
    let report = PayeeReport::read(challenge.check(), &Limits::default()).unwrap();

    assert_eq!(report.status(), &PayeeStatus::NoMatch);
}

fn the_validity_of_the_result_is_shown<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(checking(PayeeOutcome::NoMatch));
    let account = flow::first_account(&mut bank);

    let challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));

    let valid_until = challenge.check().valid_until().expect("VOP-ID gültig bis");
    assert_eq!(valid_until.date(), fixtures::date(12, 31));
    let report = PayeeReport::read(challenge.check(), &Limits::default()).unwrap();
    assert_eq!(report.status(), &PayeeStatus::NoMatch, "an inline result is taken as it is");
}
