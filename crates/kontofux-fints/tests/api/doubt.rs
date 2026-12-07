//! Orders in doubt and accepted orders: from the moment an order may leave
//! the machine until the application acknowledges it, the store holds it as
//! in doubt, as the pending challenge, or as accepted (ARCHITECTURE §11.1,
//! the failure matrix; GUIDE "An order in doubt").

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::{DialogFate, DoubtReason, ProtocolError};
use kontofux_fints::feedback::Diagnostic;
use kontofux_fints::feedback::{Reply, ReturnCode};
use kontofux_fints::op::{Accounts, CreditTransfer, OperationKind, OrderReceipt};
use kontofux_fints::outcome::OrderFate;
use kontofux_fints::outcome::OrderStage;
use kontofux_fints::sca::Step;
use kontofux_fints::store::Kind;
use kontofux_fints::transport::Delivery;
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockTanMethod, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::{MemoryStore, StoreFault};

use crate::support::driver::Stepped;
use crate::support::flow::{self, done, tan, transfer};
use crate::support::{Driver, Flavour};

/// A bank of `scenario`, a store, and an access loaded from it, set up
/// and logged in.
fn stored<F: Flavour>(scenario: Scenario) -> (MockBank, MemoryStore, F::Access<MemoryStore>) {
    let bank = MockBank::new(scenario);
    let store = MemoryStore::new();
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    (bank, store, access)
}

/// What a new process finds in `store`.
fn restart<F: Flavour>(bank: &MockBank, store: &MemoryStore) -> F::Access<MemoryStore> {
    F::load(bank.setup(), bank, store.clone()).unwrap()
}

fn exempt() -> Scenario {
    Scenario::new().sca(Transaction::CreditTransfer, Sca::Exempt)
}

/// Sends the TAN of the test transfer; returns what `resume` returned.
fn authorise<D: Driver>(access: &mut D) -> Stepped<Reply<OrderReceipt>, CreditTransfer> {
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    access.resume(&credentials, challenge.answer(fixtures::tan()))
}

both_drivers!(
    a_lost_answer_to_a_tan_makes_the_order_indeterminate_and_lists_it,
    an_order_in_doubt_survives_a_restart_until_it_is_resolved,
    a_lost_answer_to_an_exempt_order_is_in_doubt_at_submission,
    a_lost_answer_to_a_status_request_is_in_doubt_at_the_status_request,
    an_answer_that_never_left_comes_back_as_the_same_challenge,
    an_unreadable_answer_to_an_order_keeps_it_in_doubt,
    an_accepted_order_is_kept_until_the_application_acknowledges_it,
    an_order_whose_intent_cannot_be_written_is_not_sent,
    an_answer_whose_intent_cannot_be_written_comes_back_unsent,
    a_failed_write_after_the_acceptance_is_no_error,
    a_challenge_whose_write_fails_is_handed_out_all_the_same,
    new_orders_are_refused_while_the_record_is_full_of_orders_in_doubt,
    accepted_orders_are_never_dropped_and_fill_the_record,
    without_a_store_the_error_and_the_record_report_the_doubt,
    an_order_that_never_left_is_not_in_doubt,
    an_unsent_order_whose_intent_cannot_be_removed_stays_in_doubt_in_the_store,
    a_crash_while_the_order_is_sent_leaves_it_in_doubt,
    a_crash_after_the_bank_executed_leaves_the_order_in_doubt,
    a_challenge_whose_write_failed_leaves_the_order_in_doubt_in_the_store,
    a_declined_order_leaves_nothing_pending,
    an_acknowledgement_that_cannot_be_written_changes_nothing,
    an_approved_order_whose_status_request_finds_the_dialog_gone_stays_in_doubt,
    a_status_request_in_a_new_dialog_that_the_bank_refuses_keeps_the_order_in_doubt,
    a_cancelled_approval_keeps_the_order_in_doubt,
    a_tan_answer_the_bank_refuses_as_a_whole_is_safe_to_resubmit,
    an_order_answer_without_a_code_for_the_order_is_in_doubt,
    an_order_message_the_bank_refuses_as_a_whole_is_rejected_not_in_doubt,
    a_status_unknown_for_the_whole_message_keeps_the_order_in_doubt,
    a_discarded_approval_keeps_the_order_in_doubt,
);

