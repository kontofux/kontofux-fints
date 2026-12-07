//! Held orders known only by the bank's order id (`PendingTransfer::from_order_id`,
//! `StandingOrder::from_order_id`): changed and deleted without listing them
//! again where the bank allows it ("Senden der Auftragsdaten erforderlich"
//! `N` in `HICSLS`/`HICDLS` [Messages C.10.2.2.4, C.10.2.3.6]), refused
//! before sending where it asks for the order's data.

use kontofux_fints::Error;
use kontofux_fints::error::{DialogFate, NotOffered};
use kontofux_fints::op::{
    DeleteScheduledTransfer, DeleteStandingOrder, ModifyScheduledTransfer, ModifyStandingOrder, Operation,
    PendingTransfer, RequestedExecution, ScheduledTransfer, StandingOrder, StandingOrderSchedule, StandingOrders,
    SuspendStandingOrder, Suspension,
};
use kontofux_fints::payload::SepaDocument;
use kontofux_fints::types::OrderId;
use kontofux_fints_testkit::bank::{MockBank, MockStandingOrder, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, run, session};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_scheduled_transfer_known_by_its_id_is_deleted_without_listing,
    a_scheduled_transfer_known_by_its_id_is_changed_without_listing,
    a_bank_that_wants_the_transfers_data_refuses_a_deletion_by_id_before_sending,
    a_standing_order_known_by_its_id_is_deleted_without_listing,
    a_standing_order_known_by_its_id_is_changed_without_listing,
    a_bank_that_wants_the_orders_data_refuses_a_deletion_by_id_before_sending,
    a_standing_order_known_by_its_id_cannot_be_suspended,
);

fn dated(cents: i64, end_to_end: &str) -> SepaDocument {
    fixtures::transfer_document(cents, end_to_end)
        .with_requested_execution(RequestedExecution::On(fixtures::date(12, 24)))
}

fn monthly(day: u8) -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, day).unwrap()
}

fn rent() -> MockStandingOrder {
    MockStandingOrder::new(
        fixtures::iban(fixtures::IBAN),
        "SO-1",
        fixtures::transfer_document(80_000, "RENT"),
        monthly(1),
    )
}

/// A session of `scenario` that scheduled one transfer, and that transfer
/// as the application knows it from the receipt: by its id only.
fn scheduled_by_id<F: Flavour>(
    scenario: Scenario,
) -> (MockBank, F::Access<kontofux_fints::store::MemoryStore>, PendingTransfer) {
    let (bank, mut access) = session::<F>(scenario);
    let receipt = run(&mut access, ScheduledTransfer::new(fixtures::account(), dated(2_500, "RENT"))).unwrap();
    let order_id = receipt.value().order_id().expect("HICSE names the order id").clone();
    (bank, access, PendingTransfer::from_order_id(fixtures::account(), order_id))
}

/// The rent order `SO-1` as the application knows it: id and schedule.
fn rent_by_id() -> StandingOrder {
    StandingOrder::from_order_id(fixtures::account(), OrderId::new("SO-1").unwrap(), monthly(1))
}

/// A refusal before sending: typed, the session usable, nothing sent.
fn refused_before_sending<D: Driver, O: Operation>(bank: &MockBank, access: &mut D, op: O) {
    let sent = flow::messages(bank);
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();
    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(bank), sent);
}

/// Whether a listing of `segment` was sent since message `from`.
fn listed_since(bank: &MockBank, from: usize, segment: &str) -> bool {
    bank.ledger().messages().iter().skip(from).any(|message| message.contains(segment))
}

fn a_scheduled_transfer_known_by_its_id_is_deleted_without_listing<F: Flavour>() {
    let (bank, mut access, transfer) = scheduled_by_id::<F>(Scenario::new());
    let from = flow::messages(&bank);

    let receipt = run(&mut access, DeleteScheduledTransfer::new(&transfer)).unwrap();

    assert_eq!(receipt.value().order_id(), transfer.order_id());
    assert_eq!(bank.ledger().executed().last().unwrap().transaction(), Transaction::DeleteScheduledTransfer);
    assert!(!listed_since(&bank, from, "HKCSB"), "not listed again");
    assert!(transfer.document().is_none());
}

fn a_scheduled_transfer_known_by_its_id_is_changed_without_listing<F: Flavour>() {
    let (bank, mut access, transfer) = scheduled_by_id::<F>(Scenario::new());
    let from = flow::messages(&bank);

    run(&mut access, ModifyScheduledTransfer::new(&transfer, dated(3_000, "RENT"))).unwrap();

    let last = bank.ledger().executed().last().cloned().unwrap();
    assert_eq!(last.transaction(), Transaction::ModifyScheduledTransfer);
    assert_eq!(Some(last.order_id()), transfer.order_id().map(OrderId::as_str));
    assert_eq!(last.document(), dated(3_000, "RENT").xml());
    assert!(!listed_since(&bank, from, "HKCSB"));
}

fn a_bank_that_wants_the_transfers_data_refuses_a_deletion_by_id_before_sending<F: Flavour>() {
    let (bank, mut access, transfer) = scheduled_by_id::<F>(Scenario::new().order_data_required(true));

    refused_before_sending(&bank, &mut access, DeleteScheduledTransfer::new(&transfer));
}

fn a_standing_order_known_by_its_id_is_deleted_without_listing<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let from = flow::messages(&bank);

    run(&mut access, DeleteStandingOrder::new(&rent_by_id())).unwrap();

    assert_eq!(bank.ledger().executed().last().unwrap().transaction(), Transaction::DeleteStandingOrder);
    assert!(!listed_since(&bank, from, "HKCDB"), "not listed again");
    let listed = flow::done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account())));
    assert!(listed.value().is_empty(), "the bank deleted SO-1");
}

fn a_standing_order_known_by_its_id_is_changed_without_listing<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let document = fixtures::transfer_document(85_000, "RENT");

    let receipt = run(&mut access, ModifyStandingOrder::new(&rent_by_id(), document.clone(), monthly(15))).unwrap();

    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some("SO-1"));
    let last = bank.ledger().executed().last().cloned().unwrap();
    assert_eq!((last.transaction(), last.document()), (Transaction::ModifyStandingOrder, document.xml()));
}

fn a_bank_that_wants_the_orders_data_refuses_a_deletion_by_id_before_sending<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()).order_data_required(true));

    refused_before_sending(&bank, &mut access, DeleteStandingOrder::new(&rent_by_id()));
}

fn a_standing_order_known_by_its_id_cannot_be_suspended<F: Flavour>() {
    // [Messages C.10.2.3.3] HKCDU carries the order as listed (document M).
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));

    refused_before_sending(&bank, &mut access, SuspendStandingOrder::new(&rent_by_id(), Suspension::times(1).unwrap()));
}
