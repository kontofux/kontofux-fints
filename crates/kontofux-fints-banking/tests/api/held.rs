//! Orders the bank holds, through the facade (docs/API.md
//! §3.3): scheduled transfers listed, changed and deleted; standing orders
//! created, listed, changed, suspended and deleted; pending direct debits
//! and batches listed within a period and cancelled; and the record of
//! accepted orders, acknowledged by the receipt's `intent`, which refuses new
//! orders when it is full (docs/API.md §3.5).

use kontofux_fints_banking::ops::{DebitScheme, StandingOrderSchedule, Suspension};
use kontofux_fints_banking::{Effective, Error, OrderKind, Period, Speed, Step, Transfer};
use kontofux_fints_testkit::bank::{
    MockBank, MockDebitBatch, MockDirectDebit, MockStandingOrder, Scenario, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

both_facades!(
    a_scheduled_transfer_is_listed_changed_and_deleted,
    a_standing_order_is_created_and_listed,
    a_listed_standing_order_is_changed_suspended_and_deleted,
    pending_debits_are_listed_within_a_period_and_cancelled,
    a_period_the_bank_does_not_allow_is_refused_before_sending,
    an_accepted_order_stays_in_the_record_until_acknowledged,
    a_full_record_refuses_new_orders_before_anything_is_sent,
);

fn rent() -> Transfer {
    Transfer::new("Hausverwaltung Muster", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(75_000))
        .purpose("Miete")
}

fn a_scheduled_transfer_is_listed_changed_and_deleted<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let order = bank.prepare_scheduled_transfer(&account, &rent(), fixtures::date(2, 1)).unwrap();
    let step = bank.submit(&credentials, order).unwrap();
    let receipt = finish(&mut bank, step).unwrap();

    let listed = done(bank.scheduled_transfers(&credentials, &account)).into_value();
    let [pending] = listed.as_slice() else { panic!("one pending transfer: {listed:?}") };
    let pending = pending.order();
    assert_eq!(pending.order_id(), receipt.value().order_id());
    let change =
        bank.prepare_change_scheduled(pending, &rent().purpose("Miete Februar"), fixtures::date(2, 2)).unwrap();
    assert_eq!(change.summary().kind(), OrderKind::ChangeScheduledTransfer);
    let step = bank.submit(&credentials, change).unwrap();
    finish(&mut bank, step).unwrap();
    let listed = done(bank.scheduled_transfers(&credentials, &account)).into_value();
    let deletion = bank.prepare_delete_scheduled(listed[0].order(), None).unwrap();
    assert_eq!(deletion.summary().kind(), OrderKind::DeleteScheduledTransfer);
    let step = bank.submit(&credentials, deletion).unwrap();
    finish(&mut bank, step).unwrap();

    let executed: Vec<_> = mock.ledger().executed().iter().map(|order| order.transaction()).collect();
    assert_eq!(
        executed,
        [Transaction::ScheduledTransfer, Transaction::ModifyScheduledTransfer, Transaction::DeleteScheduledTransfer]
    );
    assert!(done(bank.scheduled_transfers(&credentials, &account)).value().is_empty());
}

fn a_standing_order_is_created_and_listed<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let monthly = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();

    let order = bank.prepare_standing_order(&account, &rent(), monthly).unwrap();
    assert_eq!(order.summary().execution_date(), Some(fixtures::date(2, 1)));
    let step = bank.submit(&credentials, order).unwrap();
    finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed()[0].transaction(), Transaction::CreateStandingOrder);
    assert_eq!(done(bank.standing_orders(&credentials, &account)).value().len(), 1);
}

fn a_listed_standing_order_is_changed_suspended_and_deleted<F: Flavour>() {
    let schedule = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();
    let held = MockStandingOrder::new(
        fixtures::iban(fixtures::IBAN),
        "SO-1",
        fixtures::transfer_document(75_000, "RENT"),
        schedule.clone(),
    );
    let (mock, mut bank) = logged_in::<F>(Scenario::new().standing_order(held));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let listed = done(bank.standing_orders(&credentials, &account)).into_value();
    let standing = listed[0].order();

    let change = bank.prepare_change_standing_order(standing, &rent(), schedule, Effective::Now).unwrap();
    let step = bank.submit(&credentials, change).unwrap();
    finish(&mut bank, step).unwrap();
    let suspension = bank.prepare_suspend_standing_order(standing, Suspension::times(2).unwrap(), None).unwrap();
    assert_eq!(suspension.summary().kind(), OrderKind::SuspendStandingOrder);
    let step = bank.submit(&credentials, suspension).unwrap();
    finish(&mut bank, step).unwrap();
    let deletion = bank.prepare_delete_standing_order(standing, Effective::Now, None).unwrap();
    assert_eq!(deletion.summary().kind(), OrderKind::DeleteStandingOrder);
    let step = bank.submit(&credentials, deletion).unwrap();
    finish(&mut bank, step).unwrap();

    let executed: Vec<_> = mock.ledger().executed().iter().map(|order| order.transaction()).collect();
    assert_eq!(
        executed,
        [Transaction::ModifyStandingOrder, Transaction::SuspendStandingOrder, Transaction::DeleteStandingOrder]
    );
}

