//! The user's exemption orders through the facade: listed, shown with
//! everything the user declares, submitted and recorded like every order;
//! what cannot be sent is refused by field when it is prepared.

use kontofux_fints_banking::ops::{ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder};
use kontofux_fints_banking::{
    Amount, Challenge, Date, Error, ExemptionOrder, ExemptionOrderDetails, Field, FieldProblem, Gap, MaritalStatus,
    OrderFate, OrderId, OrderKind, PreparedOrder, Request, Step,
};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockExemptionOrder, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures::{self, date, euros};

use crate::support::flow::{self, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

both_facades!(
    an_order_is_submitted_changed_and_deleted_as_shown,
    a_joint_order_says_that_the_partner_agrees_and_needs_it,
    kept_orders_read_back_as_shown,
    what_cannot_be_sent_is_refused_by_field,
    what_the_bank_did_not_describe_enough_is_refused_when_prepared,
    an_order_the_last_list_does_not_have_unchanged_is_not_touched,
    a_second_order_from_the_same_list_is_refused,
    a_list_that_was_read_in_part_is_said_to_be,
    a_lost_answer_is_in_doubt,
);

fn exempted() -> MockExemptionOrder {
    MockExemptionOrder::new("F-1", euros(80_000), date(1, 1)).submitted(date(1, 2)).used(euros(100))
}

fn joint() -> MockExemptionOrder {
    exempted().marital_status(Some(MaritalStatus::MarriedJointly))
}

fn listed<B: Facade>(bank: &mut B) -> Vec<ExemptionOrder> {
    let step = bank.exemption_orders(&fixtures::credentials(), &[]).unwrap();
    finish(bank, step).unwrap().into_value()
}

fn details(amount: Amount, status: MaritalStatus) -> ExemptionOrderDetails {
    ExemptionOrderDetails::new(amount, date(2, 1), status)
}

fn single(cents: i64) -> ExemptionOrderDetails {
    details(euros(cents), MaritalStatus::Single)
}

fn executed(mock: &MockBank) -> Vec<String> {
    let ledger = mock.ledger();
    ledger.executed().iter().map(|order| String::from_utf8(order.document().to_vec()).unwrap()).collect()
}

fn an_order_is_submitted_changed_and_deleted_as_shown<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    assert!(listed(&mut bank).is_empty());

    let order = bank.prepare_exemption_order(&account, &single(80_000), Some(fixtures::order_ref(1))).unwrap();
    let summary = order.summary();
    assert_eq!((summary.kind(), summary.message_id()), (OrderKind::CreateExemptionOrder, ""));
    assert!(summary.payments().is_empty() && summary.held_order_id().is_none());
    let shown = summary.exemption_order().unwrap();
    assert_eq!((shown.order(), shown.details(), shown.partner_consent()), (None, Some(&single(80_000)), false));
    let debug = format!("{order:?}");
    for hidden in ["800", "Single", "2026-02-01"] {
        assert!(!debug.contains(hidden), "{debug}");
    }
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    assert!(matches!(step, Step::Challenge(_)) && executed(&mock).is_empty(), "nothing before the TAN");
    let receipt = finish(&mut bank, step).unwrap();
    let entry = listed(&mut bank).remove(0);
    assert_eq!(receipt.value().order_id(), entry.id());
    assert_eq!(bank.accepted_orders()[0].reference(), Some(&fixtures::order_ref(1)));

    let new = details(euros(50_000), MaritalStatus::Widowed).until(date(12, 31));
    let order = bank.prepare_change_exemption_order(&account, &entry, &new, None).unwrap();
    let summary = order.summary();
    assert_eq!((summary.kind(), summary.held_order_id()), (OrderKind::ChangeExemptionOrder, entry.id()));
    let shown = summary.exemption_order().unwrap();
    assert_eq!(shown.order().and_then(ExemptionOrder::amount), Some(euros(80_000)));
    assert_eq!(shown.details(), Some(&new));
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    let entry = listed(&mut bank).remove(0);
    assert_eq!((entry.amount(), entry.valid_to()), (Some(euros(50_000)), Some(date(12, 31))));

    let order = bank.prepare_delete_exemption_order(&account, &entry, true, None).unwrap();
    let summary = order.summary();
    assert_eq!((summary.kind(), summary.held_order_id()), (OrderKind::DeleteExemptionOrder, entry.id()));
    let shown = summary.exemption_order().unwrap();
    assert_eq!((shown.details(), shown.partner_consent()), (None, false), "no partner is spoken of");
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    assert!(listed(&mut bank).is_empty());
    assert_eq!(
        executed(&mock),
        ["800|2026-02-01||Single||", "500|2026-02-01|2026-12-31|Widowed||", "500|2026-02-01|2026-12-31|Widowed||",]
    );
}