/// Runs `call` as a process that dies in it: the testkit's
/// [`Fault::Crash`] panics in the transport. Whatever the call left in
/// memory is abandoned; only the store survives.
fn crashing<T>(call: impl FnOnce() -> T) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(call));
    assert!(outcome.is_err(), "the transport was to crash");
}

fn a_lost_answer_to_a_tan_makes_the_order_indeterminate_and_lists_it<F: Flavour>() {
    let scenario = Scenario::new().fault(At::Authorisation, Fault::ConnectionLost(Delivery::Unknown));
    let (bank, _store, mut access) = stored::<F>(scenario);

    let error = authorise(&mut access).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::NoAnswer);
    let Some(Error::Transport(transport)) = doubt.cause() else { panic!("the transport failure is the cause") };
    assert_eq!(transport.delivery(), Delivery::Unknown);
    assert_eq!(doubt.reference(), Some(&fixtures::order_ref(1)));
    assert_eq!(doubt.intent(), Some(access.orders_in_doubt()[0].id()), "the error names the record entry");
    assert_eq!(error.dialog(), DialogFate::Unknown);
    assert!(access.dialog_state() == DialogState::Closed);
    let in_doubt = access.orders_in_doubt();
    assert_eq!(in_doubt.len(), 1);
    assert_eq!(in_doubt[0].reference(), Some(&fixtures::order_ref(1)));
    assert_eq!(in_doubt[0].order().kind(), OperationKind::CreditTransfer);
    assert_eq!(in_doubt[0].order().stage(), OrderStage::Authorisation);
    assert_eq!(in_doubt[0].recorded_at(), fixtures::now());
    assert!(access.pending_challenge().is_none(), "the answered challenge cannot be answered twice");
    // It was in fact executed: that is what makes it a case for the user.
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_order_in_doubt_survives_a_restart_until_it_is_resolved<F: Flavour>() {
    let scenario = Scenario::new().fault(At::Authorisation, Fault::ConnectionLost(Delivery::Unknown));
    let (bank, store, mut access) = stored::<F>(scenario);
    authorise(&mut access).unwrap_err();
    drop(access);

    let mut restarted = restart::<F>(&bank, &store);
    let in_doubt = restarted.orders_in_doubt().to_vec();
    assert_eq!(in_doubt.len(), 1);
    assert_eq!(in_doubt[0].reference(), Some(&fixtures::order_ref(1)));
    let sent = flow::messages(&bank);

    assert!(restarted.resolve(in_doubt[0].id()).unwrap());
    assert!(!restarted.resolve(in_doubt[0].id()).unwrap(), "resolved once");
    assert!(restart::<F>(&bank, &store).orders_in_doubt().is_empty());
    assert_eq!(flow::messages(&bank), sent, "loading and resolving send nothing");
}

fn a_lost_answer_to_an_exempt_order_is_in_doubt_at_submission<F: Flavour>() {
    let scenario =
        exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::ConnectionLost(Delivery::Unknown));
    let (_bank, _store, mut access) = stored::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(access.orders_in_doubt()[0].order().stage(), OrderStage::Submission);
}

fn a_lost_answer_to_a_status_request_is_in_doubt_at_the_status_request<F: Flavour>() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let scenario =
        Scenario::new().tan_method(method).fault(At::StatusRequest, Fault::ConnectionLost(Delivery::Unknown));
    let (_bank, _store, mut access) = stored::<F>(scenario);
    let credentials = fixtures::credentials();
    let challenge = flow::decoupled(access.execute(&credentials, transfer(1)));

    let error = access.resume(&credentials, challenge.poll()).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(access.orders_in_doubt()[0].order().stage(), OrderStage::StatusRequest);
}

