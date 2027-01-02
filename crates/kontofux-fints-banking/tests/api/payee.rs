//! Verification of Payee through the facade: the outcomes are the protocol
//! library's challenges and results, passed through unchanged, and `resume`
//! continues them ([VOP C.10.7], [VOP E.8.1]; ARCHITECTURE §10.1, §16.1).

use kontofux_fints::sca::PayeeStatus;
use kontofux_fints_banking::statement::Limits;
use kontofux_fints_banking::{BatchOptions, Error, PayeeReport, Speed, Transfer};
use kontofux_fints_formats::pain002::{self, Status, StatusReport};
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
    a_batch_report_names_every_payment_with_its_result,
    a_batch_report_in_steps_lists_only_what_was_pending_and_is_no_match,
    the_report_on_a_single_transfer_names_nothing_but_its_result,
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

/// Every report the bank sends on a batch of three payments, until the
/// check is complete.
fn reports<F: Flavour>(scenario: Scenario) -> Vec<StatusReport> {
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let payments = [("Anna Muster", "A-1"), ("Bär & Söhne", "B-2"), ("Carl Muster", "C-3")].map(|(name, reference)| {
        Transfer::new(name, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(500)).end_to_end_id(reference)
    });
    let order = bank.prepare_batch(&account, &payments, BatchOptions::new()).unwrap();

    let mut reports = Vec::new();
    let mut challenge = payee(bank.submit(&credentials, order));
    loop {
        let read = pain002::read(challenge.check().report().unwrap().bytes(), &Limits::default()).unwrap();
        assert!(read.is_clean(), "{:?}", read.diagnostics);
        reports.push(read.value);
        if !matches!(challenge.check().status(), PayeeStatus::Pending { .. }) {
            return reports;
        }
        challenge = payee(bank.resume(&credentials, challenge.poll()));
    }
}

/// What a report lists: reference and result.
fn listed(report: &StatusReport) -> Vec<(&str, &str)> {
    report.transactions().iter().map(|entry| (entry.end_to_end_id().unwrap(), entry.status().code())).collect()
}

/// How many payments a report counts, by result; the same for the document
/// and for its one block [VOP D].
fn counted(report: &StatusReport) -> Vec<(&str, u32)> {
    let block = &report.payment_information()[0];
    assert_eq!(report.original_transaction_count(), Some(3));
    assert_eq!(block.original_transaction_count(), Some(3));
    assert_eq!(block.transactions_per_status(), report.transactions_per_status());
    report.transactions_per_status().iter().map(|(status, count)| (status.code(), *count)).collect()
}

fn a_batch_report_names_every_payment_with_its_result<F: Flavour>() {
    // Longer than one AddtlInf takes [DK 2.2.6.6].
    let on_record = format!("Bär & Söhne {}", "Feinkost ".repeat(12).trim_end());
    let scenario = checking(PayeeOutcome::NoMatch)
        .payee_result_for("A-1", PayeeOutcome::Match)
        .payee_result_for("B-2", PayeeOutcome::CloseMatch { actual_name: on_record.clone() });

    let reports = reports::<F>(scenario);

    let [report] = reports.as_slice() else { panic!("one report: {reports:?}") };
    assert_eq!(listed(report), [("A-1", "RCVC"), ("B-2", "RVMC"), ("C-3", "RVNM")]);
    assert_eq!(counted(report), [("RCVC", 1), ("RVMC", 1), ("RVNM", 1)]);
    assert_eq!(report.group_status().map(Status::code), Some("RVCM"));
    assert!(report.original_message_id().is_some_and(|id| id != "NOTPROVIDED"), "of the document sent");
    assert_eq!(report.original_schema().map(|schema| schema.to_string()), Some("pain.001.001.09".to_owned()));
    let entry = &report.transactions()[1];
    assert_eq!(entry.creditor_name(), Some("Bär & Söhne"));
    assert_eq!(entry.creditor_iban(), Some(&fixtures::iban(fixtures::PAYEE_IBAN)));
    assert_eq!(entry.verified_name(), Some(on_record.as_str()));
}

fn a_batch_report_in_steps_lists_only_what_was_pending_and_is_no_match<F: Flavour>() {
    // [VOP D]: each step counts everything so far and lists only payments
    // that were pending before and are no match now.
    let pending = PayeeOutcome::pending(1, PayeeOutcome::NoMatch);
    let scenario = checking(pending.clone())
        .payee_interim(pending)
        .payee_result_for("A-1", PayeeOutcome::NotApplicable { reason: Some("Konto nicht prüfbar".to_owned()) })
        .payee_result_for("B-2", PayeeOutcome::pending(1, PayeeOutcome::Match));

    let in_steps = reports::<F>(scenario.clone().payee_report_stepwise(true));
    let whole = reports::<F>(scenario);

    let counts = [vec![("RVNA", 1), ("PDNG", 2)], vec![("RCVC", 1), ("RVNM", 1), ("RVNA", 1)]];
    for reports in [&in_steps, &whole] {
        assert_eq!(reports.iter().map(counted).collect::<Vec<_>>(), counts);
        assert_eq!(reports[0].group_status(), None, "still pending");
        assert_eq!(listed(&reports[0]), [("A-1", "RVNA"), ("B-2", "PDNG"), ("C-3", "PDNG")]);
    }
    assert_eq!(listed(&in_steps[1]), [("C-3", "RVNM")]);
    assert_eq!(listed(&whole[1]), [("A-1", "RVNA"), ("B-2", "RCVC"), ("C-3", "RVNM")]);
    assert_eq!(whole[1].transactions()[0].additional_information(), ["Konto nicht prüfbar"]);

    // A match is counted and not listed, also without a step before.
    let all_match = checking(PayeeOutcome::MatchConfirmationRequired).payee_report_stepwise(true);
    let report = &reports::<F>(all_match)[0];
    assert_eq!((listed(report), counted(report)), (vec![], vec![("RCVC", 3)]));
    assert_eq!(report.group_status().map(Status::code), Some("RCVC"));
}

fn the_report_on_a_single_transfer_names_nothing_but_its_result<F: Flavour>() {
    let outcome = PayeeOutcome::CloseMatch { actual_name: "Max Mustermann GmbH".to_owned() };
    let scenario = checking(outcome).payee_report_only(true).payee_report_stepwise(true);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let challenge = payee(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));

    // Byte for byte: tests replace it in the bank's answer.
    let expected = "<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.002.001.10\"><CstmrPmtStsRpt>\
                    <OrgnlPmtInfAndSts><TxInfAndSts><TxSts>RVMC</TxSts><StsRsnInf><AddtlInf>Max Mustermann GmbH\
                    </AddtlInf></StsRsnInf></TxInfAndSts></OrgnlPmtInfAndSts></CstmrPmtStsRpt></Document>";
    assert_eq!(challenge.check().report().map(|report| report.bytes()), Some(expected.as_bytes()));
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