fn a_joint_order_says_that_the_partner_agrees_and_needs_it<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().exemption_order(joint()));
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let sent = messages(&mock);
    let alone = details(euros(200_000), MaritalStatus::MarriedJointly);
    for error in [
        bank.prepare_exemption_order(&account, &alone, None).unwrap_err(),
        bank.prepare_change_exemption_order(&account, &entry, &alone, None).unwrap_err(),
        bank.prepare_delete_exemption_order(&account, &entry, false, None).unwrap_err(),
    ] {
        let Error::Field(found) = &error else { panic!("{error:?}") };
        assert_eq!((found.field(), found.problem()), (Field::PartnerConsent, &FieldProblem::Missing));
    }
    assert_eq!(messages(&mock), sent);

    let agreed = alone.with_partner_consent();
    let order = bank.prepare_change_exemption_order(&account, &entry, &agreed, None).unwrap();
    assert!(order.summary().exemption_order().unwrap().partner_consent());
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    let entry = listed(&mut bank).remove(0);
    let order = bank.prepare_delete_exemption_order(&account, &entry, true, None).unwrap();
    assert!(order.summary().exemption_order().unwrap().partner_consent());
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    let joint = "2000|2026-02-01||MarriedJointly|J|2026-01-02";
    assert_eq!(executed(&mock), ["2000|2026-02-01||MarriedJointly|J|", joint]);
}

/// The kept form of `order` reads back as shown, and no changed byte of it
/// is read.
fn reads_back<O: Request + PartialEq + std::fmt::Debug>(order: &PreparedOrder<O>) {
    let bytes = order.to_bytes();
    let read = PreparedOrder::<O>::from_bytes(&bytes).unwrap();
    assert_eq!((read.summary(), read.order()), (order.summary(), order.order()));
    assert_eq!(read.to_bytes(), bytes);
    for position in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[position] ^= 0x04;
        assert!(PreparedOrder::<O>::from_bytes(&changed).is_err(), "byte {position}");
    }
}

fn kept_orders_read_back_as_shown<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().exemption_order(joint().until(date(12, 31))));
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let bare = ExemptionOrder::new(OrderId::new("F-1").unwrap(), date(1, 1), euros(80_000))
        .with_marital_status(MaritalStatus::Single);
    let reference = Some(fixtures::order_ref(6));
    let statuses = [
        MaritalStatus::Single,
        MaritalStatus::MarriedJointly,
        MaritalStatus::MarriedSeparately,
        MaritalStatus::Divorced,
        MaritalStatus::Separated,
        MaritalStatus::Widowed,
    ];
    for status in statuses {
        let new = details(euros(12_345), status).with_partner_consent();
        reads_back(&bank.prepare_exemption_order(&account, &new, None).unwrap());
        let until = new.until(date(12, 31));
        reads_back(&bank.prepare_change_exemption_order(&account, &entry, &until, reference.clone()).unwrap());
    }
    reads_back(&bank.prepare_change_exemption_order(&account, &bare, &single(0), None).unwrap());
    reads_back(&bank.prepare_delete_exemption_order(&account, &bare, false, None).unwrap());
    let kept = bank.prepare_delete_exemption_order(&account, &entry, true, reference).unwrap();
    reads_back(&kept);

    // One kind of order is never read as another.
    let bytes = kept.to_bytes();
    assert!(PreparedOrder::<CreateExemptionOrder>::from_bytes(&bytes).is_err());
    assert!(PreparedOrder::<ChangeExemptionOrder>::from_bytes(&bytes).is_err());
    let read = PreparedOrder::<DeleteExemptionOrder>::from_bytes(&bytes).unwrap();
    let step = bank.submit(&fixtures::credentials(), read).unwrap();
    finish(&mut bank, step).unwrap();
    assert_eq!(executed(&mock), ["800|2026-01-01|2026-12-31|MarriedJointly|J|2026-01-02"]);
}