fn an_answer_that_never_left_comes_back_as_the_same_challenge<F: Flavour>() {
    let scenario = Scenario::new().fault(At::Authorisation, Fault::ConnectionLost(Delivery::NotSent));
    let (bank, _store, mut access) = stored::<F>(scenario);

    let again = flow::challenge(authorise(&mut access));

    assert!(matches!(again.not_sent(), Some(Error::Transport(_))), "{:?}", again.not_sent());
    assert!(access.orders_in_doubt().is_empty(), "nothing left: nothing in doubt");
    assert!(access.pending_challenge().is_some(), "the challenge is back in the store");
    assert!(bank.ledger().executed().is_empty());
    // Answered again, it goes through.
    flow::complete(&mut access, Step::Challenge(again)).unwrap();
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_unreadable_answer_to_an_order_keeps_it_in_doubt<F: Flavour>() {
    let scenario = Scenario::new().fault(At::Authorisation, Fault::Garbage);
    let (_bank, _store, mut access) = stored::<F>(scenario);

    let error = authorise(&mut access).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::UnreadableAnswer);
    assert!(matches!(doubt.cause(), Some(Error::Protocol(ProtocolError::Unreadable(_)))));
    assert_eq!(access.orders_in_doubt().len(), 1, "the order may have been executed (§11.1 row 14)");
}

fn an_accepted_order_is_kept_until_the_application_acknowledges_it<F: Flavour>() {
    let (bank, store, mut access) = stored::<F>(Scenario::new());
    let reply = done(authorise(&mut access));
    assert!(access.orders_in_doubt().is_empty() && access.pending_challenge().is_none());
    assert_eq!(access.accepted_orders().len(), 1);
    // The reply names the record of the accepted order: what the
    // application acknowledges once it has taken note.
    assert_eq!(reply.intent(), Some(access.accepted_orders()[0].id()));
    drop(access);

    // A crash right after the bank's answer loses nothing.
    let mut restarted = restart::<F>(&bank, &store);
    let accepted = restarted.accepted_orders().to_vec();
    assert_eq!(accepted.len(), 1);
    assert_eq!(accepted[0].reference(), Some(&fixtures::order_ref(1)));

    assert!(restarted.acknowledge(accepted[0].id()).unwrap());
    assert!(restart::<F>(&bank, &store).accepted_orders().is_empty());
}

fn an_order_whose_intent_cannot_be_written_is_not_sent<F: Flavour>() {
    let (bank, store, mut access) = stored::<F>(exempt());
    let credentials = fixtures::credentials();
    store.inject(StoreFault::Write(Kind::Io));

    let error = access.execute(&credentials, transfer(1)).unwrap_err();

    assert!(matches!(&error, Error::Store(failure) if failure.kind() == Kind::Io), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(bank.ledger().submissions(Transaction::CreditTransfer), 0);
    assert!(access.orders_in_doubt().is_empty(), "the intent was taken back");
    done(access.execute(&credentials, Accounts::all()));
}

fn an_answer_whose_intent_cannot_be_written_comes_back_unsent<F: Flavour>() {
    let (bank, store, mut access) = stored::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    store.inject(StoreFault::Write(Kind::Io));

    let again = flow::challenge(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert!(matches!(again.not_sent(), Some(Error::Store(_))), "{:?}", again.not_sent());
    assert!(bank.ledger().executed().is_empty(), "the TAN was not sent");
    assert!(restart::<F>(&bank, &store).pending_challenge().is_some(), "the store still holds the challenge");
}

fn a_failed_write_after_the_acceptance_is_no_error<F: Flavour>() {
    let (bank, store, mut access) = stored::<F>(exempt());
    // The intent is written; the write after the bank's answer fails.
    store.inject_after(1, StoreFault::Write(Kind::Io));

    let receipt = done(access.execute(&fixtures::credentials(), transfer(1)));

    assert!(receipt.diagnostics().contains(&Diagnostic::NotSaved(Kind::Io)));
    assert_eq!(access.unsaved().map(|failure| failure.kind()), Some(Kind::Io));
    assert_eq!(access.accepted_orders().len(), 1, "memory is ahead of the store");
    // The store is on the safe side: it shows the order in doubt (§11.1 row 12).
    assert_eq!(restart::<F>(&bank, &store).orders_in_doubt().len(), 1);

    access.save().unwrap();
    assert!(access.unsaved().is_none());
    let restarted = restart::<F>(&bank, &store);
    assert!(restarted.orders_in_doubt().is_empty());
    assert_eq!(restarted.accepted_orders().len(), 1);
}

fn a_challenge_whose_write_fails_is_handed_out_all_the_same<F: Flavour>() {
    let (_bank, store, mut access) = stored::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    // The intent of the order is written; the write with the challenge fails.
    store.inject_after(1, StoreFault::Write(Kind::Io));

    let challenge = tan(access.execute(&credentials, transfer(1)));

    assert_eq!(access.unsaved().map(|failure| failure.kind()), Some(Kind::Io));
    // Answering goes on, and the next write catches the store up.
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));
    assert!(access.unsaved().is_none());
}

