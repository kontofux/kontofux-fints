//! Verification of Payee, every outcome: the result is a challenge when the
//! user must decide, and travels with the TAN or approval prompt when not.
//! The flow is steered by the bank's return codes (ARCHITECTURE §10.1;
//! [VOP C.10.7], [VOP E.8.1]).

use std::time::Duration;

use kontofux_fints::Error;
use kontofux_fints::error::DialogFate;
use kontofux_fints::error::NotOffered;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{Accounts, BatchTransfer, CreditTransfer};
use kontofux_fints::sca::{Challenge, PayeeCheck, PayeeStatus, Step};
use kontofux_fints_testkit::bank::{
    At, MockAccount, MockBank, MockTanMethod, PayeeOutcome, Reshape, Scenario, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, decoupled, done, payee, session, tan, transfer};
use crate::support::{Driver, Flavour};

/// The bank's notice about authorising despite a deviation.
const NOTICE: &str = "Wenn Sie den Auftrag trotz Abweichung freigeben, haftet die Bank nicht für eine Fehlleitung.";

fn checking(outcome: PayeeOutcome) -> Scenario {
    Scenario::new().payee_check(outcome).payee_notice(NOTICE)
}

/// The executed order went through a confirmed check, unchanged.
fn executed_after_confirmation(bank: &MockBank) {
    let ledger = bank.ledger();
    assert_eq!(ledger.executed().len(), 1);
    assert!(ledger.executed()[0].payee_confirmed());
    assert_eq!(ledger.payee_confirmations(), 1);
    // The confirmation resubmits the identical order [VOP E.8.1 (4)].
    assert_eq!(ledger.submissions(Transaction::CreditTransfer), 2);
    assert_eq!(ledger.executed()[0].document(), fixtures::transfer_document(1250, "E2E-1").xml());
}

both_drivers!(
    a_match_needs_no_decision_and_travels_with_the_tan_prompt,
    a_match_travels_with_the_approval_request,
    a_close_match_is_the_users_decision_and_names_the_account_holder,
    confirming_resubmits_the_identical_order_and_leads_to_the_tan,
    no_match_declined_by_the_user_abandons_the_order,
    not_applicable_is_the_users_decision,
    a_result_still_being_computed_is_asked_for_again,
    a_result_that_comes_while_the_check_goes_on_is_not_lost,
    an_interim_result_is_offered_whatever_says_that_the_check_goes_on,
    an_interim_result_survives_a_restart,
    an_interim_result_of_a_batch_is_in_its_report,
    a_bank_that_waives_the_check_executes_at_once,
    a_void_approval_after_a_match_is_handled_like_a_deviation,
    a_batch_check_comes_as_a_report,
    the_check_says_whether_its_notice_is_structured,
    a_batch_that_waives_the_check_shows_the_notice_and_is_not_checked,
    waiving_the_check_where_the_account_does_not_permit_it_is_refused_before_sending,
);

/// The opt-out notice of the tests.
const OPT_OUT_NOTICE: &str = "Ohne Namensabgleich haften Sie für Fehlleitungen.";

/// A batch of the test transfer that waives the payee check.
fn waiving_batch() -> BatchTransfer {
    BatchTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1")).without_payee_verification()
}

fn a_match_needs_no_decision_and_travels_with_the_tan_prompt<F: Flavour>() {
    let (bank, mut access) = session::<F>(checking(PayeeOutcome::Match));
    let credentials = fixtures::credentials();

    let challenge = tan(access.execute(&credentials, transfer(1)));
    let check = challenge.prompt().payee().expect("the result with the TAN prompt").clone();
    let receipt = done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert_eq!(check.status(), &PayeeStatus::Match);
    assert_eq!(receipt.value().payee().map(|check| check.status()), Some(&PayeeStatus::Match));
    let ledger = bank.ledger();
    assert_eq!((ledger.payee_checks(), ledger.payee_confirmations()), (1, 0));
    assert_eq!(ledger.executed().len(), 1);
}

fn a_match_travels_with_the_approval_request<F: Flavour>() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let (_bank, mut access) = session::<F>(checking(PayeeOutcome::Match).tan_method(method));

    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));

    // The standard asks to show a positive result next to the approval
    // request [VOP E.8.1 (3)].
    assert_eq!(challenge.prompt().payee().map(|check| check.status()), Some(&PayeeStatus::Match));
}

