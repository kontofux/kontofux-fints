//! What an order's answer means, in the shapes real banks answer in
//! (`Scenario::reshape`): a challenge is a challenge wherever its code sits,
//! acceptance is never the default, a refused TAN is typed, and a dialog
//! that an error leaves open at the bank is ended (docs/API.md §4.1).

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::{DialogFate, DoubtReason, ProtocolError, TanProblem};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::Balance;
use kontofux_fints::outcome::{OrderFate, OrderOutcome, order_outcome};
use kontofux_fints::sca::Step;
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{
    At, Fault, MockBalance, MockBank, MockTanMethod, Reshape, Sca, Scenario, Target, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, decoupled, done, session, tan, transfer};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_tan_demand_on_the_order_segment_is_a_challenge_not_an_execution,
    an_approval_demand_on_the_order_segment_is_a_decoupled_challenge,
    an_approval_demand_on_hkidn_is_the_logins_challenge,
    a_hitan_with_an_order_reference_and_no_code_is_a_challenge,
    a_tan_demand_of_a_decoupled_method_is_an_approval,
    an_order_without_a_code_that_accepts_it_is_in_doubt_and_its_dialog_ended,
    a_read_without_its_result_is_a_protocol_error_and_its_dialog_ended,
    a_tan_refused_on_the_signature_tail_is_a_wrong_tan,
    a_used_tan_and_a_late_tan_are_told_apart,
    the_outcome_of_an_order_call_follows_from_its_result,
    an_order_with_hktan_and_a_success_only_for_the_message_is_in_doubt,
    warnings_alone_for_an_order_with_hktan_leave_it_in_doubt,
);

const HKCCS: SegmentId = SegmentId::from_static("HKCCS");
const HKIDN: SegmentId = SegmentId::from_static("HKIDN");
const HKTAN: SegmentId = SegmentId::from_static("HKTAN");

/// The transfer's answer is reshaped by `edits`.
fn transfer_answer(scenario: Scenario, edits: impl IntoIterator<Item = Reshape>) -> Scenario {
    scenario.reshape(At::Transaction(Transaction::CreditTransfer), edits)
}

fn a_tan_demand_on_the_order_segment_is_a_challenge_not_an_execution<F: Flavour>() {
    // [PINTAN B.6.1] 0030 answers "die Einreichung einer Auftragsnachricht";
    // [Codes B.1] names "Auftrag" as its reference. Consorsbank puts it on
    // the order segment.
    let scenario = transfer_answer(Scenario::new(), [Reshape::Move(ReturnCode::SCA_REQUIRED, Target::Segment(HKCCS))]);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let challenge = tan(access.execute(&credentials, transfer(1)));
    assert!(bank.ledger().executed().is_empty(), "the bank waits for the TAN");
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_approval_demand_on_the_order_segment_is_a_decoupled_challenge<F: Flavour>() {
    // Consorsbank: 0030 together with 3955 on HKCCS.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let edits = [
        Reshape::Move(ReturnCode::DECOUPLED_REQUESTED, Target::Segment(HKCCS)),
        Reshape::add(Target::Segment(HKCCS), ReturnCode::SCA_REQUIRED),
    ];
    let (bank, mut access) = session::<F>(transfer_answer(Scenario::new().tan_method(method), edits));

    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));

    assert!(bank.ledger().executed().is_empty());
    done(access.resume(&fixtures::credentials(), challenge.poll()));
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_approval_demand_on_hkidn_is_the_logins_challenge<F: Flavour>() {
    // Consorsbank puts 3955 of the dialog initialisation on HKIDN.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let scenario = Scenario::new()
        .tan_method(method)
        .login_sca(Sca::Required)
        .reshape(At::Login, [Reshape::Move(ReturnCode::DECOUPLED_REQUESTED, Target::Segment(HKIDN))]);
    let bank = MockBank::new(scenario);
    let mut access = flow::ready::<F>(&bank);

    let credentials = fixtures::credentials();
    let challenge = decoupled(access.open(&credentials));

    let Step::Done(_) = access.resume(&credentials, challenge.poll()).unwrap() else {
        panic!("approved at the first poll");
    };
    access.end(&credentials).unwrap();
}

