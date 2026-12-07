//! SEPA standing orders: list, create, modify, delete
//! ([Messages C.10.2.3]; ARCHITECTURE §9.1).

use kontofux_fints::Error;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::{DialogFate, NotOffered};
use kontofux_fints::op::{
    Accounts, Balance, BatchTransfer, CreateStandingOrder, CreditTransfer, DeleteStandingOrder, InstantStatus,
    ModifyStandingOrder, Operation, OperationKind, ScheduledTransfer, StandingOrder, StandingOrderSchedule,
    StandingOrders, Statement, SuspendStandingOrder, Suspension, TanMedia, preflight,
};
use kontofux_fints::sca::Step;
use kontofux_fints::types::VirtualDate;
use kontofux_fints::types::{OrderId, Time};
use kontofux_fints_testkit::bank::{MockStandingOrder, MockSuspension, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, run, session};
use crate::support::{Driver, Flavour};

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

/// The account's standing orders as the bank lists them now.
fn listed<D: Driver>(access: &mut D) -> Vec<StandingOrder> {
    done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account()))).into_value()
}

both_drivers!(
    the_banks_standing_orders_are_listed,
    the_list_can_be_read_through_pages,
    a_new_standing_order_is_authorised_and_gets_an_order_id,
    a_listed_standing_order_is_modified,
    a_listed_standing_order_is_deleted,
    a_list_cut_into_pages_yields_every_order_once,
    a_listed_order_keeps_its_virtual_dates,
    a_listed_order_carries_its_suspension_and_what_may_be_done_with_it,
    a_dated_change_names_its_date,
    a_dated_change_the_bank_does_not_allow_is_refused_before_sending,
    a_dated_deletion_names_its_date,
    a_dated_deletion_the_bank_does_not_allow_is_refused_before_sending,
    a_standing_order_is_one_undated_payment,
    a_listed_standing_order_is_suspended,
    a_preflight_refuses_a_day_the_bank_does_not_allow_without_sending,
    an_order_known_by_its_id_with_its_listed_document_is_deleted_where_the_bank_wants_the_data,
);

/// The rent order and two more, `SO-1` to `SO-3`.
fn three_orders() -> Scenario {
    let order = |id: &str, end_to_end: &str| {
        MockStandingOrder::new(
            fixtures::iban(fixtures::IBAN),
            id,
            fixtures::transfer_document(5_000, end_to_end),
            monthly(15),
        )
    };
    Scenario::new().standing_order(rent()).standing_order(order("SO-2", "GYM")).standing_order(order("SO-3", "NEWS"))
}

/// The listed order `SO-1` of a bank that holds [`rent`].
fn listed_rent<F: Flavour>(
    scenario: Scenario,
) -> (kontofux_fints_testkit::bank::MockBank, F::Access<kontofux_fints::store::MemoryStore>, StandingOrder) {
    let (bank, mut access) = session::<F>(scenario.standing_order(rent()));
    let order = listed(&mut access).remove(0);
    (bank, access, order)
}

/// A refusal before sending: typed, the session usable, nothing sent.
fn refused_before_sending<D: Driver, O: Operation>(
    bank: &kontofux_fints_testkit::bank::MockBank,
    access: &mut D,
    op: O,
) {
    let sent = flow::messages(bank);
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();
    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(bank), sent);
    assert!(bank.ledger().executed().is_empty());
}

fn the_banks_standing_orders_are_listed<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));

    let orders = listed(&mut access);

    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].order_id().map(OrderId::as_str), Some("SO-1"));
    assert_eq!(orders[0].schedule(), &monthly(1));
    assert_eq!(orders[0].document().unwrap().bytes(), fixtures::transfer_document(80_000, "RENT").xml());
    assert_eq!(orders[0].account().iban().map(|iban| iban.as_str()), Some(fixtures::IBAN));
}

fn the_list_can_be_read_through_pages<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let credentials = fixtures::credentials();
    let mut pages = access.pages(&credentials, StandingOrders::of(fixtures::account()));

    let mut orders = Vec::new();
    while let Some(page) = <F::Access<kontofux_fints::store::MemoryStore> as Driver>::next_page(&mut pages) {
        match page.unwrap() {
            Step::Done(reply) => orders.extend(reply.into_value()),
            Step::Challenge(challenge) => panic!("listing needs no authorisation here: {challenge:?}"),
        }
    }

    assert_eq!(orders.len(), 1);
}