fn new_orders_are_refused_while_the_record_is_full_of_orders_in_doubt<F: Flavour>() {
    // Never drop, refuse before sending (docs/API.md §3.5).
    const LIMIT: usize = 32;
    let mut scenario = exempt();
    for _ in 0..LIMIT {
        scenario =
            scenario.fault(At::Transaction(Transaction::CreditTransfer), Fault::ConnectionLost(Delivery::Unknown));
    }
    let (bank, _store, mut access) = stored::<F>(scenario);
    let credentials = fixtures::credentials();
    for n in 0..LIMIT {
        let error = access.execute(&credentials, transfer(n as u32)).unwrap_err();
        assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
        // The lost answer took the dialog with it.
        flow::login(&mut access);
    }
    assert_eq!(access.orders_in_doubt().len(), LIMIT);
    let sent = bank.ledger().submissions(Transaction::CreditTransfer);

    let error = access.execute(&credentials, transfer(99)).unwrap_err();

    let Error::OrdersUnsettled(unsettled) = &error else { panic!("expected a full record, got {error:?}") };
    assert_eq!((unsettled.in_doubt(), unsettled.accepted(), unsettled.limit()), (LIMIT, 0, LIMIT));
    assert_eq!((error.order_fate(), error.dialog()), (OrderFate::NotExecuted, DialogFate::Alive));
    assert_eq!(bank.ledger().submissions(Transaction::CreditTransfer), sent, "refused before sending");
    // A read still works, and so does an order once one is resolved.
    done(access.execute(&credentials, Accounts::all()));
    let first = access.orders_in_doubt()[0].id();
    assert!(access.resolve(first).unwrap());
    done(access.execute(&credentials, transfer(100)));
}

fn accepted_orders_are_never_dropped_and_fill_the_record<F: Flavour>() {
    // An application that does not acknowledge is stopped before an
    // order is sent, instead of losing the oldest executed one.
    const LIMIT: usize = 32;
    let (bank, store, mut access) = stored::<F>(exempt());
    let credentials = fixtures::credentials();
    for n in 1..=LIMIT as u32 {
        done(access.execute(&credentials, transfer(n)));
    }

    let error = access.execute(&credentials, transfer(99)).unwrap_err();

    assert!(matches!(&error, Error::OrdersUnsettled(unsettled) if unsettled.accepted() == LIMIT), "{error:?}");
    assert_eq!(bank.ledger().executed().len(), LIMIT);
    let accepted = restart::<F>(&bank, &store).accepted_orders().to_vec();
    assert_eq!(accepted.len(), LIMIT, "every executed order is still on record");
    assert_eq!(accepted.first().and_then(|intent| intent.reference()), Some(&fixtures::order_ref(1)));
    assert!(access.acknowledge(accepted[0].id()).unwrap());
    done(access.execute(&credentials, transfer(99)));
}

fn without_a_store_the_error_and_the_record_report_the_doubt<F: Flavour>() {
    // The record is always there, in memory without a store (API.md §4.1,
    // rule 5).
    let scenario = Scenario::new().fault(At::Authorisation, Fault::ConnectionLost(Delivery::Unknown));
    let (_bank, mut access) = flow::session::<F>(scenario);

    let error = authorise(&mut access).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("{error:?}") };
    assert_eq!(error.dialog(), DialogFate::Unknown);
    let [intent] = access.orders_in_doubt() else { panic!("one order in doubt") };
    assert_eq!(doubt.intent(), Some(intent.id()));
    assert_eq!(intent.doubt(), Some(DoubtReason::NoAnswer));
}

