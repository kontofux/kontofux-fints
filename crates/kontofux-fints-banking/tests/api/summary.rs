//! What a prepared order shows is what it sends: every
//! field of the payment document and of the order around it is in the
//! summary, so an application reviews the order itself and need not trust
//! the document's bytes. Each test reads the written document element by
//! element and compares it with the summary; a batch without end-to-end ids
//! gets unique ones, shown and kept.

use kontofux_fints_banking::ops::{
    BatchDirectDebit, BatchTransfer, DebitScheme, PendingTransfer, StandingOrder, StandingOrderSchedule,
};
use kontofux_fints_banking::{
    BatchOptions, Bic, DebitCollection, DirectDebit, Effective, Error, Field, OrderId, OrderKind, OrderSummary,
    PreparedOrder, SequenceType, Speed, Transfer,
};
use kontofux_fints_testkit::bank::Scenario;
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, logged_in};
use crate::support::{Facade, Flavour};

both_facades!(
    a_transfer_shows_every_field_it_sends,
    a_transfer_without_an_end_to_end_id_shows_that_none_is_sent,
    a_batch_shows_each_transaction_with_its_own_data,
    a_batch_without_end_to_end_ids_gets_unique_ones_that_are_kept,
    a_scheduled_transfer_shows_its_date_and_a_change_the_held_order,
    a_standing_order_shows_its_schedule_and_a_change_the_held_order,
    a_debit_batch_shows_its_mandates_and_collection,
);

fn bic() -> Bic {
    Bic::parse("TESTDEFFXXX").unwrap()
}

fn transfer(cents: i64, purpose: &str) -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(cents)).purpose(purpose)
}

fn monthly(day: u8) -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, day).unwrap()
}

fn creditor_bank() -> Scenario {
    Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008(), fixtures::camt_052()])
}

/// The written document of `order`, as text.
fn document<O: kontofux_fints_banking::Request>(order: &PreparedOrder<O>, xml: impl Fn(&O) -> &[u8]) -> String {
    String::from_utf8(xml(order.order()).to_vec()).unwrap()
}

/// The text of every element `tag` of `xml`, in document order.
fn elements(xml: &str, tag: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&format!("<{tag}")) {
        let after = &rest[start + tag.len() + 1..];
        rest = after;
        let Some(open) = after.find('>') else { break };
        if !matches!(after.as_bytes()[0], b'>' | b' ') {
            continue;
        }
        let body = &after[open + 1..];
        let Some(close) = body.find(&format!("</{tag}>")) else { continue };
        found.push(body[..close].to_owned());
    }
    found
}

/// The end-to-end ids as the document sends them: `NOTPROVIDED` for none.
fn sent_ids(summary: &OrderSummary) -> Vec<String> {
    let id = |payment: &kontofux_fints_banking::Payment| payment.end_to_end_id().unwrap_or("NOTPROVIDED").to_owned();
    summary.payments().iter().map(id).collect()
}

/// The amounts as the document sends them.
fn sent_amounts(summary: &OrderSummary) -> Vec<String> {
    summary.payments().iter().map(|payment| payment.amount().value.rescale(2).unwrap().to_string()).collect()
}

/// What every payment document has: its id, the ordering party, each
/// transaction's id, amount and purpose in order.
fn assert_document_is_summary(xml: &str, summary: &OrderSummary, amount: &str) {
    assert_eq!(elements(xml, "MsgId"), [summary.message_id()]);
    assert!(elements(xml, "Nm").contains(&summary.ordering_name().to_owned()), "{xml}");
    assert_eq!(elements(xml, "EndToEndId"), sent_ids(summary));
    assert_eq!(elements(xml, amount), sent_amounts(summary));
    let purposes: Vec<String> = summary.payments().iter().filter_map(|p| p.purpose().map(str::to_owned)).collect();
    assert_eq!(elements(xml, "Ustrd"), purposes);
    let names = elements(xml, "Nm");
    for payment in summary.payments() {
        assert!(names.contains(&payment.name().to_owned()) && xml.contains(payment.iban().as_str()), "{xml}");
    }
}