fn a_new_standing_order_is_authorised_and_gets_an_order_id<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let order = CreateStandingOrder::new(fixtures::account(), fixtures::transfer_document(80_000, "RENT"), monthly(15))
        .with_reference(fixtures::order_ref(1));

    let receipt = run(&mut access, order).unwrap();

    let ledger = bank.ledger();
    assert_eq!(ledger.executed().len(), 1);
    assert_eq!(ledger.executed()[0].transaction(), Transaction::CreateStandingOrder);
    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some(ledger.executed()[0].order_id()));
    let orders = listed(&mut access);
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].order_id(), receipt.value().order_id());
    assert_eq!(orders[0].schedule(), &monthly(15));
}

fn a_listed_standing_order_is_modified<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let order = listed(&mut access).remove(0);
    let new_schedule = monthly(StandingOrderSchedule::ULTIMO).until(fixtures::date(12, 31));

    let change = ModifyStandingOrder::new(&order, fixtures::transfer_document(85_000, "RENT"), new_schedule.clone());
    run(&mut access, change).unwrap();

    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::ModifyStandingOrder);
    let orders = listed(&mut access);
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].order_id().map(OrderId::as_str), Some("SO-1"));
    assert_eq!(orders[0].schedule(), &new_schedule);
    assert_eq!(orders[0].document().unwrap().bytes(), fixtures::transfer_document(85_000, "RENT").xml());
}

fn a_listed_standing_order_is_deleted<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let order = listed(&mut access).remove(0);

    run(&mut access, DeleteStandingOrder::new(&order)).unwrap();

    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::DeleteStandingOrder);
    assert!(listed(&mut access).is_empty());
}

fn a_list_cut_into_pages_yields_every_order_once<F: Flavour>() {
    // HKCDB continues with a touchdown point like any paged transaction
    // [Messages C.10.2.3.4, Formals B.6.3].
    let (bank, mut access) = session::<F>(three_orders().standing_orders_per_page(2));
    let credentials = fixtures::credentials();
    let mut pages = access.pages(&credentials, StandingOrders::of(fixtures::account()));

    let (mut ids, mut touchdowns) = (Vec::new(), Vec::new());
    while let Some(page) = <F::Access<kontofux_fints::store::MemoryStore> as Driver>::next_page(&mut pages) {
        let Step::Done(reply) = page.unwrap() else { panic!("listing needs no authorisation here") };
        touchdowns.push(reply.touchdown().is_some());
        ids.extend(reply.value().iter().map(|order| order.order_id().map(|id| id.as_str().to_owned())));
    }

    assert_eq!(ids, [Some("SO-1".to_owned()), Some("SO-2".to_owned()), Some("SO-3".to_owned())]);
    assert_eq!(touchdowns, [true, false]);
    assert_eq!(bank.ledger().submissions(Transaction::StandingOrders), 2);
}

fn a_listed_order_keeps_its_virtual_dates<F: Flavour>() {
    // "Erstmals/Letztmals ausführen am" are `vdat`: 31 April is a valid
    // value [Formals B.4.1, Messages D "Dauerauftragdetails"].
    let schedule =
        StandingOrderSchedule::monthly(VirtualDate::new(2026, 4, 31).unwrap(), 1, StandingOrderSchedule::ULTIMO)
            .unwrap()
            .until(VirtualDate::new(2026, 11, 31).unwrap());
    let order = MockStandingOrder::new(
        fixtures::iban(fixtures::IBAN),
        "SO-9",
        fixtures::transfer_document(100, "V"),
        schedule.clone(),
    );
    let (_bank, mut access) = session::<F>(Scenario::new().standing_order(order));

    let orders = listed(&mut access);

    assert_eq!(orders[0].schedule(), &schedule);
    assert_eq!(orders[0].schedule().first().to_date(), None, "no calendar date, and not an error");
}