fn an_order_that_never_left_is_not_in_doubt<F: Flavour>() {
    // §11.1 row 4: the intent is removed again, nothing is pending.
    let scenario =
        exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::ConnectionLost(Delivery::NotSent));
    let (bank, store, mut access) = stored::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert!(matches!(&error, Error::Transport(transport) if transport.delivery() == Delivery::NotSent), "{error:?}");
    assert!(error.is_retryable());
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert!(access.orders_in_doubt().is_empty());
    assert!(restart::<F>(&bank, &store).orders_in_doubt().is_empty(), "the store forgot the intent too");
    // The same call again goes through: the message number was not used.
    done(access.execute(&fixtures::credentials(), transfer(1)));
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_unsent_order_whose_intent_cannot_be_removed_stays_in_doubt_in_the_store<F: Flavour>() {
    // §11.1 row 4, "if that write fails: intent, as 3": a false alarm on
    // the safe side.
    let scenario =
        exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::ConnectionLost(Delivery::NotSent));
    let (bank, store, mut access) = stored::<F>(scenario);
    store.inject_after(1, StoreFault::Write(Kind::Io));

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert!(matches!(error, Error::Transport(_)), "{error:?}");
    assert_eq!(access.unsaved().map(|failure| failure.kind()), Some(Kind::Io));
    assert_eq!(restart::<F>(&bank, &store).orders_in_doubt().len(), 1);
    assert!(bank.ledger().executed().is_empty());
}

fn a_crash_while_the_order_is_sent_leaves_it_in_doubt<F: Flavour>() {
    // §11.1 row 3: the intent is written before the request leaves.
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::Crash(Delivery::NotSent));
    let (bank, store, mut access) = stored::<F>(scenario);

    crashing(|| access.execute(&fixtures::credentials(), transfer(1)));

    // A dropped future or a panicking transport leaves the session closed
    // (ARCHITECTURE §12.2).
    assert!(access.dialog_state() == DialogState::Closed);
    drop(access);
    let restarted = restart::<F>(&bank, &store);
    assert_eq!(restarted.orders_in_doubt().len(), 1);
    assert_eq!(restarted.orders_in_doubt()[0].reference(), Some(&fixtures::order_ref(1)));
    assert_eq!(restarted.orders_in_doubt()[0].order().stage(), OrderStage::Submission);
    assert!(bank.ledger().executed().is_empty(), "a false alarm, on the safe side");
}

fn a_crash_after_the_bank_executed_leaves_the_order_in_doubt<F: Flavour>() {
    // §11.1 row 6: the answer arrived, the process died before the write.
    let scenario = Scenario::new().fault(At::Authorisation, Fault::Crash(Delivery::Unknown));
    let (bank, store, mut access) = stored::<F>(scenario);

    crashing(|| authorise(&mut access));

    drop(access);
    let restarted = restart::<F>(&bank, &store);
    assert_eq!(restarted.orders_in_doubt().len(), 1);
    assert!(restarted.pending_challenge().is_none(), "the answered challenge is gone");
    assert_eq!(bank.ledger().executed().len(), 1, "it was in fact executed: the user checks");
}

fn a_challenge_whose_write_failed_leaves_the_order_in_doubt_in_the_store<F: Flavour>() {
    // §11.1 row 8: the store still holds the intent and the old state.
    let (bank, store, mut access) = stored::<F>(Scenario::new());
    store.inject_after(1, StoreFault::Write(Kind::Io));

    let _challenge = tan(access.execute(&fixtures::credentials(), transfer(1)));
    drop(access);

    let restarted = restart::<F>(&bank, &store);
    assert_eq!(restarted.orders_in_doubt().len(), 1);
    assert!(restarted.pending_challenge().is_none());
}

fn a_declined_order_leaves_nothing_pending<F: Flavour>() {
    // §11.1 row 13.
    let code = kontofux_fints::feedback::ReturnCode::new(9010).unwrap();
    let scenario = Scenario::new().reject(Transaction::CreditTransfer, code, "Abgelehnt");
    let (bank, store, mut access) = stored::<F>(scenario);

    let error = flow::run(&mut access, transfer(1)).unwrap_err();

    assert!(matches!(error, Error::Rejected(_)), "{error:?}");
    let restarted = restart::<F>(&bank, &store);
    assert!(restarted.orders_in_doubt().is_empty());
    assert!(restarted.accepted_orders().is_empty());
    assert!(restarted.pending_challenge().is_none());
}

