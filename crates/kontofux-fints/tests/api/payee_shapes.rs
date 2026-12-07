//! Verification of Payee in the shapes real banks answer in
//! (`Scenario::reshape`): a warning for the message, 3945 on another
//! segment, the Atruvia polling answer, a result without reference, the
//! confirmation of a match without 3091, a status request answered without
//! codes ([VOP E.8.1]).

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::sca::PayeeStatus;
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{At, MockTanMethod, PayeeOutcome, Reshape, Scenario, Target, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{decoupled, done, payee, session, tan, transfer};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_warning_for_the_message_does_not_put_a_checked_order_in_doubt,
    a_warning_for_the_message_does_not_hide_a_deviation,
    a_void_hktan_reported_on_another_segment_asks_for_the_users_decision,
    a_void_hktan_without_a_usable_result_is_not_executed,
    a_result_without_reference_is_read,
    the_atruvia_polling_answer_is_a_pending_result,
    a_match_without_3091_is_confirmed_with_the_tan,
    a_status_request_answered_without_codes_is_still_pending,
    a_vop_id_with_3091_and_no_result_reports_no_deviation,
);

const HKVPP: SegmentId = SegmentId::from_static("HKVPP");
const HIVPP: SegmentId = SegmentId::from_static("HIVPP");

fn checking(outcome: PayeeOutcome, edits: Vec<Reshape>) -> Scenario {
    Scenario::new().payee_check(outcome).reshape(At::Transaction(Transaction::CreditTransfer), edits)
}

