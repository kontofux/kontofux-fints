//! Orders on held orders through prepare, review and submit: deletions and
//! suspensions carry the application's reference into the record like
//! every other order; what the bank's parameters forbid (a day of a standing order, a
//! dated change or deletion) is refused when the order is prepared, before
//! the user reviews it; dated changes and deletions ("terminierte
//! Änderungen", [Messages C.10.2.3.2, C.10.2.3.6]) go where the bank allows
//! them.

use kontofux_fints_banking::ops::{StandingOrder, StandingOrderSchedule, Suspension};
use kontofux_fints_banking::{Effective, Error, Listed, OrderKind, PreparedOrder, Request, Transfer};
use kontofux_fints_testkit::bank::{MockBank, MockStandingOrder, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

both_facades!(
    a_suspension_and_a_deletion_are_recorded_with_the_applications_reference,
    a_deleted_scheduled_transfer_is_recorded_with_the_applications_reference,
    a_new_standing_order_on_a_day_the_bank_does_not_allow_is_refused_when_prepared,
    a_dated_change_and_deletion_take_effect_from_their_date,
    a_dated_change_or_deletion_the_bank_does_not_allow_is_refused_when_prepared,
    a_dated_deletion_outside_the_lead_time_is_refused_when_prepared,
);

fn monthly(day: u8) -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, day).unwrap()
}

fn rent() -> Transfer {
    Transfer::new("Hausverwaltung Muster", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(75_000))
        .purpose("Miete")
}

/// A bank holding one standing order, `SO-1`, listed with a full document.
fn holding(scenario: Scenario) -> Scenario {
    let document = fixtures::listed_transfer_document(75_000, "RENT-1", "Miete", None);
    scenario.standing_order(MockStandingOrder::new(fixtures::iban(fixtures::IBAN), "SO-1", document, monthly(1)))
}

/// The one standing order the bank lists.
fn listed<B: Facade>(bank: &mut B) -> Listed<StandingOrder> {
    let account = flow::first_account(bank);
    let mut listed = done(bank.standing_orders(&fixtures::credentials(), &account)).into_value();
    listed.remove(0)
}

/// Submits `order` and answers its challenges; the record's reference of it.
fn submitted<B: Facade, O: Request<Value = kontofux_fints_banking::OrderReceipt>>(
    bank: &mut B,
    order: PreparedOrder<O>,
) -> Option<kontofux_fints_banking::OrderRef> {
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    let receipt = finish(bank, step).unwrap();
    let id = receipt.intent().expect("an order is recorded");
    bank.accepted_orders().iter().find(|order| order.id() == id).and_then(|order| order.reference().cloned())
}

fn executed(mock: &MockBank) -> Vec<Transaction> {
    mock.ledger().executed().iter().map(|order| order.transaction()).collect()
}

fn a_suspension_and_a_deletion_are_recorded_with_the_applications_reference<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(holding(Scenario::new()));
    let standing = listed(&mut bank);

    let suspension = Suspension::times(2).unwrap();
    let order = bank.prepare_suspend_standing_order(standing.order(), suspension, Some(fixtures::order_ref(1)));
    let order = order.unwrap();
    let summary = order.summary();
    assert_eq!(summary.kind(), OrderKind::SuspendStandingOrder);
    assert_eq!(summary.held_order_id().map(|id| id.as_str()), Some("SO-1"));
    assert_eq!(summary.suspension(), Some(&Suspension::times(2).unwrap()));
    assert_eq!(summary.payments(), [standing.payment().unwrap().clone()], "what the held order pays");
    assert_eq!(summary.schedule(), Some(&monthly(1)));
    assert_eq!(submitted(&mut bank, order), Some(fixtures::order_ref(1)));

    let deletion = bank.prepare_delete_standing_order(standing.order(), Effective::Now, Some(fixtures::order_ref(2)));
    let deletion = deletion.unwrap();
    assert_eq!(deletion.summary().kind(), OrderKind::DeleteStandingOrder);
    assert_eq!(deletion.summary().effective_date(), None);
    assert_eq!(submitted(&mut bank, deletion), Some(fixtures::order_ref(2)));

    assert_eq!(executed(&mock), [Transaction::SuspendStandingOrder, Transaction::DeleteStandingOrder]);
}