fn an_acknowledgement_that_cannot_be_written_changes_nothing<F: Flavour>() {
    // §11.1 row 11b: acknowledged again later, harmlessly.
    let (bank, store, mut access) = stored::<F>(exempt());
    done(access.execute(&fixtures::credentials(), transfer(1)));
    let id = access.accepted_orders()[0].id();
    store.inject(StoreFault::Write(Kind::Io));

    let error = access.acknowledge(id).unwrap_err();

    assert!(matches!(&error, Error::Store(failure) if failure.kind() == Kind::Io), "{error:?}");
    assert_eq!(access.accepted_orders().len(), 1, "nothing changed in memory");
    assert_eq!(restart::<F>(&bank, &store).accepted_orders().len(), 1);
    assert!(access.acknowledge(id).unwrap());
}

/// A decoupled method the user has not approved yet when the test starts.
fn waiting_approval() -> MockTanMethod {
    MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(100).max_polls(None)
}

fn an_approved_order_whose_status_request_finds_the_dialog_gone_stays_in_doubt<F: Flavour>() {
    // [PINTAN B.4.2.2] the approval happens on the other device, not in the
    // status request: a refused status request proves nothing about the
    // order. Here the bank executed it on the approval, then timed the
    // dialog out [Formals B.7.6].
    let (bank, _store, mut access) = stored::<F>(Scenario::new().tan_method(waiting_approval()));
    let credentials = fixtures::credentials();
    let challenge = flow::decoupled(access.execute(&credentials, transfer(1)));
    bank.approve();
    bank.expire_dialogs();

    let error = access.resume(&credentials, challenge.poll()).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::StatusUnknown, "the user may have approved: resubmitting could pay twice");
    let in_doubt = access.orders_in_doubt();
    assert_eq!(in_doubt.len(), 1);
    assert_eq!(in_doubt[0].order().stage(), OrderStage::StatusRequest);
    assert!(access.accepted_orders().is_empty());
    assert_eq!(bank.ledger().executed().len(), 1, "it was in fact executed");
}