fn a_transfer_shows_every_field_it_sends<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let transfer = transfer(1250, "Rechnung 42").bic(bic()).end_to_end_id("RE-42").ordering_name("Rene Beispiel");

    let order = bank.prepare_transfer(&account, &transfer, Speed::Instant).unwrap();

    let (summary, xml) = (order.summary(), document(&order, |op| op.document().xml()));
    assert_document_is_summary(&xml, summary, "InstdAmt");
    let payment = &summary.payments()[0];
    assert_eq!((payment.bic(), payment.end_to_end_id()), (Some(&bic()), Some("RE-42")));
    assert!(elements(&xml, "BICFI").contains(&"TESTDEFFXXX".to_owned()), "the payee's BIC is sent: {xml}");
    assert!(xml.contains("Ccy=\"EUR\"") && payment.amount() == fixtures::euros(1250));
    assert_eq!(summary.ordering_name(), "Rene Beispiel");
    assert!(summary.instant() && elements(&xml, "Cd").contains(&"INST".to_owned()), "{xml}");
    assert_eq!(summary.execution_date(), None, "as soon as possible: 1999-01-01 is sent");
    assert!(summary.schedule().is_none() && summary.held_order_id().is_none() && summary.collection().is_none());
    assert!(!summary.single_bookings() && !summary.without_payee_verification());
    assert_eq!(payment.mandate(), None);
}

fn a_transfer_without_an_end_to_end_id_shows_that_none_is_sent<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let order = bank.prepare_transfer(&account, &transfer(1250, "Rechnung 42"), Speed::Standard).unwrap();

    let xml = document(&order, |op| op.document().xml());
    assert_eq!(order.summary().payments()[0].end_to_end_id(), None);
    assert_eq!(elements(&xml, "EndToEndId"), ["NOTPROVIDED"]);
    assert_eq!(order.summary().payments()[0].bic(), None);
    assert!(!order.summary().instant());
}

fn a_batch_shows_each_transaction_with_its_own_data<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let second = Transfer::new("Erika Muster", fixtures::iban(fixtures::SECOND_IBAN), fixtures::euros(700))
        .purpose("Miete")
        .bic(bic())
        .end_to_end_id("MIETE-1");
    let options = BatchOptions::new().single_bookings().without_payee_verification().ordering_name("Rene Beispiel");

    let order = bank.prepare_batch(&account, &[transfer(1250, "Rechnung 42").end_to_end_id("RE-42"), second], options);

    let order: PreparedOrder<BatchTransfer> = order.unwrap();
    let (summary, xml) = (order.summary(), document(&order, |op| op.document().xml()));
    assert_document_is_summary(&xml, summary, "InstdAmt");
    assert_eq!(summary.kind(), OrderKind::BatchTransfer);
    assert_eq!(sent_ids(summary), ["RE-42", "MIETE-1"]);
    assert_eq!(summary.payments()[1].name(), "Erika Muster");
    assert_eq!((summary.payments()[0].bic(), summary.payments()[1].bic()), (None, Some(&bic())));
    assert!(summary.single_bookings() && summary.without_payee_verification());
    assert!(order.order().waives_payee_verification(), "the waiver is sent as shown");
    assert_eq!(summary.total(), Some(fixtures::euros(1950)));

    let lone = [transfer(100, "eins").ordering_name("Rene Beispiel")];
    let error = bank.prepare_batch(&account, &lone, BatchOptions::new()).unwrap_err();
    assert!(matches!(&error, Error::Field(field) if field.field() == Field::OrderingName), "{error:?}");
}