fn a_deleted_scheduled_transfer_is_recorded_with_the_applications_reference<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_scheduled_transfer(&account, &rent(), fixtures::date(2, 1)).unwrap();
    submitted(&mut bank, order);
    let listed = done(bank.scheduled_transfers(&fixtures::credentials(), &account)).into_value();

    let deletion = bank.prepare_delete_scheduled(listed[0].order(), Some(fixtures::order_ref(3))).unwrap();

    assert_eq!(deletion.summary().kind(), OrderKind::DeleteScheduledTransfer);
    assert_eq!(deletion.summary().execution_date(), Some(fixtures::date(2, 1)));
    assert_eq!(deletion.summary().payments()[0].purpose(), Some("Miete"));
    assert_eq!(submitted(&mut bank, deletion), Some(fixtures::order_ref(3)));
    assert_eq!(executed(&mock), [Transaction::ScheduledTransfer, Transaction::DeleteScheduledTransfer]);
}

fn a_new_standing_order_on_a_day_the_bank_does_not_allow_is_refused_when_prepared<F: Flavour>() {
    // "Ausführungstage pro Monat" of HICDES [Messages C.10.2.3.1].
    let (mock, mut bank) = logged_in::<F>(Scenario::new().standing_order_days(&[1, 15]));
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let refused = bank.prepare_standing_order(&account, &rent(), monthly(2));

    assert!(matches!(refused, Err(Error::NotOffered(_))), "{refused:?}");
    assert_eq!(messages(&mock), sent);
    let allowed = bank.prepare_standing_order(&account, &rent(), monthly(15)).unwrap();
    submitted(&mut bank, allowed);
    assert_eq!(executed(&mock), [Transaction::CreateStandingOrder]);
}

fn a_dated_change_and_deletion_take_effect_from_their_date<F: Flavour>() {
    let scenario = holding(Scenario::new()).dated_standing_order_changes(1).dated_standing_order_deletion(true);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let standing = listed(&mut bank);
    let (march, june) = (fixtures::date(3, 1), fixtures::date(6, 1));

    let change = bank.prepare_change_standing_order(standing.order(), &rent(), monthly(1), Effective::From(march));
    let change = change.unwrap();
    assert_eq!(change.summary().effective_date(), Some(march));
    assert_eq!(change.order().effective_date(), Some(march), "sent as shown");
    submitted(&mut bank, change);
    let deletion = bank.prepare_delete_standing_order(standing.order(), Effective::From(june), None).unwrap();
    assert_eq!(deletion.summary().effective_date(), Some(june));
    submitted(&mut bank, deletion);

    let effective: Vec<_> = mock.ledger().executed().iter().map(|order| order.effective()).collect();
    assert_eq!(effective, [Some(march), Some(june)]);
    assert_eq!(executed(&mock), [Transaction::ModifyStandingOrder, Transaction::DeleteStandingOrder]);
}

fn a_dated_change_or_deletion_the_bank_does_not_allow_is_refused_when_prepared<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(holding(Scenario::new()));
    let standing = listed(&mut bank);
    let sent = messages(&mock);
    let march = Effective::From(fixtures::date(3, 1));

    let change = bank.prepare_change_standing_order(standing.order(), &rent(), monthly(1), march);
    let deletion = bank.prepare_delete_standing_order(standing.order(), march, None);

    assert!(matches!(change, Err(Error::NotOffered(_))), "{change:?}");
    assert!(matches!(deletion, Err(Error::NotOffered(_))), "{deletion:?}");
    assert_eq!(messages(&mock), sent);
}

fn a_dated_deletion_outside_the_lead_time_is_refused_when_prepared<F: Flavour>() {
    // The mock bank's HICDLS: one to 360 days ahead; today is 2 January.
    let (_mock, mut bank) = logged_in::<F>(holding(Scenario::new()).dated_standing_order_deletion(true));
    let standing = listed(&mut bank);

    let today = bank.prepare_delete_standing_order(standing.order(), Effective::From(fixtures::date(1, 2)), None);

    let Err(Error::DateOutOfRange { earliest, .. }) = today else { panic!("{today:?}") };
    assert_eq!(earliest, fixtures::date(1, 3));
}
