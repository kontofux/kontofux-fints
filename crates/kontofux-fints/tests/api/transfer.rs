//! Paying: single, instant, scheduled and batch credit transfers, checked
//! before sending and authorised by the user (ARCHITECTURE §9.1, §9.3,
//! §10.1; GUIDE "Paying"; [Messages C.10.2], [Messages C.10.3]).

use kontofux_fints::Error;
use kontofux_fints::blocking;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::{DialogFate, NotOffered};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{Accounts, BatchTransfer, CreditTransfer, InstantStatus, PaymentStatus, ScheduledTransfer};
use kontofux_fints::payload::{RequestedExecution, SepaDocument};
use kontofux_fints::state::AccessState;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::{Amount, Currency, Date, Decimal};
use kontofux_fints_testkit::bank::{At, Fault, InstantOutcome, MockAccount, MockBank, Sca, Scenario, Transaction};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::record::{Outcome, Recorder};

use crate::support::flow::{self, done, run, session, transfer};
use crate::support::{Driver, Flavour};

fn document() -> SepaDocument {
    fixtures::transfer_document(1250, "E2E-1")
}

/// The one order the bank executed.
fn executed_once(bank: &MockBank) -> Transaction {
    let ledger = bank.ledger();
    assert_eq!(ledger.executed().len(), 1, "exactly one order executed");
    assert_eq!(ledger.executed()[0].document(), document().xml());
    ledger.executed()[0].transaction()
}

both_drivers!(
    a_credit_transfer_is_executed_once_and_returns_a_receipt,
    an_instant_transfer_is_submitted_as_one,
    a_scheduled_transfer_is_submitted_as_one,
    a_batch_is_submitted_as_one,
    an_instant_batch_is_submitted_as_one,
    a_transaction_the_bank_does_not_offer_is_refused_before_sending,
    a_transaction_not_permitted_for_the_account_is_refused_before_sending,
    a_schema_the_bank_does_not_accept_is_refused_before_sending,
    an_order_exempt_from_sca_is_done_without_a_challenge,
    an_instant_payment_reports_its_status_in_the_receipt,
    an_instant_payment_not_final_yet_is_queried_until_it_is,
    a_status_query_is_reading_and_never_an_order_in_doubt,
    an_instant_payment_the_payee_bank_cannot_take_is_converted_where_allowed,
    an_unreachable_instant_payment_without_conversion_is_declined,
    conversion_the_bank_does_not_allow_is_refused_before_sending,
    a_stated_batch_total_that_is_no_payable_sum_is_refused_before_sending,
    a_stated_batch_total_that_differs_from_the_document_is_refused_before_sending,
    the_documents_own_sum_at_another_scale_is_the_same_total,
    every_single_transfer_refuses_a_document_of_several_payments,
    an_immediate_transfer_refuses_a_dated_document_and_a_scheduled_one_an_undated,
);

/// The return code that asks for a status query of an instant payment
/// [Messages C.10.2.9.1].
fn query_status() -> ReturnCode {
    ReturnCode::new(3045).unwrap()
}

/// The test instant payment.
fn instant() -> CreditTransfer {
    CreditTransfer::new(fixtures::account(), document()).instant()
}

fn a_credit_transfer_is_executed_once_and_returns_a_receipt<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());

    let receipt = run(&mut access, transfer(1)).unwrap();

    assert_eq!(executed_once(&bank), Transaction::CreditTransfer);
    // HKCCS has no data segment: the bank's reference is the one of 3070,
    // and there is no order id a later request could name.
    assert_eq!(receipt.value().processing_reference(), Some(bank.ledger().executed()[0].order_id()));
    assert_eq!(receipt.value().order_id(), None);
    assert!(receipt.value().payee().is_none(), "no payee check at this bank");
}

fn an_instant_transfer_is_submitted_as_one<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());

    run(&mut access, CreditTransfer::new(fixtures::account(), document()).instant()).unwrap();

    assert_eq!(executed_once(&bank), Transaction::InstantTransfer);
}

