//! Held orders known only by the bank's order id: a
//! scheduled transfer or standing order the application knows from the
//! receipt of its submission is changed and deleted without listing it
//! again, where the bank does not ask for the order's data or the
//! application kept the document the order was listed with.

use kontofux_fints_banking::ops::{DeleteScheduledTransfer, PendingTransfer, StandingOrder, StandingOrderSchedule};
use kontofux_fints_banking::{Effective, Error, OrderId, PreparedOrder, Transfer};
use kontofux_fints_testkit::bank::{MockBank, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

both_facades!(
    a_scheduled_transfer_known_by_its_id_is_changed_and_deleted_without_listing,
    a_standing_order_known_by_its_id_is_changed_and_deleted_without_listing,
    a_bank_that_wants_the_orders_data_refuses_a_deletion_by_id_when_it_is_prepared,
    the_kept_listed_document_lets_a_deletion_by_id_carry_the_orders_data,
);

fn rent() -> Transfer {
    Transfer::new("Hausverwaltung Muster", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(75_000))
        .purpose("Miete")
}

fn monthly(day: u8) -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, day).unwrap()
}

/// Whether a message since `from` listed held orders with `segment`.
fn listed_since(mock: &MockBank, from: usize, segment: &str) -> bool {
    mock.ledger().messages().iter().skip(from).any(|message| message.contains(segment))
}

/// The order id of the scheduled transfer `bank` submits.
fn scheduled<B: Facade>(bank: &mut B) -> OrderId {
    let account = flow::first_account(bank);
    let order = bank.prepare_scheduled_transfer(&account, &rent(), fixtures::date(2, 1)).unwrap();
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(bank, step).unwrap().value().order_id().cloned().expect("HICSE names the order id")
}

fn a_scheduled_transfer_known_by_its_id_is_changed_and_deleted_without_listing<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let order_id = scheduled(&mut bank);
    let pending = PendingTransfer::from_order_id(fixtures::account(), order_id);
    let (credentials, from) = (fixtures::credentials(), messages(&mock));

    let change = bank.prepare_change_scheduled(&pending, &rent().purpose("Miete Februar"), fixtures::date(2, 2));
    let step = bank.submit(&credentials, change.unwrap()).unwrap();
    finish(&mut bank, step).unwrap();
    let deletion = bank.prepare_delete_scheduled(&pending, None).unwrap();
    let step = bank.submit(&credentials, deletion).unwrap();
    finish(&mut bank, step).unwrap();

    let executed: Vec<_> = mock.ledger().executed().iter().map(|order| order.transaction()).collect();
    let expected =
        [Transaction::ScheduledTransfer, Transaction::ModifyScheduledTransfer, Transaction::DeleteScheduledTransfer];
    assert_eq!(executed, expected);
    assert!(!listed_since(&mock, from, "HKCSB"), "not listed again");
}

fn a_standing_order_known_by_its_id_is_changed_and_deleted_without_listing<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let order = bank.prepare_standing_order(&account, &rent(), monthly(1)).unwrap();
    let step = bank.submit(&credentials, order).unwrap();
    let order_id = finish(&mut bank, step).unwrap().value().order_id().cloned().expect("HICDE names the order id");
    let standing = StandingOrder::from_order_id(account.reference().clone(), order_id, monthly(1));
    let from = messages(&mock);

    let change = bank.prepare_change_standing_order(&standing, &rent(), monthly(15), Effective::Now).unwrap();
    let step = bank.submit(&credentials, change).unwrap();
    finish(&mut bank, step).unwrap();
    let deletion = bank.prepare_delete_standing_order(&standing, Effective::Now, None).unwrap();
    let step = bank.submit(&credentials, deletion).unwrap();
    finish(&mut bank, step).unwrap();

    let executed: Vec<_> = mock.ledger().executed().iter().map(|order| order.transaction()).collect();
    let expected =
        [Transaction::CreateStandingOrder, Transaction::ModifyStandingOrder, Transaction::DeleteStandingOrder];
    assert_eq!(executed, expected);
    assert!(!listed_since(&mock, from, "HKCDB"), "not listed again");
}

fn a_bank_that_wants_the_orders_data_refuses_a_deletion_by_id_when_it_is_prepared<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().order_data_required(true));
    let pending = PendingTransfer::from_order_id(fixtures::account(), scheduled(&mut bank));
    let sent = messages(&mock);

    let error = bank.prepare_delete_scheduled(&pending, None).unwrap_err();

    assert!(matches!(error, Error::NotOffered(_)), "{error:?}");
    assert_eq!(messages(&mock), sent);
}

fn the_kept_listed_document_lets_a_deletion_by_id_carry_the_orders_data<F: Flavour>() {
    // The application kept the document of an earlier listing: the
    // deletion of the order known by its id sends it back, also from a
    // prepared order read back from its bytes.
    let (mock, mut bank) = logged_in::<F>(Scenario::new().order_data_required(true));
    let order_id = scheduled(&mut bank);
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let listed = done(bank.scheduled_transfers(&credentials, &account)).into_value();
    let document = listed[0].order().document().cloned().unwrap();
    let pending = PendingTransfer::from_order_id(fixtures::account(), order_id).with_document(document);

    let deletion = bank.prepare_delete_scheduled(&pending, Some(fixtures::order_ref(9))).unwrap();
    let deletion = PreparedOrder::<DeleteScheduledTransfer>::from_bytes(&deletion.to_bytes()).unwrap();
    let step = bank.submit(&credentials, deletion).unwrap();
    let receipt = finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed().last().unwrap().transaction(), Transaction::DeleteScheduledTransfer);
    let recorded = bank.accepted_orders().iter().find(|order| Some(order.id()) == receipt.intent()).unwrap();
    assert_eq!(recorded.reference(), Some(&fixtures::order_ref(9)));
}