fn a_status_request_in_a_new_dialog_that_the_bank_refuses_keeps_the_order_in_doubt<F: Flavour>() {
    // [PINTAN B.1] the status request goes to a new dialog where the method
    // allows it; the bank no longer knows the order reference there (it
    // executed the order when its dialog ended). A refused status request is
    // no rejection of the order.
    let scenario = Scenario::new().tan_method(waiting_approval()).continue_across_dialogs(true);
    let (bank, _store, mut access) = stored::<F>(scenario);
    let credentials = fixtures::credentials();
    let challenge = flow::decoupled(access.execute(&credentials, transfer(1)));
    bank.approve();
    bank.expire_dialogs();

    let error = access.resume(&credentials, challenge.poll()).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    // The new dialog answered and is ended before the error is reported.
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert_eq!(access.orders_in_doubt().len(), 1);
    assert!(access.accepted_orders().is_empty());
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_cancelled_approval_keeps_the_order_in_doubt<F: Flavour>() {
    // Cancelling only stops the polling: the user may have approved on the
    // other device already [PINTAN B.4.2.2], and this bank executes on the
    // approval when the dialog ends.
    let (bank, store, mut access) = stored::<F>(Scenario::new().tan_method(waiting_approval()));
    let credentials = fixtures::credentials();
    let challenge = flow::decoupled(access.execute(&credentials, transfer(1)));
    bank.approve();

    let error = access.resume(&credentials, challenge.cancel()).unwrap_err();
    access.end(&credentials).unwrap();

    // The error and the record agree (docs/API.md §4.1).
    let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::ChallengeDropped);
    assert_eq!(error.order_fate(), OrderFate::InDoubt);
    let listed: Vec<_> = access.orders_in_doubt().iter().map(|intent| intent.id()).collect();
    assert_eq!(doubt.intent().into_iter().collect::<Vec<_>>(), listed);
    let in_doubt = restart::<F>(&bank, &store).orders_in_doubt().to_vec();
    assert_eq!(in_doubt.len(), 1, "a cancelled approval is an order in doubt");
    assert_eq!(in_doubt[0].reference(), Some(&fixtures::order_ref(1)));
    assert_eq!(in_doubt[0].order().stage(), OrderStage::Authorisation);
    assert!(access.pending_challenge().is_none());
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_tan_answer_the_bank_refuses_as_a_whole_is_safe_to_resubmit<F: Flavour>() {
    // [Formals B.7.5.2] "Bei Fehlermeldungen (Klasse 9) wird die zugehörige
    // syntaktische Einheit (Auftrag bzw. Nachricht) abgelehnt": the TAN in
    // the refused message authorised nothing.
    let code = ReturnCode::new(9110).unwrap();
    let scenario = Scenario::new().fault(At::Authorisation, Fault::Refused(code));
    let (bank, _store, mut access) = stored::<F>(scenario);

    let error = authorise(&mut access).unwrap_err();

    assert!(matches!(error, Error::DialogGone(_)), "the TAN authorised nothing: {error:?}");
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert!(access.orders_in_doubt().is_empty());
    assert!(bank.ledger().executed().is_empty());
}

fn an_order_answer_without_a_code_for_the_order_is_in_doubt<F: Flavour>() {
    // [Formals B.7.5.2] "Pro Auftrag (Segment) muss im Erfolgsfall genau eine
    // Erfolgsmeldung ... eingestellt werden"; a warning alone leaves the
    // status "nicht eindeutig bestimmbar".
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::WithoutOrderCodes);
    let (bank, _store, mut access) = stored::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert!(error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::new(3060).unwrap())));
    assert_eq!(access.orders_in_doubt().len(), 1);
    assert!(access.accepted_orders().is_empty(), "nothing said the order was accepted");
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_order_message_the_bank_refuses_as_a_whole_is_rejected_not_in_doubt<F: Flavour>() {
    // [Formals B.7.5.2] a class-9 code for the message rejects the message
    // and every order in it; 9110 "Unbekannter Aufbau" [Codes B.4].
    let code = ReturnCode::new(9110).unwrap();
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::Refused(code));
    let (bank, _store, mut access) = stored::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("expected a rejection, got {error:?}") };
    assert!(rejection.dialog_ended());
    assert!(rejection.feedback().contains(code));
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert!(access.dialog_state() == DialogState::Closed);
    assert!(access.orders_in_doubt().is_empty());
    assert!(bank.ledger().executed().is_empty());
}

fn a_status_unknown_for_the_whole_message_keeps_the_order_in_doubt<F: Flavour>() {
    // [Formals B.7.5.2] 9000 "Status indifferent": "Das Kundenprodukt darf
    // den Auftrag anschließend nicht erneut einreichen".
    let code = ReturnCode::STATUS_INDETERMINATE;
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::Refused(code));
    let (_bank, _store, mut access) = stored::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(access.orders_in_doubt().len(), 1);
}

fn a_discarded_approval_keeps_the_order_in_doubt<F: Flavour>() {
    // Like cancelling: the user may have approved on the other device
    // already [PINTAN B.4.2.2], so discarding the stored challenge must not
    // forget the order (ARCHITECTURE §11.1, row 13a).
    let (bank, store, mut access) = stored::<F>(Scenario::new().tan_method(waiting_approval()));
    let challenge = flow::decoupled(access.execute(&fixtures::credentials(), transfer(1)));
    drop(challenge);
    bank.approve();

    assert!(access.discard_challenge().unwrap());

    assert!(access.pending_challenge().is_none());
    let in_doubt = restart::<F>(&bank, &store).orders_in_doubt().to_vec();
    assert_eq!(in_doubt.len(), 1, "a discarded approval is an order in doubt");
    assert_eq!(in_doubt[0].reference(), Some(&fixtures::order_ref(1)));
    assert_eq!(in_doubt[0].order().stage(), OrderStage::Authorisation);
}