fn a_scheduled_transfer_is_submitted_as_one<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());

    run(&mut access, ScheduledTransfer::new(fixtures::account(), document())).unwrap();

    assert_eq!(executed_once(&bank), Transaction::ScheduledTransfer);
}

fn a_batch_is_submitted_as_one<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let batch = BatchTransfer::new(fixtures::account(), document()).total(fixtures::euros(1250)).single_bookings();

    run(&mut access, batch).unwrap();

    assert_eq!(executed_once(&bank), Transaction::BatchTransfer);
}

fn an_instant_batch_is_submitted_as_one<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());

    run(&mut access, BatchTransfer::new(fixtures::account(), document()).instant()).unwrap();

    assert_eq!(executed_once(&bank), Transaction::InstantBatchTransfer);
}

fn a_transaction_the_bank_does_not_offer_is_refused_before_sending<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().not_offered(Transaction::InstantTransfer));
    let sent = flow::messages(&bank);
    let instant = CreditTransfer::new(fixtures::account(), document()).instant();

    let error = access.execute(&fixtures::credentials(), instant).unwrap_err();

    let expected = Transaction::InstantTransfer.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::Transaction { segment }) if *segment == expected),
        "{error:?}"
    );
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent);
    done(access.execute(&fixtures::credentials(), Accounts::all()));
}

fn a_transaction_not_permitted_for_the_account_is_refused_before_sending<F: Flavour>() {
    let account =
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(Transaction::CreditTransfer);
    let (bank, mut access) = session::<F>(Scenario::new().accounts(vec![account]));
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    let expected = Transaction::CreditTransfer.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::NotPermitted { segment }) if *segment == expected),
        "{error:?}"
    );
    assert_eq!(flow::messages(&bank), sent);
    assert!(access.dialog_state() == DialogState::Open);
}

fn a_schema_the_bank_does_not_accept_is_refused_before_sending<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().sepa_descriptors(vec![fixtures::camt_052()]));
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert_eq!(error.dialog(), DialogFate::Alive, "{error:?}");
    assert!(!error.is_retryable(), "sending it again cannot help");
    assert_eq!(flow::messages(&bank), sent);
    assert!(bank.ledger().executed().is_empty());
}

fn an_order_exempt_from_sca_is_done_without_a_challenge<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().sca(Transaction::CreditTransfer, Sca::Exempt));

    let receipt = done(access.execute(&fixtures::credentials(), transfer(1)));

    assert!(receipt.feedback().contains(ReturnCode::SCA_EXEMPT));
    assert_eq!(executed_once(&bank), Transaction::CreditTransfer);
}

fn an_instant_payment_reports_its_status_in_the_receipt<F: Flavour>() {
    // HIIPZ "Status SEPA-Auftrag" 7: the money is available to the payee.
    let (_bank, mut access) = session::<F>(Scenario::new());

    let receipt = run(&mut access, instant()).unwrap();

    assert_eq!(receipt.value().status(), Some(PaymentStatus::Executed));
    assert!(!receipt.feedback().contains(query_status()));
}

fn an_instant_payment_not_final_yet_is_queried_until_it_is<F: Flavour>() {
    // Code 3045 asks for HKIPS, which a client of instant payments must
    // offer; each answer 3045 asks again [Messages C.10.2.9.2].
    let scenario = Scenario::new().instant_outcome(InstantOutcome::Pending { queries: 2 });
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let receipt = run(&mut access, instant()).unwrap();
    assert!(receipt.feedback().contains(query_status()));
    let order_id = receipt.value().order_id().expect("the order id to query").clone();

    let mut statuses = Vec::new();
    loop {
        let reply = done(access.execute(&credentials, InstantStatus::of(fixtures::account(), &order_id)));
        assert_eq!(reply.value().order_id(), &order_id);
        statuses.push(reply.value().status());
        if !reply.feedback().contains(query_status()) {
            break;
        }
    }

    assert_eq!(
        statuses,
        [Some(PaymentStatus::InProcess), Some(PaymentStatus::InProcess), Some(PaymentStatus::Executed)]
    );
    assert_eq!(bank.ledger().instant_status_queries(), 3);
    assert_eq!(bank.ledger().executed().len(), 1, "querying executes nothing");
}