fn a_close_match_is_the_users_decision_and_names_the_account_holder<F: Flavour>() {
    let outcome = PayeeOutcome::CloseMatch { actual_name: "Max Mustermann GmbH".to_owned() };
    let (bank, mut access) = session::<F>(checking(outcome));

    let challenge = payee(access.execute(&fixtures::credentials(), transfer(1)));

    let check = challenge.check();
    assert_eq!(check.status(), &PayeeStatus::CloseMatch { actual_name: Some("Max Mustermann GmbH".to_owned()) });
    assert_eq!(check.notice(), Some(NOTICE), "the notice must be shown unaltered");
    // [VOP C.10.7.1.1] "VOP-ID gültig bis" without a time: to the day's end.
    let until = check.valid_until().expect("the bank names the validity");
    assert_eq!((until.date(), until.time()), (fixtures::date(12, 31), kontofux_fints::types::Time::END_OF_DAY));
    assert!(bank.ledger().executed().is_empty());
}

fn confirming_resubmits_the_identical_order_and_leads_to_the_tan<F: Flavour>() {
    let (bank, mut access) = session::<F>(checking(PayeeOutcome::NoMatch));
    let credentials = fixtures::credentials();
    let challenge = payee(access.execute(&credentials, transfer(1)));
    assert_eq!(challenge.check().status(), &PayeeStatus::NoMatch);

    let tan_challenge = tan(access.resume(&credentials, challenge.confirm()));
    done(access.resume(&credentials, tan_challenge.answer(fixtures::tan())));

    executed_after_confirmation(&bank);
}

fn no_match_declined_by_the_user_abandons_the_order<F: Flavour>() {
    let (bank, mut access) = session::<F>(checking(PayeeOutcome::NoMatch));
    let credentials = fixtures::credentials();
    let challenge = payee(access.execute(&credentials, transfer(1)));
    let sent = flow::messages(&bank);

    let error = access.resume(&credentials, challenge.cancel()).unwrap_err();

    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent, "cancelling sends nothing");
    assert!(bank.ledger().executed().is_empty());
    done(access.execute(&credentials, Accounts::all()));
}

fn not_applicable_is_the_users_decision<F: Flavour>() {
    let outcome = PayeeOutcome::NotApplicable { reason: Some("Konto nicht erreichbar".to_owned()) };
    let (bank, mut access) = session::<F>(checking(outcome));
    let credentials = fixtures::credentials();

    let challenge = payee(access.execute(&credentials, transfer(1)));
    let reason = Some("Konto nicht erreichbar".to_owned());
    assert_eq!(challenge.check().status(), &PayeeStatus::NotApplicable { reason }, "the bank's reason, unaltered");
    flow::complete(&mut access, Step::Challenge(Challenge::Payee(challenge))).unwrap();

    executed_after_confirmation(&bank);
}

fn a_result_still_being_computed_is_asked_for_again<F: Flavour>() {
    let outcome = PayeeOutcome::Pending {
        rounds: 2,
        wait: Duration::from_secs(3),
        result: Box::new(PayeeOutcome::CloseMatch { actual_name: "Max Mustermann GmbH".to_owned() }),
    };
    let (bank, mut access) = session::<F>(checking(outcome));
    let credentials = fixtures::credentials();

    let mut challenge = payee(access.execute(&credentials, transfer(1)));
    let mut statuses = Vec::new();
    while let PayeeStatus::Pending { wait } = challenge.check().status() {
        statuses.push(*wait);
        challenge = payee(access.resume(&credentials, challenge.poll()));
    }

    assert_eq!(statuses, [Duration::from_secs(3), Duration::from_secs(3)]);
    assert!(matches!(challenge.check().status(), PayeeStatus::CloseMatch { .. }));
    assert_eq!(bank.ledger().payee_checks(), 3);
    assert!(bank.ledger().executed().is_empty(), "polling for the result executes nothing");
}

/// The interim outcomes a bank may report, with what the check offers.
fn interim_outcomes() -> [(PayeeOutcome, Option<PayeeStatus>); 5] {
    let name = "Max Mustermann GmbH".to_owned();
    let reason = Some("Konto nicht erreichbar".to_owned());
    [
        (PayeeOutcome::NoMatch, Some(PayeeStatus::NoMatch)),
        (
            PayeeOutcome::CloseMatch { actual_name: name.clone() },
            Some(PayeeStatus::CloseMatch { actual_name: Some(name) }),
        ),
        (PayeeOutcome::NotApplicable { reason: reason.clone() }, Some(PayeeStatus::NotApplicable { reason })),
        (PayeeOutcome::Match, Some(PayeeStatus::Match)),
        // `PDNG` says no more than that the check goes on.
        (PayeeOutcome::pending(1, PayeeOutcome::Match), None),
    ]
}