fn a_warning_for_the_message_does_not_put_a_checked_order_in_doubt<F: Flavour>() {
    // [Codes B.3] 3060 "Teilweise liegen Warnungen vor"; the order's
    // verdict runs after the challenge.
    let scenario = checking(PayeeOutcome::Match, vec![Reshape::MessageCode(ReturnCode::PARTLY_WARNINGS)]);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let challenge = tan(access.execute(&credentials, transfer(1)));
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_warning_for_the_message_does_not_hide_a_deviation<F: Flavour>() {
    let scenario = checking(PayeeOutcome::NoMatch, vec![Reshape::MessageCode(ReturnCode::PARTLY_WARNINGS)]);
    let (_bank, mut access) = session::<F>(scenario);

    let challenge = payee(access.execute(&fixtures::credentials(), transfer(1)));

    assert_eq!(challenge.check().status(), &PayeeStatus::NoMatch);
}

fn a_void_hktan_reported_on_another_segment_asks_for_the_users_decision<F: Flavour>() {
    // [VOP E.8.1 (5)] names the HKTAN; Commerzbank puts 3945 elsewhere
    // (python-fints PR 223).
    for target in [Target::Segment(HKVPP), Target::Message] {
        let scenario = checking(PayeeOutcome::NoMatch, vec![Reshape::Move(ReturnCode::APPROVAL_VOID, target)]);
        let (bank, mut access) = session::<F>(scenario);
        let credentials = fixtures::credentials();

        let challenge = payee(access.execute(&credentials, transfer(1)));
        let challenge = tan(access.resume(&credentials, challenge.confirm()));
        done(access.resume(&credentials, challenge.answer(fixtures::tan())));

        assert_eq!(bank.ledger().executed().len(), 1, "{target:?}");
        assert_eq!(bank.ledger().payee_confirmations(), 1);
    }
}

fn a_void_hktan_without_a_usable_result_is_not_executed<F: Flavour>() {
    // [VOP E.8.1 (5)] 3945: the HKTAN is void, the order not executed;
    // without a result to decide on, it is never reported as executed.
    let scenario = checking(PayeeOutcome::NoMatch, vec![Reshape::Omit(HIVPP)]);
    let (bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert_eq!(error.order_fate(), kontofux_fints::outcome::OrderFate::NotExecuted, "{error:?}");
    assert!(bank.ledger().executed().is_empty());
}

fn a_result_without_reference_is_read<F: Flavour>() {
    // A missing "Bezugssegment" is tolerated for HIVPP as for HITAN.
    let scenario = checking(PayeeOutcome::NoMatch, vec![Reshape::Unreferenced(HIVPP)]);
    let (_bank, mut access) = session::<F>(scenario);

    let challenge = payee(access.execute(&fixtures::credentials(), transfer(1)));

    assert_eq!(challenge.check().status(), &PayeeStatus::NoMatch);
}

fn the_atruvia_polling_answer_is_a_pending_result<F: Flavour>() {
    // [VOP C.10.7.1.1] "bis eine abschließende Antwort (HIVPP mit VOP-ID)
    // vorliegt": Atruvia banks send a polling id and 3040 with 3905, 3945
    // and 3060, never 3093 (python-fints #220).
    let edits = vec![
        Reshape::Remove(ReturnCode::PAYEE_CHECK_PENDING),
        Reshape::add(Target::Segment(HKVPP), ReturnCode::new(3905).unwrap()),
        Reshape::MessageCode(ReturnCode::PARTLY_WARNINGS),
    ];
    let (bank, mut access) = session::<F>(checking(PayeeOutcome::pending(1, PayeeOutcome::NoMatch), edits));
    let credentials = fixtures::credentials();

    let pending = payee(access.execute(&credentials, transfer(1)));
    assert!(matches!(pending.check().status(), PayeeStatus::Pending { .. }));
    let decision = payee(access.resume(&credentials, pending.poll()));
    assert_eq!(decision.check().status(), &PayeeStatus::NoMatch);
    let challenge = tan(access.resume(&credentials, decision.confirm()));
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert_eq!(bank.ledger().payee_checks(), 2, "the check and one poll with polling id and touchdown");
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_match_without_3091_is_confirmed_with_the_tan<F: Flavour>() {
    // [VOP E.8.1 (3)] only 3091 waives HKVPA; without it the VoP-ID is
    // confirmed with the answer to the challenge.
    let (bank, mut access) = session::<F>(Scenario::new().payee_check(PayeeOutcome::MatchConfirmedWithTan));
    let credentials = fixtures::credentials();

    let challenge = tan(access.execute(&credentials, transfer(1)));
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert_eq!(bank.ledger().payee_confirmations(), 1, "HKVPA went with the TAN");
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_status_request_answered_without_codes_is_still_pending<F: Flavour>() {
    // [PINTAN B.4.2.2] 3956 while pending; Deutsche Bank answers with
    // warnings only until the user approved.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(2);
    let edits = [Reshape::Remove(ReturnCode::DECOUPLED_PENDING), Reshape::MessageCode(ReturnCode::PARTLY_WARNINGS)];
    let scenario = Scenario::new().tan_method(method).reshape(At::StatusRequest, edits);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let challenge = decoupled(access.execute(&credentials, transfer(1)));
    let again = decoupled(access.resume(&credentials, challenge.poll()));
    let again = decoupled(access.resume(&credentials, again.poll()));
    done(access.resume(&credentials, again.poll()));

    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_vop_id_with_3091_and_no_result_reports_no_deviation<F: Flavour>() {
    // Sparkassen answer a match inline: `HIVPP` with the VoP-ID only, 3091
    // and the push approval already started (GiroCrab #1120, #1507,
    // 2026-11-19/21; python-fints #220). [Codes B.3] 3091 "Es sind keine
    // Namensabweichungen aufgetreten".
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "pushTAN");
    let scenario = Scenario::new().tan_method(method).payee_check(PayeeOutcome::Match).payee_result_omitted(true);
    let scenario =
        scenario.reshape(At::Transaction(Transaction::CreditTransfer), [Reshape::Remove(ReturnCode::PAYEE_MATCH)]);
    let (_bank, mut access) = session::<F>(scenario);

    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));

    // [Codes B.1] 0025 also means "Namensabgleich wird noch nicht
    // durchgeführt": a code alone is no verified match.
    let status = challenge.prompt().payee().map(|check| check.status().clone());
    assert!(matches!(status, Some(PayeeStatus::NoDeviationReported { text: Some(_) })), "{status:?}");
}