fn debit_bank() -> Scenario {
    let batch = |id, day| {
        let iban = fixtures::iban(fixtures::IBAN);
        MockDebitBatch::new(iban, id, fixtures::date(1, 2), fixtures::date(1, day), 2, fixtures::euros(7_200))
    };
    let debit = MockDirectDebit::new(fixtures::iban(fixtures::IBAN), "DD-1", fixtures::debit_document(4_800, "FEE"));
    Scenario::new()
        .sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008(), fixtures::camt_052()])
        .pending_debit(debit)
        .pending_debit_batch(batch("EARLY", 9))
        .pending_debit_batch(batch("LATE", 20))
}

fn pending_debits_are_listed_within_a_period_and_cancelled<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(debit_bank().debit_list_period(true));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let late = Period::between(fixtures::date(1, 10), fixtures::date(1, 31));

    let batches = done(bank.debit_batches(&credentials, &account, DebitScheme::Core, late)).into_value();
    let ids: Vec<_> = batches.iter().map(|batch| batch.order_id().as_str().to_owned()).collect();
    assert_eq!(ids, ["LATE"]);
    let step = bank.cancel_debit_batch(&credentials, &batches[0]).unwrap();
    finish(&mut bank, step).unwrap();
    let debits = done(bank.scheduled_debits(&credentials, &account, DebitScheme::Core, Period::all())).into_value();
    let step = bank.cancel_debit(&credentials, &debits[0]).unwrap();
    finish(&mut bank, step).unwrap();

    let executed: Vec<_> = mock.ledger().executed().iter().map(|order| order.transaction()).collect();
    assert_eq!(executed, [Transaction::CancelDebitBatch, Transaction::CancelDirectDebit]);
}

fn a_period_the_bank_does_not_allow_is_refused_before_sending<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(debit_bank());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let result = bank.scheduled_debits(
        &fixtures::credentials(),
        &account,
        DebitScheme::Core,
        Period::since(fixtures::date(1, 10)),
    );

    assert!(matches!(result, Err(Error::NotOffered(_))), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn an_accepted_order_stays_in_the_record_until_acknowledged<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let receipt = flow::transferred(&mut bank, &account, &rent().reference(fixtures::order_ref(5)));

    let id = receipt.intent().expect("the receipt names its record");
    let recorded: Vec<_> =
        bank.accepted_orders().iter().map(|order| (order.id(), order.reference().cloned())).collect();
    assert_eq!(recorded, [(id, Some(fixtures::order_ref(5)))]);
    assert!(bank.acknowledge(id).unwrap());
    assert!(bank.accepted_orders().is_empty());
}

fn a_full_record_refuses_new_orders_before_anything_is_sent<F: Flavour>() {
    // Never dropped, refused instead (docs/API.md §3.5); the capacity is a
    // `Limits` value (here 2).
    let mock = MockBank::new(Scenario::new());
    let mut limits = kontofux_fints::limits::Limits::default();
    limits = limits.with_max_order_records(2);
    let setup = kontofux_fints::setup::Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .limits(limits)
        .build()
        .unwrap();
    let mut bank = F::built(setup, &mock, crate::support::prepared(&mock), Default::default());
    flow::login(&mut bank);
    let account = flow::first_account(&mut bank);
    flow::transferred(&mut bank, &account, &rent());
    flow::transferred(&mut bank, &account, &rent());
    let sent = messages(&mock);

    let refused = bank.prepare_transfer(&account, &rent(), Speed::Standard);

    let Err(Error::OrdersUnsettled(unsettled)) = refused else { panic!("{refused:?}") };
    assert_eq!((unsettled.accepted(), unsettled.limit()), (2, 2));
    assert_eq!(messages(&mock), sent);
    let first = bank.accepted_orders()[0].id();
    bank.acknowledge(first).unwrap();
    assert!(matches!(flow::transfer(&mut bank, &account, &rent(), Speed::Standard), Ok(Step::Challenge(_))));
}