fn a_listed_order_carries_its_suspension_and_what_may_be_done_with_it<F: Flavour>() {
    // HICDB: "Aussetzung", "Auftrag änderbar/aussetzbar/löschbar"
    // [Messages C.10.2.3.4].
    let suspension =
        MockSuspension::between(fixtures::date(7, 1), fixtures::date(9, 1)).with_amount(fixtures::euros(20_000));
    let order = rent().suspended(suspension).changeable(Some(false)).suspendable(None).deletable(Some(true));
    let (_bank, mut access) = session::<F>(Scenario::new().standing_order(order));

    let orders = listed(&mut access);

    let suspension = orders[0].suspension().expect("the suspension");
    assert_eq!((suspension.from(), suspension.until()), (Some(fixtures::date(7, 1)), Some(fixtures::date(9, 1))));
    assert_eq!((suspension.count(), suspension.is_yearly()), (None, false));
    assert_eq!(suspension.amount(), Some(fixtures::euros(20_000)));
    assert_eq!(orders[0].changeable(), Some(false));
    assert_eq!(orders[0].suspendable(), None, "not stated is not the same as yes");
    assert_eq!(orders[0].deletable(), Some(true));
}

fn a_dated_change_names_its_date<F: Flavour>() {
    // HKCDN "Ausführungsdatum": allowed where "Anzahl terminierte
    // Änderungen" >= 1 [Messages C.10.2.3.2].
    let (bank, mut access, order) = listed_rent::<F>(Scenario::new().dated_standing_order_changes(1));
    let change = ModifyStandingOrder::new(&order, fixtures::transfer_document(85_000, "RENT"), monthly(1))
        .effective(fixtures::date(7, 1));
    assert_eq!(change.effective_date(), Some(fixtures::date(7, 1)));

    run(&mut access, change).unwrap();

    assert_eq!(bank.ledger().executed()[0].effective(), Some(fixtures::date(7, 1)));
}

fn a_dated_change_the_bank_does_not_allow_is_refused_before_sending<F: Flavour>() {
    let (bank, mut access, order) = listed_rent::<F>(Scenario::new());
    let change = ModifyStandingOrder::new(&order, fixtures::transfer_document(85_000, "RENT"), monthly(1))
        .effective(fixtures::date(7, 1));

    refused_before_sending(&bank, &mut access, change);
}

fn a_dated_deletion_names_its_date<F: Flavour>() {
    // HKCDL "Ausführungsdatum": allowed where "Löschung terminierbar" = J
    // [Messages C.10.2.3.6].
    let (bank, mut access, order) = listed_rent::<F>(Scenario::new().dated_standing_order_deletion(true));

    run(&mut access, DeleteStandingOrder::new(&order).effective(fixtures::date(12, 1))).unwrap();

    let ledger = bank.ledger();
    assert_eq!(ledger.executed()[0].transaction(), Transaction::DeleteStandingOrder);
    assert_eq!(ledger.executed()[0].effective(), Some(fixtures::date(12, 1)));
}

fn a_dated_deletion_the_bank_does_not_allow_is_refused_before_sending<F: Flavour>() {
    let (bank, mut access, order) = listed_rent::<F>(Scenario::new());

    refused_before_sending(&bank, &mut access, DeleteStandingOrder::new(&order).effective(fixtures::date(12, 1)));
}

/// A persisted challenge names the kind of its operation (ARCHITECTURE
/// §10.3), so every operation needs a kind of its own: a challenge of one
/// can never be loaded as the challenge of another.
#[test]
fn every_operation_has_a_kind_of_its_own() {
    let kinds = [
        Accounts::KIND,
        Balance::KIND,
        Statement::KIND,
        TanMedia::KIND,
        CreditTransfer::KIND,
        ScheduledTransfer::KIND,
        BatchTransfer::KIND,
        StandingOrders::KIND,
        CreateStandingOrder::KIND,
        ModifyStandingOrder::KIND,
        DeleteStandingOrder::KIND,
        InstantStatus::KIND,
        OperationKind::Custom,
    ];
    for (index, kind) in kinds.iter().enumerate() {
        assert!(!kinds[index + 1..].contains(kind), "{kind:?} is used twice");
    }
}

