//! Returning a direct debit as its payer (`HKDSB`, `HKDSW`) [Messages
//! C.10.2.5.2, C.10.2.5.3]: the list, what identifies a debit to the bank,
//! and a return that is sent once whatever becomes of its answer.

use kontofux_fints::Error;
use kontofux_fints::error::{DoubtReason, EncodeError, NotOffered, ProtocolError};
use kontofux_fints::op::{ReturnDirectDebit, ReturnReason, ReturnableDebit, ReturnableDebits};
use kontofux_fints::state::{Availability, Service};
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::{AccountRef, Bic, SegmentId};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockReturnableDebit, Reshape, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, run, session};
use crate::support::{Driver, Flavour};

const LIST: Transaction = Transaction::ReturnableDebits;
const RETURN: Transaction = Transaction::ReturnDirectDebit;

fn mock_debit(id: &str, day: u8, cents: i64) -> MockReturnableDebit {
    let (own, creditor) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::PAYEE_IBAN));
    MockReturnableDebit::new(own, id, fixtures::date(1, day), fixtures::euros(cents), "Sportverein Muster", creditor)
        .references(&format!("E2E-{day}"), "MANDAT-7", fixtures::CREDITOR_ID)
        .purpose("Beitrag")
}

fn holding() -> Scenario {
    Scenario::new().returnable_debit(mock_debit("D-1", 1, 4_990)).returnable_debit(mock_debit("D-2", 2, 1_200))
}

fn listed<D: Driver>(access: &mut D) -> Vec<ReturnableDebit> {
    run(access, ReturnableDebits::of(fixtures::account())).unwrap().into_value()
}

fn returned(bank: &MockBank) -> Vec<String> {
    bank.ledger().executed().iter().map(|order| order.order_id().to_owned()).collect()
}

/// The debit `D-1` as a statement tells it: no id.
fn from_a_statement() -> ReturnableDebit {
    let creditor = AccountRef::sepa(fixtures::iban(fixtures::PAYEE_IBAN), Some(Bic::parse("TESTDEFF").unwrap()));
    ReturnableDebit::new(fixtures::account(), fixtures::date(1, 1), fixtures::euros(4_990))
        .with_creditor("Sportverein Muster", Some(creditor))
        .with_end_to_end_id("E2E-1")
}

both_drivers!(
    debits_are_listed_across_pages_and_a_period,
    a_period_the_bank_does_not_allow_is_not_asked_for,
    a_listed_debit_is_returned_once_and_not_again,
    a_debit_without_the_banks_id_is_returned_by_its_data_only_where_the_bank_says_so,
    a_debit_without_a_complete_creditor_is_not_sent_where_the_data_are_needed,
    the_banks_refusals_are_rejections_not_doubts,
    a_lost_answer_leaves_the_return_in_doubt,
    an_answer_with_neither_debits_nor_3010_is_no_empty_list,
    a_bank_that_takes_nothing_back_is_not_asked,
    the_list_needs_no_return_and_the_return_no_list,
    a_text_the_order_cannot_carry_does_not_keep_a_listed_debit_from_its_return,
    a_debit_listed_without_its_creditor_costs_neither_itself_nor_the_others,
    a_list_in_a_version_nobody_asked_for_is_no_empty_list,
);