fn a_batch_without_end_to_end_ids_gets_unique_ones_that_are_kept<F: Flavour>() {
    // The payee report names each transaction by its id.
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let batch = [transfer(100, "eins").end_to_end_id("EIGENE-1"), transfer(200, "zwei"), transfer(300, "drei")];

    let order = bank.prepare_batch(&account, &batch, BatchOptions::new()).unwrap();

    let (summary, xml) = (order.summary(), document(&order, |op| op.document().xml()));
    let ids = sent_ids(summary);
    assert_eq!(ids[0], "EIGENE-1", "an id the application gave is kept");
    assert!(ids[1] != ids[2] && !ids.contains(&"NOTPROVIDED".to_owned()), "{ids:?}");
    assert!(ids.iter().all(|id| id.len() <= 35 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')));
    assert_eq!(elements(&xml, "EndToEndId"), ids, "the document sends the ids shown");

    let read = PreparedOrder::<BatchTransfer>::from_bytes(&order.to_bytes()).unwrap();
    assert_eq!(sent_ids(read.summary()), ids, "kept and read back: the same ids");
    assert_eq!(read.order(), order.order());
    let again = bank.prepare_batch(&account, &batch, BatchOptions::new()).unwrap();
    let other = sent_ids(again.summary());
    assert!(other[1] != ids[1] && other[2] != ids[2], "another document, other ids");
}

fn a_scheduled_transfer_shows_its_date_and_a_change_the_held_order<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let date = fixtures::date(2, 2);
    let pending = PendingTransfer::from_order_id(account.reference().clone(), OrderId::new("CS-1").unwrap());

    let order = bank.prepare_scheduled_transfer(&account, &transfer(1250, "Miete"), date).unwrap();
    let change = bank.prepare_change_scheduled(&pending, &transfer(1300, "Miete neu"), date).unwrap();

    let xml = document(&order, |op| op.document().xml());
    assert_document_is_summary(&xml, order.summary(), "InstdAmt");
    assert_eq!(order.summary().execution_date(), Some(date));
    assert_eq!(elements(&xml, "Dt"), ["2026-02-02"], "the date is sent as shown");
    assert_eq!(order.summary().held_order_id(), None);
    assert_document_is_summary(&document(&change, |op| op.document().xml()), change.summary(), "InstdAmt");
    assert_eq!(change.summary().held_order_id().map(OrderId::as_str), Some("CS-1"));
    assert_eq!(change.summary().execution_date(), Some(date));
}

fn a_standing_order_shows_its_schedule_and_a_change_the_held_order<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let schedule = monthly(15).until(fixtures::date(12, 15));
    let held = StandingOrder::from_order_id(account.reference().clone(), OrderId::new("SO-1").unwrap(), monthly(1));

    let order = bank.prepare_standing_order(&account, &transfer(1250, "Miete"), schedule.clone()).unwrap();
    let change =
        bank.prepare_change_standing_order(&held, &transfer(1300, "Miete"), monthly(3), Effective::Now).unwrap();

    assert_document_is_summary(&document(&order, |op| op.document().xml()), order.summary(), "InstdAmt");
    assert_eq!(order.summary().schedule(), Some(&schedule));
    assert_eq!(order.order().schedule(), &schedule, "the schedule is sent as shown");
    assert_eq!(order.summary().execution_date(), Some(fixtures::date(2, 1)), "the first execution");
    assert_eq!(order.summary().held_order_id(), None);
    assert_eq!(change.summary().schedule(), Some(&monthly(3)));
    assert_eq!(change.summary().held_order_id().map(OrderId::as_str), Some("SO-1"));
    assert_eq!(change.order().order().order_id(), change.summary().held_order_id());
}

fn a_debit_batch_shows_its_mandates_and_collection<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let signed = kontofux_fints_banking::Date::new(2025, 3, 1).unwrap();
    let debit = |n: u32| {
        let debtor = fixtures::iban(fixtures::DEBTOR_IBAN);
        DirectDebit::new(fixtures::PAYEE, debtor, fixtures::euros(4800), format!("MANDAT-{n}"), signed)
            .purpose("Beitrag")
            .bic(bic())
    };
    let collection = DebitCollection::new(fixtures::CREDITOR_ID, fixtures::date(1, 9)).b2b().first();

    let order = bank.prepare_debits(&account, &collection, &[debit(1), debit(2).end_to_end_id("BEITRAG-2")]);

    let order: PreparedOrder<BatchDirectDebit> = order.unwrap();
    let (summary, xml) = (order.summary(), document(&order, |op| op.document().xml()));
    assert_document_is_summary(&xml, summary, "InstdAmt");
    let terms = summary.collection().expect("a collection");
    assert_eq!(
        (terms.creditor_id(), terms.scheme(), terms.sequence()),
        (fixtures::CREDITOR_ID, DebitScheme::B2b, SequenceType::First)
    );
    assert_eq!(elements(&xml, "SeqTp"), ["FRST"]);
    assert!(elements(&xml, "Cd").contains(&"B2B".to_owned()) && xml.contains(fixtures::CREDITOR_ID), "{xml}");
    assert_eq!(summary.execution_date(), Some(fixtures::date(1, 9)));
    assert_eq!(elements(&xml, "ReqdColltnDt"), ["2026-01-09"]);
    let mandates: Vec<_> = summary.payments().iter().map(|p| p.mandate().expect("a mandate")).collect();
    assert_eq!(mandates.iter().map(|m| m.id()).collect::<Vec<_>>(), elements(&xml, "MndtId"));
    assert!(
        mandates.iter().all(|m| m.signed() == signed) && elements(&xml, "DtOfSgntr") == ["2025-03-01", "2025-03-01"]
    );
    let ids = sent_ids(summary);
    assert!(ids[1] == "BEITRAG-2" && ids[0] != "NOTPROVIDED", "a debit batch gets ids too: {ids:?}");
    assert!(elements(&xml, "BICFI").contains(&"TESTDEFFXXX".to_owned()));
}