fn a_standing_order_is_one_undated_payment<F: Flavour>() {
    // [Messages C.10.2.3.1, C.10.2.3.2]: the document of a standing order
    // holds one transaction; its dates are in the segment, not in the
    // document.
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let order = listed(&mut access).remove(0);
    let sent = flow::messages(&bank);
    let several = || fixtures::transfer_document(80_000, "RENT").with_transactions(2);
    let dated = || {
        let date = kontofux_fints::types::Date::new(2026, 12, 24).unwrap();
        fixtures::transfer_document(80_000, "RENT")
            .with_requested_execution(kontofux_fints::payload::RequestedExecution::On(date))
    };
    let expect = |error: Error, field: &str| {
        assert!(
            matches!(&error, Error::Invalid(EncodeError::Inconsistent { field: found }) if *found == field),
            "{error:?}"
        );
    };
    let credentials = fixtures::credentials();
    expect(
        access
            .execute(&credentials, CreateStandingOrder::new(fixtures::account(), several(), monthly(15)))
            .unwrap_err(),
        "transactions",
    );
    expect(
        access.execute(&credentials, CreateStandingOrder::new(fixtures::account(), dated(), monthly(15))).unwrap_err(),
        "execution_date",
    );
    expect(
        access.execute(&credentials, ModifyStandingOrder::new(&order, several(), monthly(15))).unwrap_err(),
        "transactions",
    );
    assert_eq!(flow::messages(&bank), sent, "nothing sent");
}

fn a_listed_standing_order_is_suspended<F: Flavour>() {
    // [Messages C.10.2.3.3] HKCDU names the listed order and the
    // suspension; the bank's list shows it from then on.
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent()));
    let order = listed(&mut access).remove(0);
    let suspension = Suspension::times(2).unwrap().every_year();

    let receipt = run(&mut access, SuspendStandingOrder::new(&order, suspension)).unwrap();

    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some("SO-1"));
    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::SuspendStandingOrder);
    let shown = listed(&mut access).remove(0);
    let shown = shown.suspension().expect("the list shows the suspension");
    assert_eq!((shown.count(), shown.is_yearly(), shown.until()), (Some(2), true, None));
}

fn a_preflight_refuses_a_day_the_bank_does_not_allow_without_sending<F: Flavour>() {
    // "Ausführungstage pro Monat" of HICDES [Messages C.10.2.3.1], checked
    // when an application prepares the order, not only when it sends it.
    let (bank, access) = session::<F>(Scenario::new().standing_order_days(&[1, 15]));
    let sent = flow::messages(&bank);
    let order =
        |day| CreateStandingOrder::new(fixtures::account(), fixtures::transfer_document(100, "E2E"), monthly(day));

    let refused = preflight(&order(2), &bank.setup(), access.state());

    assert!(matches!(refused, Err(Error::NotOffered(NotOffered::NotAllowed { .. }))), "{refused:?}");
    assert!(preflight(&order(15), &bank.setup(), access.state()).is_ok());
    assert_eq!(flow::messages(&bank), sent);
}

fn an_order_known_by_its_id_with_its_listed_document_is_deleted_where_the_bank_wants_the_data<F: Flavour>() {
    // "Senden der Auftragsdaten erforderlich" [Messages C.10.2.3.6]: the
    // application kept the document of an earlier listing.
    let (bank, mut access, order) = listed_rent::<F>(Scenario::new().order_data_required(true));
    let id = order.order_id().cloned().unwrap();
    let bare = StandingOrder::from_order_id(fixtures::account(), id, monthly(1));
    let refused = preflight(&DeleteStandingOrder::new(&bare), &bank.setup(), access.state());
    assert!(matches!(refused, Err(Error::NotOffered(_))), "{refused:?}");

    let kept = bare.with_document(order.document().cloned().unwrap()).with_execution_time(Time::new(9, 0, 0).unwrap());
    assert_eq!(kept.execution_time(), Some(Time::new(9, 0, 0).unwrap()));
    run(&mut access, DeleteStandingOrder::new(&kept)).unwrap();

    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::DeleteStandingOrder);
}