fn a_result_that_comes_while_the_check_goes_on_is_not_lost<F: Flavour>() {
    // [VOP C.10.7.1.1] the check goes on until an answer has a VoP-ID, but
    // its answers may have a result before that: a warning must reach the
    // user, and the flow is the same as without it.
    for (outcome, interim) in interim_outcomes() {
        let scenario = checking(PayeeOutcome::pending(2, PayeeOutcome::NoMatch)).payee_interim(outcome.clone());
        let (bank, mut access) = session::<F>(scenario);
        let credentials = fixtures::credentials();

        let mut challenge = payee(access.execute(&credentials, transfer(1)));
        for _ in 0..2 {
            assert!(matches!(challenge.check().status(), PayeeStatus::Pending { .. }), "{outcome:?}");
            assert_eq!(challenge.check().interim(), interim.as_ref(), "{outcome:?}");
            challenge = payee(access.resume(&credentials, challenge.poll()));
        }

        assert_eq!(challenge.check().status(), &PayeeStatus::NoMatch, "{outcome:?}: the final result decides");
        assert_eq!(challenge.check().interim(), None, "{outcome:?}: the check is over");
        assert_eq!(bank.ledger().payee_checks(), 3);
        let challenge = tan(access.resume(&credentials, challenge.confirm()));
        done(access.resume(&credentials, challenge.answer(fixtures::tan())));
        assert_eq!(bank.ledger().executed().len(), 1);
    }
}

fn an_interim_result_is_offered_whatever_says_that_the_check_goes_on<F: Flavour>() {
    // 3093, 3040 and the polling id each say so; banks do not send all of
    // them (Atruvia: no 3093).
    let (pending, continued) = (ReturnCode::PAYEE_CHECK_PENDING, ReturnCode::new(3040).unwrap());
    for removed in [vec![], vec![pending], vec![continued], vec![pending, continued]] {
        let scenario = checking(PayeeOutcome::pending(1, PayeeOutcome::Match))
            .payee_interim(PayeeOutcome::NoMatch)
            .reshape(At::Transaction(Transaction::CreditTransfer), removed.iter().copied().map(Reshape::Remove));
        let (_bank, mut access) = session::<F>(scenario);

        let challenge = payee(access.execute(&fixtures::credentials(), transfer(1)));

        assert!(matches!(challenge.check().status(), PayeeStatus::Pending { .. }), "without {removed:?}");
        assert_eq!(challenge.check().interim(), Some(&PayeeStatus::NoMatch), "without {removed:?}");
    }
}

fn an_interim_result_survives_a_restart<F: Flavour>() {
    let name = "Max Mustermann GmbH";
    let scenario = checking(PayeeOutcome::pending(1, PayeeOutcome::NoMatch))
        .payee_interim(PayeeOutcome::CloseMatch { actual_name: name.to_owned() });
    let (_bank, mut access) = session::<F>(scenario);
    let challenge = payee(access.execute(&fixtures::credentials(), transfer(1)));

    let loaded = Challenge::<CreditTransfer>::from_bytes(&challenge.to_bytes()).unwrap();

    let Challenge::Payee(loaded) = loaded else { panic!("a payee challenge") };
    assert_eq!(loaded.check(), challenge.check());
    assert_eq!(loaded.check().interim(), Some(&PayeeStatus::CloseMatch { actual_name: Some(name.to_owned()) }));
    assert!(!format!("{:?}", loaded.check()).contains("Mustermann"), "Debug names no person");
}

fn an_interim_result_of_a_batch_is_in_its_report<F: Flavour>() {
    let scenario = checking(PayeeOutcome::pending(1, PayeeOutcome::NoMatch)).payee_interim(PayeeOutcome::NoMatch);
    let (_bank, mut access) = session::<F>(scenario);
    let batch = BatchTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"));

    let challenge = payee(access.execute(&fixtures::credentials(), batch));

    assert!(matches!(challenge.check().status(), PayeeStatus::Pending { .. }));
    assert_eq!(challenge.check().interim(), None, "the report says it, per payment");
    let report = challenge.check().report().expect("the report so far");
    assert!(String::from_utf8_lossy(report.bytes()).contains("RVNM"));
}