fn debits_are_listed_across_pages_and_a_period<F: Flavour>() {
    let (bank, mut access) = session::<F>(holding().entries_per_page(LIST, 1).returnable_debits_period(true));
    let credentials = fixtures::credentials();
    let mut all = Vec::new();
    let mut pages = access.pages(&credentials, ReturnableDebits::of(fixtures::account()));
    while let Some(page) = <F::Access<_> as Driver>::next_page(&mut pages) {
        all.extend(done(page).into_value());
    }
    drop(pages);
    assert_eq!(all.iter().map(|debit| debit.booked().day()).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(bank.ledger().submissions(LIST), 2);
    let debit = &all[0];
    assert_eq!(debit.creditor_account().and_then(|a| a.iban()).map(|i| i.as_str()), Some(fixtures::PAYEE_IBAN));
    assert_eq!((debit.mandate_id(), debit.creditor_id()), (Some("MANDAT-7"), Some(fixtures::CREDITOR_ID)));
    assert_eq!((debit.end_to_end_id(), debit.purpose()), (Some("E2E-1"), Some("Beitrag")));
    let shown = format!("{debit:?}");
    assert!(!shown.contains("Sportverein") && !shown.contains("MANDAT"), "{shown}");

    let second = ReturnableDebits::of(fixtures::account()).since(fixtures::date(1, 2)).until(fixtures::date(1, 2));
    assert_eq!(run(&mut access, second).unwrap().value().len(), 1);
}

fn a_period_the_bank_does_not_allow_is_not_asked_for<F: Flavour>() {
    let (bank, mut access) = session::<F>(holding());
    let sent = flow::messages(&bank);

    let request = ReturnableDebits::of(fixtures::account()).since(fixtures::date(1, 1));
    let error = access.execute(&fixtures::credentials(), request).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
}

fn a_listed_debit_is_returned_once_and_not_again<F: Flavour>() {
    let (bank, mut access) = session::<F>(holding());
    let debit = listed(&mut access).remove(0);

    let op = ReturnDirectDebit::new(&debit).because(ReturnReason::NoMandate).with_reference(fixtures::order_ref(4));
    let receipt = run(&mut access, op).unwrap();

    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("D-1"));
    assert_eq!(returned(&bank), ["D-1"]);
    let ledger = bank.ledger();
    let sent = String::from_utf8_lossy(ledger.sent("HKDSW")[0]).into_owned();
    assert!(sent.contains("+MD01+") && sent.ends_with("+D-1'"), "{sent}");
    assert_eq!(access.accepted_orders()[0].reference(), Some(&fixtures::order_ref(4)));

    // Listed again it says so, and is not returned a second time.
    let again = listed(&mut access).remove(0);
    assert!(again.is_returned());
    let messages = flow::messages(&bank);
    let error = access.execute(&fixtures::credentials(), ReturnDirectDebit::new(&again)).unwrap_err();
    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), messages);
}

fn a_debit_without_the_banks_id_is_returned_by_its_data_only_where_the_bank_says_so<F: Flavour>() {
    // "Senden der Auftragsdaten erforderlich" [Messages C.10.2.5.2].
    let (bank, mut access) = session::<F>(holding().debit_return_needs_order_data(true));
    run(&mut access, ReturnDirectDebit::new(&from_a_statement())).unwrap();
    assert_eq!(returned(&bank), ["D-1"], "found by its data");

    let (bank, mut access) = session::<F>(holding());
    let sent = flow::messages(&bank);
    let op = ReturnDirectDebit::new(&from_a_statement());
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();
    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "order_id" })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
}

fn a_debit_without_a_complete_creditor_is_not_sent_where_the_data_are_needed<F: Flavour>() {
    let (bank, mut access) = session::<F>(holding().debit_return_needs_order_data(true));
    let sent = flow::messages(&bank);
    let bare = ReturnableDebit::new(fixtures::account(), fixtures::date(1, 1), fixtures::euros(4_990));
    // An IBAN is never sent without its BIC [Messages B.3.2].
    let without_bic = bare
        .clone()
        .with_creditor("Sportverein Muster", Some(AccountRef::sepa(fixtures::iban(fixtures::PAYEE_IBAN), None)));
    let long = from_a_statement().with_purpose("x".repeat(141));

    for (debit, expected) in [
        (bare, EncodeError::Missing { field: "creditor_account" }),
        (without_bic, EncodeError::Missing { field: "creditor_account" }),
        (long, EncodeError::Invalid { field: "purpose" }),
    ] {
        let error = access.execute(&fixtures::credentials(), ReturnDirectDebit::new(&debit)).unwrap_err();
        assert!(matches!(&error, Error::Invalid(found) if *found == expected), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent);
}

fn the_banks_refusals_are_rejections_not_doubts<F: Flavour>() {
    let scenario = Scenario::new().returnable_debit(mock_debit("D-1", 1, 4_990).expired());
    let (bank, mut access) = session::<F>(scenario);
    let debit = listed(&mut access).remove(0);

    let error = run(&mut access, ReturnDirectDebit::new(&debit)).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("{error:?}") };
    assert!(rejection.feedback().iter().any(|code| code.text() == "Rückgabefrist überschritten."));
    assert!(returned(&bank).is_empty() && access.orders_in_doubt().is_empty());
}