fn what_cannot_be_sent_is_refused_by_field<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().exemption_order(exempted()));
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let sent = messages(&mock);
    let francs = Amount { currency: kontofux_fints_banking::Currency::new("CHF").unwrap(), ..euros(100) };
    let of = |amount| details(amount, MaritalStatus::Single);
    let cases = [
        (of(francs), Field::Amount, FieldProblem::NotEuro),
        (of(euros(-1)), Field::Amount, FieldProblem::NotAllowed),
        (of(Amount::eur("0.001").unwrap()), Field::Amount, FieldProblem::NotAllowed),
        (single(100).until(date(1, 31)), Field::ValidTo, FieldProblem::NotAllowed),
    ];
    for (details, field, problem) in cases {
        for error in [
            bank.prepare_exemption_order(&account, &details, None).unwrap_err(),
            bank.prepare_change_exemption_order(&account, &entry, &details, None).unwrap_err(),
        ] {
            let Error::Field(found) = &error else { panic!("{error:?}") };
            assert_eq!((found.field(), found.problem()), (field, &problem));
            assert!(!format!("{error:?} {error}").contains("0.001"), "no tax data in errors");
        }
    }
    assert_eq!(messages(&mock), sent);
}

fn what_the_bank_did_not_describe_enough_is_refused_when_prepared<F: Flavour>() {
    let certificate = MockExemptionOrder::certificate("N-1", Date::new(2025, 1, 1).unwrap());
    let scenario = Scenario::new()
        .exemption_order(certificate)
        .exemption_order(exempted().without_listed_id())
        .exemption_order(exempted().marital_status(None));
    let (mock, mut bank) = logged_in::<F>(scenario.clone());
    let account = flow::first_account(&mut bank);
    let entries = listed(&mut bank);
    let sent = messages(&mock);
    for entry in &entries[..2] {
        let change = bank.prepare_change_exemption_order(&account, entry, &single(100), None);
        assert!(matches!(change, Err(Error::NotOffered(_))), "{change:?}");
        let delete = bank.prepare_delete_exemption_order(&account, entry, false, None);
        assert!(matches!(delete, Err(Error::NotOffered(_))), "{delete:?}");
    }
    // The bank wants the marital status of an order it is to delete.
    let error = bank.prepare_delete_exemption_order(&account, &entries[2], false, None).unwrap_err();
    let Error::Field(found) = &error else { panic!("{error:?}") };
    assert_eq!((found.field(), found.problem()), (Field::MaritalStatus, &FieldProblem::Missing));
    assert_eq!(messages(&mock), sent);
    // The user says it, and the order is still the one that was listed.
    let told = entries[2].clone().with_marital_status(MaritalStatus::Single);
    let order = bank.prepare_delete_exemption_order(&account, &told, false, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    assert_eq!(executed(&mock).len(), 1);

    let (_mock, mut bank) = logged_in::<F>(scenario.not_offered(Transaction::ChangeExemptionOrder));
    let change = bank.prepare_change_exemption_order(&account, &told, &single(100), None);
    assert!(matches!(change, Err(Error::NotOffered(_))), "{change:?}");
}

fn an_order_the_last_list_does_not_have_unchanged_is_not_touched<F: Flavour>() {
    // Another login has another order under the same id.
    let other = MockExemptionOrder::new("F-1", euros(30_000), date(1, 1));
    let (_mock, mut elsewhere) = logged_in::<F>(Scenario::new().exemption_order(other));
    let foreign = listed(&mut elsewhere).remove(0);
    let (mock, mut bank) = logged_in::<F>(Scenario::new().exemption_order(exempted()));
    let account = flow::first_account(&mut bank);
    let own = listed(&mut bank).remove(0);
    // A status that contradicts the listed one is not the listed order.
    let retold = own.clone().with_marital_status(MaritalStatus::Divorced);
    let sent = messages(&mock);
    for entry in [&foreign, &retold] {
        let change = bank.prepare_change_exemption_order(&account, entry, &single(50_000), None).unwrap();
        let delete = bank.prepare_delete_exemption_order(&account, entry, false, None).unwrap();
        for error in [
            bank.submit(&fixtures::credentials(), change).unwrap_err(),
            bank.submit(&fixtures::credentials(), delete).unwrap_err(),
        ] {
            let Error::Field(found) = &error else { panic!("{error:?}") };
            assert_eq!((found.field(), found.problem()), (Field::ExemptionOrder, &FieldProblem::NotListed));
        }
    }
    assert_eq!(messages(&mock), sent, "nothing was sent");
    assert!(bank.orders_in_doubt().is_empty());

    // The last list decides: one of a year the order is not valid in lacks it.
    let delete = bank.prepare_delete_exemption_order(&account, &own, false, None).unwrap();
    let step = bank.exemption_orders(&fixtures::credentials(), &[2020]).unwrap();
    assert!(finish(&mut bank, step).unwrap().value().is_empty());
    let error = bank.submit(&fixtures::credentials(), delete).unwrap_err();
    assert!(matches!(&error, Error::Field(found) if found.field() == Field::ExemptionOrder), "{error:?}");

    // In a dialog in which no list was read nothing is compared.
    bank.logout(&fixtures::credentials()).unwrap();
    let step = bank.login(&fixtures::credentials()).unwrap();
    finish(&mut bank, step).unwrap();
    let delete = bank.prepare_delete_exemption_order(&account, &own, false, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), delete).unwrap();
    finish(&mut bank, step).unwrap();
    assert!(listed(&mut bank).is_empty());
}

