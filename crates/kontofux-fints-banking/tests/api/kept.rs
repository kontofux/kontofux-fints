//! A prepared order kept as bytes (`PreparedOrder::to_bytes`): read
//! back in this or another process without the access, it is
//! exactly the order that was shown (summary, conversions, document), still
//! bound to its access and parameter data; damaged or foreign bytes are
//! refused, never read as another order.

use std::fmt::Debug;

use kontofux_fints::state::AccessState;
use kontofux_fints::types::Date;
use kontofux_fints_banking::ops::{
    BatchDirectDebit, BatchTransfer, CreateStandingOrder, CreditTransfer, DeleteScheduledTransfer, DeleteStandingOrder,
    DirectDebit as DebitOrder, InternalTransfer, ModifyScheduledTransfer, ModifyStandingOrder, Payload, PayloadFormat,
    PendingTransfer, ScheduledTransfer, StandingOrder, StandingOrderSchedule, SuspendStandingOrder, Suspension,
};
use kontofux_fints_banking::{
    BatchOptions, DebitCollection, DirectDebit, Effective, Error, OrderId, PreparedOrder, Request, Speed, StateError,
    Time, Transfer,
};
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, finish, logged_in, login};
use crate::support::{Facade, Flavour};

both_facades!(
    an_order_read_back_is_the_order_that_was_shown,
    an_order_read_back_in_another_process_is_submitted_as_shown,
    every_kind_of_order_reads_back_unchanged,
    an_order_read_back_is_still_bound_to_its_parameter_data,
);

/// A transfer whose purpose is converted ("ü" is sent as "ue").
fn transfer() -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250))
        .purpose("Rechnung 42 für Café")
        .end_to_end_id("RE-42")
        .reference(fixtures::order_ref(7))
}

fn monthly(day: u8) -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, day).unwrap()
}

fn fee(n: u32) -> DirectDebit {
    let debtor = fixtures::iban("DE84000000009876543210");
    DirectDebit::new(
        fixtures::PAYEE,
        debtor,
        fixtures::euros(48_00),
        format!("MANDAT-{n}"),
        Date::new(2025, 3, 1).unwrap(),
    )
    .purpose("Beitrag")
}

/// A document as the bank lists a held order with it.
fn listed_document() -> Payload {
    let document = fixtures::listed_transfer_document(75_000, "RENT", "Miete", None);
    Payload::new(PayloadFormat::Sepa(document.descriptor().clone()), document.xml().to_vec())
}

fn creditor_bank() -> Scenario {
    Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008(), fixtures::camt_052()])
}

/// `order` read back from its bytes, compared with it in everything the
/// user saw and everything that is sent.
fn read_back<O: Request + PartialEq + Debug>(order: &PreparedOrder<O>) -> PreparedOrder<O> {
    let bytes = order.to_bytes();
    let read = PreparedOrder::<O>::from_bytes(&bytes).unwrap();
    assert_eq!(read.summary(), order.summary());
    assert_eq!(read.conversions(), order.conversions());
    assert_eq!(read.order(), order.order(), "the same operation, document byte for byte");
    assert_eq!(read.to_bytes(), bytes, "the same bytes again");
    read
}

fn an_order_read_back_is_the_order_that_was_shown<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_transfer(&account, &transfer(), Speed::Instant).unwrap();
    assert_eq!(order.conversions().len(), 1, "the purpose is converted");

    let read = read_back(&order);
    let step = bank.submit(&fixtures::credentials(), read).unwrap();
    finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed()[0].document(), order.order().document().xml());
}

fn an_order_read_back_in_another_process_is_submitted_as_shown<F: Flavour>() {
    let (mock, mut shown) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut shown);
    let bytes = shown.prepare_transfer(&account, &transfer(), Speed::Standard).unwrap().to_bytes();
    let state = AccessState::from_bytes(&shown.state_bytes()).unwrap();
    drop(shown);

    let mut other = F::bank(&mock, state);
    login(&mut other);
    let order = PreparedOrder::<CreditTransfer>::from_bytes(&bytes).unwrap();
    let document = order.order().document().xml().to_vec();
    let step = other.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut other, step).unwrap();

    assert_eq!(mock.ledger().executed()[0].document(), document);
}