fn a_lost_answer_leaves_the_return_in_doubt<F: Flavour>() {
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    let scenario = holding().sca(RETURN, Sca::Exempt).fault(At::Transaction(RETURN), lost);
    let (bank, mut access) = session::<F>(scenario);
    let debit = listed(&mut access).remove(0);

    let error = access.execute(&fixtures::credentials(), ReturnDirectDebit::new(&debit)).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(doubt) if doubt.reason() == DoubtReason::NoAnswer), "{error:?}");
    assert_eq!((bank.ledger().submissions(RETURN), returned(&bank).len()), (1, 1));
    assert_eq!(access.orders_in_doubt().len(), 1);
}

fn an_answer_with_neither_debits_nor_3010_is_no_empty_list<F: Flavour>() {
    let hidsb = SegmentId::from_static("HIDSB");
    let (_bank, mut access) = session::<F>(holding().reshape(At::Transaction(LIST), [Reshape::Omit(hidsb)]));
    let error = access.execute(&fixtures::credentials(), ReturnableDebits::of(fixtures::account())).unwrap_err();
    assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if *id == hidsb), "{error:?}");

    let (_bank, mut access) = session::<F>(Scenario::new());
    assert!(listed(&mut access).is_empty(), "3010");
}

fn a_bank_that_takes_nothing_back_is_not_asked<F: Flavour>() {
    let (bank, mut access) = session::<F>(holding().not_offered(RETURN));
    let debit = listed(&mut access).remove(0);
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), ReturnDirectDebit::new(&debit)).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::Transaction { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
    assert_eq!(access.state().capabilities().debit_returns(), None);
}

fn the_list_needs_no_return_and_the_return_no_list<F: Flavour>() {
    let price = fixtures::euros(350);
    let scenario = holding().not_offered(LIST).debit_return_needs_order_data(true).debit_return_price(price);
    let (_bank, access) = session::<F>(scenario);
    let (state, known) = (access.state(), access.state().user().unwrap().accounts()[0].clone());
    let service = |service| state.capabilities().service(service, Some(&known));

    assert_eq!(service(Service::ReturnableDebits), Availability::NotOffered);
    assert!(matches!(service(Service::DebitReturn), Availability::Offered { .. }));
    let returns = state.capabilities().debit_returns().unwrap();
    assert!(returns.order_data_required && !returns.period_allowed);
    assert_eq!((returns.price, returns.retention_days), (Some(price), None));
}

/// Replaces `find` in the listed debits.
fn relisted(find: &[u8], replace: &[u8]) -> Reshape {
    Reshape::Bytes { segment: SegmentId::from_static("HIDSB"), find: find.to_vec(), replace: replace.to_vec() }
}