fn a_second_order_from_the_same_list_is_refused<F: Flavour>() {
    // One order, listed for two periods, and another.
    let earlier = MockExemptionOrder::new("F-1", euros(50_000), Date::new(2025, 1, 1).unwrap());
    let other = MockExemptionOrder::new("F-2", euros(100), date(1, 1));
    let scenario = Scenario::new()
        .exemption_order(earlier.until(Date::new(2025, 12, 31).unwrap()))
        .exemption_order(exempted())
        .exemption_order(other);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let entries = listed(&mut bank);
    // The user gives the first order up at the TAN: the list is used up all
    // the same.
    let first = bank.prepare_change_exemption_order(&account, &entries[1], &single(90_000), None).unwrap();
    let step = bank.submit(&fixtures::credentials(), first).unwrap();
    let Step::Challenge(Challenge::Tan(challenge)) = step else { panic!("a TAN is asked for") };
    let error = bank.resume(&fixtures::credentials(), challenge.cancel()).unwrap_err();
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    let sent = messages(&mock);
    for entry in &entries[..2] {
        let second = bank.prepare_delete_exemption_order(&account, entry, false, None).unwrap();
        let error = bank.submit(&fixtures::credentials(), second).unwrap_err();
        let Error::Field(found) = &error else { panic!("{error:?}") };
        assert_eq!((found.field(), found.problem()), (Field::ExemptionOrder, &FieldProblem::NotListed));
    }
    assert_eq!(messages(&mock), sent);
    // An order on another entry is not affected, and a new list brings the
    // first back.
    let delete = bank.prepare_delete_exemption_order(&account, &entries[2], false, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), delete).unwrap();
    finish(&mut bank, step).unwrap();
    let entry = listed(&mut bank).remove(1);
    let delete = bank.prepare_delete_exemption_order(&account, &entry, false, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), delete).unwrap();
    finish(&mut bank, step).unwrap();
}

fn a_list_that_was_read_in_part_is_said_to_be<F: Flavour>() {
    let year = |year| MockExemptionOrder::new("F-1", euros(100), Date::new(year, 1, 1).unwrap());
    let scenario = Scenario::new().exemption_order(year(2025)).exemption_order(year(2026));
    let transaction = Transaction::ExemptionOrders;
    // Version 4 is read to its end; version 3 cannot be continued.
    let (_mock, mut bank) = logged_in::<F>(scenario.clone().entries_per_page(transaction, 1));
    assert_eq!(listed(&mut bank).len(), 2);
    let cut = scenario.entries_per_page(transaction, 1).segment_versions(transaction, &[3]);
    let (_mock, mut bank) = logged_in::<F>(cut);
    let read = bank.exemption_orders(&fixtures::credentials(), &[]);
    let Err(Error::Incomplete(incomplete)) = read else { panic!("{read:?}") };
    assert_eq!(incomplete.gaps(), [Gap::CutWithoutContinuation]);
    assert_eq!(incomplete.into_partial::<Vec<ExemptionOrder>>().unwrap().value().len(), 1);
    // An order that is not in this part may be in the rest.
    let account = flow::first_account(&mut bank);
    let other = ExemptionOrder::new(OrderId::new("F-9").unwrap(), date(1, 1), euros(100))
        .with_marital_status(MaritalStatus::Single);
    let order = bank.prepare_delete_exemption_order(&account, &other, false, None).unwrap();
    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();
    assert!(matches!(&error, Error::Field(found) if *found.problem() == FieldProblem::ListIncomplete), "{error:?}");
}

fn a_lost_answer_is_in_doubt<F: Flavour>() {
    let lost = Fault::ConnectionLost(kontofux_fints::transport::Delivery::Unknown);
    let transaction = Transaction::DeleteExemptionOrder;
    let scenario = Scenario::new().exemption_order(exempted()).sca(transaction, Sca::Exempt);
    let (mock, mut bank) = logged_in::<F>(scenario.fault(At::Transaction(transaction), lost));
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let order = bank.prepare_delete_exemption_order(&account, &entry, false, None).unwrap();

    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

    assert_eq!(error.order_fate(), OrderFate::InDoubt, "{error:?}");
    assert_eq!((mock.ledger().submissions(transaction), bank.orders_in_doubt().len()), (1, 1));
}