fn a_status_query_is_reading_and_never_an_order_in_doubt<F: Flavour>() {
    let scenario = Scenario::new()
        .instant_outcome(InstantOutcome::Pending { queries: 1 })
        .fault(At::Transaction(Transaction::InstantStatus), Fault::ConnectionLost(Delivery::Unknown));
    let (_bank, mut access) = session::<F>(scenario);
    let receipt = run(&mut access, instant()).unwrap();
    let order_id = receipt.value().order_id().unwrap().clone();

    let query = InstantStatus::of(fixtures::account(), &order_id);
    let error = access.execute(&fixtures::credentials(), query).unwrap_err();

    assert!(matches!(error, Error::Transport(_)), "not `Indeterminate`: {error:?}");
    assert!(access.orders_in_doubt().is_empty());
}

fn an_instant_payment_the_payee_bank_cannot_take_is_converted_where_allowed<F: Flavour>() {
    // "Umwandlung nach SEPA-Überweisung zulässig" = J: the bank executes a
    // standard credit transfer and says so with 3270 [Messages C.10.2.9.1.2].
    let scenario = Scenario::new().instant_conversion(true).instant_outcome(InstantOutcome::NotReachable);
    let (bank, mut access) = session::<F>(scenario);
    let order = CreditTransfer::new(fixtures::account(), document()).allow_conversion();
    assert!(order.is_instant() && order.conversion_allowed());

    let receipt = run(&mut access, order).unwrap();

    assert!(receipt.feedback().contains(ReturnCode::new(3270).unwrap()));
    assert_eq!(executed_once(&bank), Transaction::InstantTransfer);
    assert!(bank.ledger().executed()[0].converted());
}

fn an_unreachable_instant_payment_without_conversion_is_declined<F: Flavour>() {
    let scenario = Scenario::new().instant_conversion(true).instant_outcome(InstantOutcome::NotReachable);
    let (bank, mut access) = session::<F>(scenario);

    let error = run(&mut access, instant()).unwrap_err();

    assert!(matches!(error, Error::Rejected(_)), "{error:?}");
    assert!(bank.ledger().executed().is_empty());
}

fn conversion_the_bank_does_not_allow_is_refused_before_sending<F: Flavour>() {
    // The element may only be sent where the BPD allow it
    // [Messages C.10.2.9.1.2, HKIPZ field 5: "N: sonst"].
    let (bank, mut access) = session::<F>(Scenario::new());
    let sent = flow::messages(&bank);
    let order = CreditTransfer::new(fixtures::account(), document()).allow_conversion();

    let error = access.execute(&fixtures::credentials(), order).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent);
}

/// The application's reference names the order for the application only:
/// it is never part of a request (ARCHITECTURE §11.1).
#[test]
fn the_order_reference_is_never_sent() {
    let bank = MockBank::new(Scenario::new());
    let recorder = Recorder::new(bank.clone());
    let recording = recorder.handle();
    let mut access = blocking::Access::builder(bank.setup(), recorder)
        .state(AccessState::new())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .build();
    flow::set_up(&mut access);
    flow::login(&mut access);
    let order = CreditTransfer::new(fixtures::account(), document())
        .with_reference(kontofux_fints::types::OrderRef::new("app-payment-4711").unwrap());

    run(&mut access, order).unwrap();

    let recording = recording.recording();
    assert!(!recording.exchanges().is_empty());
    for exchange in recording.exchanges() {
        assert!(!contains(exchange.request(), b"app-payment-4711"), "the reference left the machine");
        assert!(matches!(exchange.outcome(), Outcome::Answer(_)));
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// Runs `batch`; asserts that it failed with `expected` and that nothing
/// reached the bank.
fn refused_before_sending<F: Flavour>(batch: BatchTransfer, expected: EncodeError) {
    let (bank, mut access) = session::<F>(Scenario::new());
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), batch).unwrap_err();

    assert!(matches!(&error, Error::Invalid(found) if *found == expected), "{error:?}");
    assert_eq!(flow::messages(&bank), sent, "nothing sent");
    assert!(access.dialog_state() == DialogState::Open);
}