fn a_text_the_order_cannot_carry_does_not_keep_a_listed_debit_from_its_return<F: Flavour>() {
    // Banks list what the creditor wrote: a line break, a Windows-1252 "€",
    // more characters than the element has.
    let long = [b"+".as_slice(), &[b'x'; 150], b"+D-1+"].concat();
    let spoiled = [b"+Beitrag\n2026+D-1+".as_slice(), b"+Beitrag 5 \x80+D-1+", long.as_slice()];
    for purpose in spoiled {
        for by_data in [false, true] {
            let edits = [relisted(b"+Beitrag+D-1+", purpose)];
            let scenario = holding().debit_return_needs_order_data(by_data).reshape(At::Transaction(LIST), edits);
            let (bank, mut access) = session::<F>(scenario);
            let debit = listed(&mut access).remove(0);
            assert_ne!(debit.purpose(), Some("Beitrag"));

            run(&mut access, ReturnDirectDebit::new(&debit)).unwrap_or_else(|error| panic!("{purpose:?}: {error:?}"));

            assert_eq!(returned(&bank), ["D-1"]);
            let sent = bank.ledger();
            assert!(sent.sent("HKDSW")[0].ends_with(b"++D-1'"), "the purpose is left out, not cut");
        }
    }
    // The creditor's name, where the bank identifies the debit by the id.
    let edits = [relisted(b"Sportverein Muster", b"Sportverein\nMuster")];
    let (bank, mut access) = session::<F>(holding().reshape(At::Transaction(LIST), edits.clone()));
    let debit = listed(&mut access).remove(0);
    run(&mut access, ReturnDirectDebit::new(&debit)).unwrap();
    assert_eq!(returned(&bank), ["D-1"]);
    let scenario = holding().debit_return_needs_order_data(true).reshape(At::Transaction(LIST), edits);
    let (_bank, mut access) = session::<F>(scenario);
    let debit = listed(&mut access).remove(0);
    let error = access.execute(&fixtures::credentials(), ReturnDirectDebit::new(&debit)).unwrap_err();
    assert!(matches!(&error, Error::Invalid(EncodeError::Invalid { field: "creditor_name" })), "{error:?}");
}

fn a_debit_listed_without_its_creditor_costs_neither_itself_nor_the_others<F: Flavour>() {
    let edits = [relisted(b"+Sportverein Muster+", b"++")];
    let (bank, mut access) = session::<F>(holding().reshape(At::Transaction(LIST), edits));
    let debits = listed(&mut access);
    assert_eq!(debits.len(), 2);
    assert_eq!(debits[0].creditor_name(), None);
    run(&mut access, ReturnDirectDebit::new(&debits[0])).unwrap();
    assert_eq!(returned(&bank), ["D-1"]);
}

fn a_list_in_a_version_nobody_asked_for_is_no_empty_list<F: Flavour>() {
    let hidsb = SegmentId::from_static("HIDSB");
    // `HIDSB:n:1:r` becomes version 2.
    let edits = [relisted(b":1:", b":2:")];
    let (_bank, mut access) = session::<F>(holding().reshape(At::Transaction(LIST), edits));
    let error = access.execute(&fixtures::credentials(), ReturnableDebits::of(fixtures::account())).unwrap_err();
    assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if *id == hidsb), "{error:?}");
}

#[test]
fn a_debit_is_completed_only_from_its_own_account() {
    let bic = Bic::parse("TESTDEFFXXX").unwrap();
    let own = |bic| AccountRef::sepa(fixtures::iban(fixtures::IBAN), bic);
    let debit = |account| ReturnableDebit::new(account, fixtures::date(1, 1), fixtures::euros(4_990));

    let complete = own(Some(bic.clone()));
    assert_eq!(debit(own(None)).with_known_account(&complete).account(), &complete);
    let other = AccountRef::sepa(fixtures::iban(fixtures::SECOND_IBAN), Some(bic));
    assert_eq!(debit(own(None)).with_known_account(&other).account(), &own(None));
    let listed = own(Some(Bic::parse("PAYEDEFFXXX").unwrap()));
    assert_eq!(debit(listed.clone()).with_known_account(&complete).account(), &listed, "the bank's BIC stays");
}

#[test]
fn an_unreadable_debit_leaves_the_others_and_marks_the_list_incomplete() {
    // The debited account of one entry without IBAN and number.
    let spoiled = Reshape::Bytes {
        segment: SegmentId::from_static("HIDSB"),
        find: b"DE89370400440532013000:TESTDEFFXXX+20260101".to_vec(),
        replace: b":TESTDEFFXXX+20260101".to_vec(),
    };
    let scenario = holding().reshape(At::Transaction(LIST), [spoiled]);
    let (_bank, mut access) = session::<crate::support::Blocking>(scenario);

    let reply = run(&mut access, ReturnableDebits::of(fixtures::account())).unwrap();

    let incomplete = |note: &kontofux_fints::feedback::Diagnostic| {
        matches!(note, kontofux_fints::feedback::Diagnostic::Incomplete(_))
    };
    assert_eq!(reply.value().len(), 1);
    assert!(reply.diagnostics().iter().any(incomplete));
}