fn a_hitan_with_an_order_reference_and_no_code_is_a_challenge<F: Flavour>() {
    // [PINTAN B.4.3.3 (A)] only the fillers "noref"/"nochallenge" say that
    // no authentication follows; a real order reference waits for one.
    let scenario = transfer_answer(Scenario::new(), [Reshape::Remove(ReturnCode::SCA_REQUIRED)]);
    let (bank, mut access) = session::<F>(scenario);

    tan(access.execute(&fixtures::credentials(), transfer(1)));

    assert!(bank.ledger().executed().is_empty());
}

fn a_tan_demand_of_a_decoupled_method_is_an_approval<F: Flavour>() {
    // [PINTAN B.4.2.2.1] step 1a: 0030 alone with a decoupled method; the
    // method says how it is approved.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let edits = [
        Reshape::Remove(ReturnCode::DECOUPLED_REQUESTED),
        Reshape::add(Target::Segment(HKTAN), ReturnCode::SCA_REQUIRED),
    ];
    let (_bank, mut access) = session::<F>(transfer_answer(Scenario::new().tan_method(method), edits));

    decoupled(access.execute(&fixtures::credentials(), transfer(1)));
}

fn an_order_without_a_code_that_accepts_it_is_in_doubt_and_its_dialog_ended<F: Flavour>() {
    // [Formals B.7.5.2] a warning alone leaves the status "nicht eindeutig
    // bestimmbar"; [Formals C.4] "Jeder Dialog ist durch eine
    // Dialogendenachricht zu beenden".
    let scenario = Scenario::new()
        .sca(Transaction::CreditTransfer, Sca::Exempt)
        .fault(At::Transaction(Transaction::CreditTransfer), Fault::WithoutOrderCodes);
    let (bank, mut access) = session::<F>(scenario);
    let ended = bank.ledger().dialogs_ended();

    let result = access.execute(&fixtures::credentials(), transfer(1));

    assert_eq!(order_outcome(&result), OrderOutcome::InDoubt);
    let error = result.unwrap_err();
    let Error::InDoubt(doubt) = &error else { panic!("expected in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::AnswerOpen);
    assert!(doubt.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::PARTLY_WARNINGS)));
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert!(access.dialog_state() == DialogState::Closed);
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1, "HKEND was sent");
}

fn a_read_without_its_result_is_a_protocol_error_and_its_dialog_ended<F: Flavour>() {
    // An error after the answer proved to belong to the dialog keeps
    // the dialog open at the bank; the driver ends it.
    let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    let scenario = Scenario::new()
        .balance(balance)
        .reshape(At::Transaction(Transaction::Balance), [Reshape::Omit(SegmentId::from_static("HISAL"))]);
    let (bank, mut access) = session::<F>(scenario);
    let ended = bank.ledger().dialogs_ended();

    let error = access.execute(&fixtures::credentials(), Balance::of(fixtures::account())).unwrap_err();

    assert!(matches!(error, Error::Protocol(ProtocolError::MissingSegment(_))), "{error:?}");
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1, "HKEND was sent");
}

/// The test transfer's TAN answered with the bank's codes reshaped by
/// `edits`.
fn tan_refused<F: Flavour>(edits: Vec<Reshape>) -> (MockBank, Error) {
    let (bank, mut access) = session::<F>(Scenario::new().reshape(At::Authorisation, edits));
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    let error = access.resume(&credentials, challenge.answer(fixtures::wrong_tan())).unwrap_err();
    (bank, error)
}

