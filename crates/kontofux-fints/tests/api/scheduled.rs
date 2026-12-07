//! Scheduled transfers after their submission: listed (`HKCSB`), changed
//! (`HKCSA`) and deleted (`HKCSL`) by the order id the bank gave them
//! [Messages C.10.2.2.2 to C.10.2.2.4] (a user must be able
//! to revoke what the library scheduled).

use kontofux_fints::Error;
use kontofux_fints::error::EncodeError;
use kontofux_fints::op::{
    DeleteScheduledTransfer, ModifyScheduledTransfer, PendingTransfer, RequestedExecution, ScheduledTransfer,
    ScheduledTransfers,
};
use kontofux_fints::payload::SepaDocument;
use kontofux_fints::types::OrderId;
use kontofux_fints_testkit::bank::{Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, run, session};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_scheduled_transfer_is_listed_under_the_order_id_of_its_receipt,
    a_listed_scheduled_transfer_is_changed_to_a_new_document,
    a_listed_scheduled_transfer_is_deleted,
    a_change_must_keep_an_execution_date,
);

/// A dated transfer document of `cents`.
fn dated(cents: i64, end_to_end: &str) -> SepaDocument {
    fixtures::transfer_document(cents, end_to_end)
        .with_requested_execution(RequestedExecution::On(fixtures::date(12, 24)))
}

fn listed<D: Driver>(access: &mut D) -> Vec<PendingTransfer> {
    done(access.execute(&fixtures::credentials(), ScheduledTransfers::of(fixtures::account()))).into_value()
}

/// A session at a bank that holds one scheduled transfer, its order id and
/// the transfer as listed.
fn scheduled<F: Flavour>()
-> (kontofux_fints_testkit::bank::MockBank, F::Access<kontofux_fints::store::MemoryStore>, OrderId, PendingTransfer) {
    let (bank, mut access) = session::<F>(Scenario::new());
    let receipt = run(&mut access, ScheduledTransfer::new(fixtures::account(), dated(2_500, "RENT"))).unwrap();
    let order_id = receipt.value().order_id().expect("HICSE names the order id").clone();
    let transfer = listed(&mut access).remove(0);
    (bank, access, order_id, transfer)
}

fn a_scheduled_transfer_is_listed_under_the_order_id_of_its_receipt<F: Flavour>() {
    let (_bank, mut access, order_id, transfer) = scheduled::<F>();

    assert_eq!(transfer.order_id(), Some(&order_id));
    assert_eq!(transfer.document().unwrap().bytes(), dated(2_500, "RENT").xml());
    assert_eq!(transfer.account().iban().map(|iban| iban.as_str()), Some(fixtures::IBAN));
    assert_eq!(listed(&mut access).len(), 1, "listing executes nothing");
}

fn a_listed_scheduled_transfer_is_changed_to_a_new_document<F: Flavour>() {
    let (bank, mut access, order_id, transfer) = scheduled::<F>();
    let changed = dated(3_000, "RENT");

    let receipt = run(&mut access, ModifyScheduledTransfer::new(&transfer, changed.clone())).unwrap();

    assert_eq!(receipt.value().order_id(), Some(&order_id));
    let last = bank.ledger().executed().last().cloned().unwrap();
    assert_eq!((last.transaction(), last.order_id()), (Transaction::ModifyScheduledTransfer, order_id.as_str()));
    assert_eq!(listed(&mut access)[0].document().unwrap().bytes(), changed.xml());
}

fn a_listed_scheduled_transfer_is_deleted<F: Flavour>() {
    let (bank, mut access, order_id, transfer) = scheduled::<F>();

    let receipt = run(&mut access, DeleteScheduledTransfer::new(&transfer)).unwrap();

    assert_eq!(receipt.value().order_id(), Some(&order_id), "the receipt names the deleted transfer");
    assert_eq!(bank.ledger().executed().last().unwrap().transaction(), Transaction::DeleteScheduledTransfer);
    assert!(listed(&mut access).is_empty());
}

fn a_change_must_keep_an_execution_date<F: Flavour>() {
    // [Messages C.10.2.2.2] the change carries the whole transfer as it is
    // to be executed: on a day.
    let (bank, mut access, _order_id, transfer) = scheduled::<F>();
    let sent = flow::messages(&bank);
    let undated =
        fixtures::transfer_document(3_000, "RENT").with_requested_execution(RequestedExecution::AsSoonAsPossible);

    let error = access.execute(&fixtures::credentials(), ModifyScheduledTransfer::new(&transfer, undated)).unwrap_err();

    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "execution_date" })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent, "nothing sent");
}