fn a_stated_batch_total_that_is_no_payable_sum_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.3.1.1] "Summenfeld" `btg`: the sum of the batch's
    // amounts, which are at least 0.01 EUR in whole cents [DK Anlage 3
    // 2.2.1, `ActiveOrHistoricCurrencyAndAmount` with two decimals].
    let euro = |mantissa, scale| Amount { value: Decimal::new(mantissa, scale).unwrap(), currency: Currency::EUR };
    for total in [euro(0, 2), euro(0, 0), euro(1, 3), euro(12_501, 3), euro(-1_250, 2)] {
        let batch = BatchTransfer::new(fixtures::account(), document()).total(total);
        refused_before_sending::<F>(batch, EncodeError::Invalid { field: "total" });
    }
}

fn a_stated_batch_total_that_differs_from_the_document_is_refused_before_sending<F: Flavour>() {
    // The total is a check of the document [Messages C.10.3.1.1]: one that
    // contradicts the document's own sum is a mistake of the caller.
    let document = document().with_control_sum(fixtures::euros(1250));
    let batch = BatchTransfer::new(fixtures::account(), document).total(fixtures::euros(1300));
    refused_before_sending::<F>(batch, EncodeError::Inconsistent { field: "total" });
}

fn the_documents_own_sum_at_another_scale_is_the_same_total<F: Flavour>() {
    // 12.500 is the document's 12.50 EUR at another scale: the same sum.
    let (bank, mut access) = session::<F>(Scenario::new());
    let total = Amount { value: Decimal::new(12_500, 3).unwrap(), currency: Currency::EUR };
    let document = document().with_control_sum(fixtures::euros(1250));

    run(&mut access, BatchTransfer::new(fixtures::account(), document).total(total)).unwrap();

    assert_eq!(executed_once(&bank), Transaction::BatchTransfer);
}

/// Runs `order`; asserts that it failed with `expected` and that nothing
/// reached the bank.
fn single_refused<F: Flavour, O: kontofux_fints::op::Operation>(order: O, expected: EncodeError) {
    let (bank, mut access) = session::<F>(Scenario::new());
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), order).unwrap_err();

    assert!(matches!(&error, Error::Invalid(found) if *found == expected), "{error:?}");
    assert_eq!(flow::messages(&bank), sent, "nothing sent");
    assert!(bank.ledger().executed().is_empty());
}

fn every_single_transfer_refuses_a_document_of_several_payments<F: Flavour>() {
    // [Messages C.10.2] a single order holds one transaction; several are a
    // batch (`HKCCM`, `HKIPM`) with its own parameters.
    let several = || document().with_transactions(2);
    let expected = EncodeError::Inconsistent { field: "transactions" };
    single_refused::<F, _>(CreditTransfer::new(fixtures::account(), several()), expected.clone());
    single_refused::<F, _>(CreditTransfer::new(fixtures::account(), several()).instant(), expected.clone());
    let dated = several().with_requested_execution(RequestedExecution::On(Date::new(2026, 12, 24).unwrap()));
    single_refused::<F, _>(ScheduledTransfer::new(fixtures::account(), dated), expected);
}

fn an_immediate_transfer_refuses_a_dated_document_and_a_scheduled_one_an_undated<F: Flavour>() {
    // `HKCCS`/`HKIPZ` execute at once: a requested date is for `HKCSE`, and
    // a bank answers it with 9150; `HKCSE` needs one [Messages C.10.2.1,
    // C.10.2.2.1].
    let date = Date::new(2026, 12, 24).unwrap();
    let dated = || document().with_requested_execution(RequestedExecution::On(date));
    let undated = document().with_requested_execution(RequestedExecution::AsSoonAsPossible);
    let expected = EncodeError::Inconsistent { field: "execution_date" };
    single_refused::<F, _>(CreditTransfer::new(fixtures::account(), dated()), expected.clone());
    single_refused::<F, _>(CreditTransfer::new(fixtures::account(), dated()).instant(), expected);
    let missing = EncodeError::Missing { field: "execution_date" };
    single_refused::<F, _>(ScheduledTransfer::new(fixtures::account(), undated), missing);
}