fn every_kind_of_order_reads_back_unchanged<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let later = fixtures::date(2, 2);
    let pending = PendingTransfer::from_order_id(account.reference().clone(), OrderId::new("CS-1").unwrap());
    let standing = StandingOrder::from_order_id(account.reference().clone(), OrderId::new("SO-1").unwrap(), monthly(1));
    let batch = [transfer(), transfer().end_to_end_id("RE-43")];
    let collection = DebitCollection::new(fixtures::CREDITOR_ID, fixtures::date(1, 9)).one_off();

    read_back::<CreditTransfer>(&bank.prepare_transfer(&account, &transfer(), Speed::Standard).unwrap());
    read_back::<InternalTransfer>(&bank.prepare_internal_transfer(&account, &transfer()).unwrap());
    read_back::<ScheduledTransfer>(&bank.prepare_scheduled_transfer(&account, &transfer(), later).unwrap());
    read_back::<ModifyScheduledTransfer>(&bank.prepare_change_scheduled(&pending, &transfer(), later).unwrap());
    read_back::<BatchTransfer>(&bank.prepare_batch(&account, &batch, BatchOptions::new().single_bookings()).unwrap());
    read_back::<CreateStandingOrder>(&bank.prepare_standing_order(&account, &transfer(), monthly(15)).unwrap());
    let change = bank.prepare_change_standing_order(&standing, &transfer(), monthly(15).until(later), Effective::Now);
    read_back::<ModifyStandingOrder>(&change.unwrap());
    let listed = standing.with_document(listed_document()).with_execution_time(Time::new(9, 30, 0).unwrap());
    let reference = Some(fixtures::order_ref(8));
    let suspension = Suspension::times(2).unwrap().paying(fixtures::euros(500));
    read_back::<SuspendStandingOrder>(&bank.prepare_suspend_standing_order(&listed, suspension, reference).unwrap());
    read_back::<DeleteStandingOrder>(&bank.prepare_delete_standing_order(&listed, Effective::Now, None).unwrap());
    read_back::<DeleteScheduledTransfer>(&bank.prepare_delete_scheduled(&pending, None).unwrap());
    read_back::<DebitOrder>(&bank.prepare_debit(&account, &collection.clone().b2b(), &fee(1)).unwrap());
    read_back::<BatchDirectDebit>(&bank.prepare_debits(&account, &collection, &[fee(1), fee(2)]).unwrap());
}

fn an_order_read_back_is_still_bound_to_its_parameter_data<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let bytes = bank.prepare_transfer(&account, &transfer(), Speed::Standard).unwrap().to_bytes();
    let other = MockBank::new(Scenario::new().user(kontofux_fints::types::UserId::new("other").unwrap()));
    let mut elsewhere = F::bank(&other, crate::support::prepared(&other));
    flow::login(&mut elsewhere);

    let result =
        elsewhere.submit(&fixtures::credentials(), PreparedOrder::<CreditTransfer>::from_bytes(&bytes).unwrap());

    assert!(matches!(result, Err(Error::Stale)), "{result:?}");
}

/// The bytes of a transfer prepared at the default bank.
fn kept_transfer() -> Vec<u8> {
    let (_mock, mut bank) = logged_in::<crate::support::Blocking>(Scenario::new());
    let account = flow::first_account(&mut bank);
    bank.prepare_transfer(&account, &transfer(), Speed::Standard).unwrap().to_bytes()
}

fn refusal<O: Request + Debug>(bytes: &[u8]) -> StateError {
    match PreparedOrder::<O>::from_bytes(bytes) {
        Err(Error::State(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn bytes_of_another_kind_of_order_are_refused() {
    assert!(matches!(refusal::<ScheduledTransfer>(&kept_transfer()), StateError::WrongKind));
}

#[test]
fn a_changed_byte_is_refused_never_read_as_another_order() {
    let bytes = kept_transfer();
    for position in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[position] ^= 0x04;
        assert!(PreparedOrder::<CreditTransfer>::from_bytes(&changed).is_err(), "byte {position}");
    }
}

#[test]
fn cut_foreign_and_oversized_bytes_are_refused() {
    let bytes = kept_transfer();
    assert!(matches!(refusal::<CreditTransfer>(&bytes[..bytes.len() / 2]), StateError::Truncated));
    assert!(matches!(refusal::<CreditTransfer>(&[]), StateError::Truncated));
    assert!(matches!(refusal::<CreditTransfer>(b"not a prepared order"), StateError::NotRecognised));
    let state = AccessState::new().to_bytes();
    assert!(matches!(refusal::<CreditTransfer>(&state), StateError::NotRecognised));
    assert!(matches!(refusal::<CreditTransfer>(&vec![0; 17 * 1024 * 1024]), StateError::Limit(_)));
}

#[test]
fn the_bytes_say_what_the_order_says_and_nothing_secret() {
    let bytes = kept_transfer();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("Rechnung 42 für Café"), "the purpose as written, converted when read");
    assert!(!text.contains(fixtures::PIN), "no PIN");
}