fn a_tan_refused_on_the_signature_tail_is_a_wrong_tan<F: Flavour>() {
    // [Codes B.4] 9941 refers to the TAN element, which a message with
    // HKTAN process 2 carries in HNSHA [PINTAN B.9.7].
    let edits = vec![Reshape::Move(ReturnCode::TAN_INVALID, Target::Segment(SegmentId::from_static("HNSHA")))];
    let (bank, error) = tan_refused::<F>(edits);

    let Error::WrongTan(refusal) = &error else { panic!("expected a wrong TAN, got {error:?}") };
    assert_eq!(refusal.problem(), TanProblem::Wrong);
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert!(bank.ledger().executed().is_empty());
}

fn a_used_tan_and_a_late_tan_are_told_apart<F: Flavour>() {
    // [Codes B.4] 9943 "TAN bereits verbraucht", 9951 "Zeitüberschreitung".
    for (code, problem) in [(9943, TanProblem::AlreadyUsed), (9951, TanProblem::TimedOut)] {
        let code = ReturnCode::new(code).unwrap();
        let edits = vec![Reshape::Remove(ReturnCode::TAN_INVALID), Reshape::add(Target::Segment(HKTAN), code)];
        let (_bank, error) = tan_refused::<F>(edits);
        let Error::WrongTan(refusal) = &error else { panic!("expected a wrong TAN, got {error:?}") };
        assert_eq!(refusal.problem(), problem, "{code}");
    }
}

fn the_outcome_of_an_order_call_follows_from_its_result<F: Flavour>() {
    // docs/API.md §4.1: one rule answers "what happened to my order".
    let (_bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    let challenged = access.execute(&credentials, transfer(1));
    assert_eq!(order_outcome(&challenged), OrderOutcome::AwaitingUser);
    let challenge = tan(challenged);
    let accepted = access.resume(&credentials, challenge.answer(fixtures::tan()));
    assert_eq!(order_outcome(&accepted), OrderOutcome::Accepted);

    let challenge = tan(access.execute(&credentials, transfer(2)));
    let refused = access.resume(&credentials, challenge.answer(fixtures::wrong_tan()));
    assert_eq!(order_outcome(&refused), OrderOutcome::NotExecuted);
}

/// The exempt transfer (`HKTAN` process 4, 3076), its answer reshaped by
/// `edits`: the error, and whether the bank executed it.
fn exempt_transfer_answered<F: Flavour>(edits: Vec<Reshape>) -> (Error, usize, usize) {
    let scenario = Scenario::new()
        .sca(Transaction::CreditTransfer, Sca::Exempt)
        .reshape(At::Transaction(Transaction::CreditTransfer), edits);
    let (bank, mut access) = session::<F>(scenario);
    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();
    (error, access.orders_in_doubt().len(), bank.ledger().executed().len())
}

fn an_order_with_hktan_and_a_success_only_for_the_message_is_in_doubt<F: Flavour>() {
    // [Formals B.7.5.2] "Pro Auftrag (Segment) muss im Erfolgsfall genau eine
    // Erfolgsmeldung … eingestellt werden"; with HKTAN only a code for the
    // order, its HKTAN or 3076 accepts it (the flow-level
    // guard of `explicitly_accepted`).
    let edits = vec![Reshape::Clear(Target::Segment(HKCCS)), Reshape::Clear(Target::Segment(HKTAN))];

    let (error, in_doubt, executed) = exempt_transfer_answered::<F>(edits);

    let Error::InDoubt(doubt) = &error else { panic!("expected in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::AnswerOpen);
    assert_eq!((in_doubt, executed), (1, 1));
}

fn warnings_alone_for_an_order_with_hktan_leave_it_in_doubt<F: Flavour>() {
    // [Formals B.7.5.2] "Das Senden einer Warnung ohne kombinierte Erfolgs-
    // bzw. Fehlermeldung ist nur für den Fall der Teilausführung sinnvoll";
    // a payee-check code misplaced on the order segment.
    let edits = vec![
        Reshape::Clear(Target::Segment(HKCCS)),
        Reshape::Clear(Target::Segment(HKTAN)),
        Reshape::add(Target::Segment(HKCCS), ReturnCode::PAYEE_RESULT),
    ];

    let (error, in_doubt, _) = exempt_transfer_answered::<F>(edits);

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(in_doubt, 1);
}
