//! What a held order pays, read from the document the bank lists it with:
//! a standing order (`HKCDB`) and a
//! scheduled transfer (`HKCSB`) come with their payee, amount, purpose,
//! end-to-end id and requested date as typed values, the document itself
//! kept; an order whose document cannot be read stays in the list, with the
//! reason.

use kontofux_fints_banking::ops::{SepaDocument, StandingOrderSchedule};
use kontofux_fints_banking::statement::ReadError;
use kontofux_fints_banking::{DocumentProblem, Effective, Listed, Payment};
use kontofux_fints_testkit::bank::{MockStandingOrder, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, finish, logged_in};
use crate::support::{Facade, Flavour};

both_facades!(
    a_listed_standing_order_shows_what_it_pays,
    a_listed_standing_order_whose_document_cannot_be_read_is_kept_with_the_reason,
    a_listed_scheduled_transfer_shows_what_it_pays_and_when,
    what_a_listed_order_pays_prefills_its_change,
);

fn monthly() -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap()
}

fn held(id: &str, document: SepaDocument) -> MockStandingOrder {
    MockStandingOrder::new(fixtures::iban(fixtures::IBAN), id, document, monthly())
}

fn rent_document() -> SepaDocument {
    fixtures::listed_transfer_document(75_000, "RENT-1", "Miete Wohnung 3", None)
}

/// The standing orders the bank lists for `scenario`.
fn standing_orders<F: Flavour>(scenario: Scenario) -> Vec<Listed<kontofux_fints_banking::ops::StandingOrder>> {
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    done(bank.standing_orders(&fixtures::credentials(), &account)).into_value()
}

fn a_listed_standing_order_shows_what_it_pays<F: Flavour>() {
    let listed = standing_orders::<F>(Scenario::new().standing_order(held("SO-1", rent_document())));

    let [order] = listed.as_slice() else { panic!("one standing order: {listed:?}") };
    let payment: &Payment = order.payment().expect("the document is read");
    assert_eq!(payment.name(), fixtures::PAYEE);
    assert_eq!(payment.iban(), &fixtures::iban(fixtures::PAYEE_IBAN));
    assert_eq!(payment.bic(), None);
    assert_eq!(payment.amount(), fixtures::euros(75_000));
    assert_eq!(payment.purpose(), Some("Miete Wohnung 3"));
    assert_eq!(payment.end_to_end_id(), Some("RENT-1"));
    assert_eq!(order.execution_date(), None, "1999-01-01: the schedule decides");
    assert_eq!(order.ordering_name(), Some(fixtures::HOLDER));
    assert_eq!(order.problem(), None);
    assert_eq!(order.order().order_id().map(|id| id.as_str()), Some("SO-1"));
    assert_eq!(order.order().schedule(), &monthly());
    let document = order.order().document().expect("the document is kept");
    assert_eq!(document.bytes(), rent_document().xml());
}

fn a_listed_standing_order_whose_document_cannot_be_read_is_kept_with_the_reason<F: Flavour>() {
    let broken = SepaDocument::new(fixtures::pain_001(), b"<Document>not a transfer".to_vec());
    let scenario = Scenario::new().standing_order(held("SO-1", broken)).standing_order(held("SO-2", rent_document()));

    let listed = standing_orders::<F>(scenario);

    let ids: Vec<_> = listed.iter().map(|order| order.order().order_id().unwrap().as_str().to_owned()).collect();
    assert_eq!(ids, ["SO-1", "SO-2"], "nothing left out");
    assert_eq!(listed[0].payment(), None);
    assert!(matches!(listed[0].problem(), Some(DocumentProblem::Unreadable(ReadError::NotRecognised))));
    assert!(listed[1].payment().is_some());
}

fn a_listed_scheduled_transfer_shows_what_it_pays_and_when<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let transfer = kontofux_fints_banking::Transfer::new(
        "Stadtwerke",
        fixtures::iban(fixtures::PAYEE_IBAN),
        fixtures::euros(6_000),
    )
    .purpose("Abschlag Februar")
    .end_to_end_id("SW-2");
    let order = bank.prepare_scheduled_transfer(&account, &transfer, fixtures::date(2, 3)).unwrap();
    let step = bank.submit(&credentials, order).unwrap();
    finish(&mut bank, step).unwrap();

    let listed = done(bank.scheduled_transfers(&credentials, &account)).into_value();

    let [pending] = listed.as_slice() else { panic!("one scheduled transfer: {listed:?}") };
    let payment = pending.payment().expect("the document is read");
    assert_eq!((payment.name(), payment.purpose()), ("Stadtwerke", Some("Abschlag Februar")));
    assert_eq!((payment.amount(), payment.end_to_end_id()), (fixtures::euros(6_000), Some("SW-2")));
    assert_eq!(pending.execution_date(), Some(fixtures::date(2, 3)));
}

fn what_a_listed_order_pays_prefills_its_change<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().standing_order(held("SO-1", rent_document())));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let listed = done(bank.standing_orders(&credentials, &account)).into_value();

    let transfer = listed[0].to_transfer().expect("a readable document").purpose("Miete Wohnung 4");
    let change = bank.prepare_change_standing_order(listed[0].order(), &transfer, monthly(), Effective::Now).unwrap();

    let payment = &change.summary().payments()[0];
    assert_eq!((payment.name(), payment.purpose()), (fixtures::PAYEE, Some("Miete Wohnung 4")));
    assert_eq!((payment.amount(), payment.end_to_end_id()), (fixtures::euros(75_000), Some("RENT-1")));
    let step = bank.submit(&credentials, change).unwrap();
    finish(&mut bank, step).unwrap();
    assert_eq!(mock.ledger().executed().len(), 1);
}