fn a_bank_that_waives_the_check_executes_at_once<F: Flavour>() {
    let (bank, mut access) = session::<F>(checking(PayeeOutcome::Exempt));

    let receipt = done(access.execute(&fixtures::credentials(), transfer(1)));

    assert!(receipt.feedback().contains(ReturnCode::PAYEE_CONFIRMATION_NOT_NEEDED));
    assert!(receipt.feedback().contains(ReturnCode::SCA_EXEMPT));
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_void_approval_after_a_match_is_handled_like_a_deviation<F: Flavour>() {
    let (bank, mut access) = session::<F>(checking(PayeeOutcome::MatchConfirmationRequired));
    let credentials = fixtures::credentials();

    // Code 3945 although the name matches: the codes steer, not the result.
    let challenge = payee(access.execute(&credentials, transfer(1)));
    assert_eq!(challenge.check().status(), &PayeeStatus::Match);
    let tan_challenge = tan(access.resume(&credentials, challenge.confirm()));
    done(access.resume(&credentials, tan_challenge.answer(fixtures::tan())));

    executed_after_confirmation(&bank);
}

fn a_batch_check_comes_as_a_report<F: Flavour>() {
    let (_bank, mut access) = session::<F>(checking(PayeeOutcome::NoMatch));
    let batch = BatchTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"));

    let challenge = payee(access.execute(&fixtures::credentials(), batch));

    // For batches the result per transaction is only in the payment status
    // report (pain.002) [VOP C.10.7.1.1].
    assert_eq!(challenge.check().status(), &PayeeStatus::SeeReport);
    assert!(challenge.check().report().is_some());
}

fn the_check_says_whether_its_notice_is_structured<F: Flavour>() {
    // "Aufklärungstext strukturiert" (BPD): with J the notice may carry
    // <br>, <p>, <b>, … marks to render; with N it is plain text [VOP D].
    let notice = "Bitte beachten:<br><b>Die Bank haftet nicht.</b>";
    let outcome = PayeeOutcome::NoMatch;
    for structured in [true, false] {
        let scenario =
            Scenario::new().payee_check(outcome.clone()).payee_notice(notice).payee_notice_structured(structured);
        let (_bank, mut access) = session::<F>(scenario);

        let challenge = payee(access.execute(&fixtures::credentials(), transfer(1)));

        assert_eq!(challenge.check().notice(), Some(notice), "the marks are passed on, never interpreted");
        assert_eq!(challenge.check().notice_is_structured(), structured);
    }
}

fn a_batch_that_waives_the_check_shows_the_notice_and_is_not_checked<F: Flavour>() {
    // HKVOO goes with the batch; the bank answers with the opt-out notice,
    // which the user must see before authorising [VOP C.10.7.2].
    let scenario = checking(PayeeOutcome::NoMatch).payee_opt_out_notice(OPT_OUT_NOTICE);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let mut seen: Vec<PayeeCheck> = Vec::new();
    let mut step = access.execute(&credentials, waiving_batch()).unwrap();
    while let Step::Challenge(challenge) = step {
        match &challenge {
            Challenge::Payee(payee) => seen.push(payee.check().clone()),
            Challenge::Tan(tan) => seen.extend(tan.prompt().payee().cloned()),
            Challenge::Decoupled(decoupled) => seen.extend(decoupled.prompt().payee().cloned()),
            other => panic!("unexpected {other:?}"),
        }
        step = access.resume(&credentials, flow::answer(challenge)).unwrap();
    }

    let waived = seen.iter().find(|check| check.status() == &PayeeStatus::Waived).expect("the opt-out notice");
    assert_eq!(waived.notice(), Some(OPT_OUT_NOTICE));
    let ledger = bank.ledger();
    assert_eq!((ledger.payee_opt_outs(), ledger.payee_checks()), (1, 0), "waived, so not checked");
    assert_eq!(ledger.executed().len(), 1);
    assert!(ledger.executed()[0].payee_waived());
}

fn waiving_the_check_where_the_account_does_not_permit_it_is_refused_before_sending<F: Flavour>() {
    // Opt-out is for non-consumers only; the UPD say for which accounts
    // ("erlaubte Geschäftsvorfälle") [VOP C.10.7.2].
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(Transaction::PayeeOptOut);
    let scenario = checking(PayeeOutcome::Match).accounts(vec![account]).payee_opt_out_notice(OPT_OUT_NOTICE);
    let (bank, mut access) = session::<F>(scenario);
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), waiving_batch()).unwrap_err();

    let expected = Transaction::PayeeOptOut.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::NotPermitted { segment }) if *segment == expected),
        "{error:?}"
    );
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent);
}
