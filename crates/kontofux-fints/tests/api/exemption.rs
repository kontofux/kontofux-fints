//! The user's exemption orders (`HKFRD`, `HKFRA`, `HKFRN`, `HKFRL`)
//! [Messages C.9.1]: the list with every period and what the bank left
//! open, and orders sent only when they are complete, once whatever becomes
//! of their answer.

use kontofux_fints::Error;
use kontofux_fints::error::{DoubtReason, EncodeError, NotOffered, ProtocolError};
use kontofux_fints::feedback::{Diagnostic, Incomplete, Reply, ReturnCode};
use kontofux_fints::op::{
    ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder, ExemptionAccounts, ExemptionKind, ExemptionOrder,
    ExemptionOrderDetails, ExemptionOrders, MaritalStatus,
};
use kontofux_fints::state::{Availability, Service};
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::{Amount, Currency, Date, OrderId, SegmentId};
use kontofux_fints_testkit::bank::{
    At, Fault, MockBank, MockExemptionOrder, Reshape, Sca, Scenario, Target, Transaction,
};
use kontofux_fints_testkit::fixtures::{self, date, euros};

use crate::support::flow::{self, challenge, done, run, session};
use crate::support::{Driver, Flavour};

const LIST: Transaction = Transaction::ExemptionOrders;
const CREATE: Transaction = Transaction::CreateExemptionOrder;
const CHANGE: Transaction = Transaction::ChangeExemptionOrder;
const DELETE: Transaction = Transaction::DeleteExemptionOrder;

fn day(year: u16, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

/// An order of the year before and one until revoked, partly used.
fn exempted() -> Scenario {
    let last = MockExemptionOrder::new("F-1", euros(50_000), day(2025, 1, 1)).until(day(2025, 12, 31));
    let current = MockExemptionOrder::new("F-2", euros(80_000), date(1, 1)).used(euros(12_550)).submitted(date(1, 2));
    Scenario::new().exemption_order(last).exemption_order(current)
}

fn listed<D: Driver>(access: &mut D) -> Reply<Vec<ExemptionOrder>> {
    run(access, ExemptionOrders::all()).unwrap()
}

fn ids(orders: &[ExemptionOrder]) -> Vec<Option<&str>> {
    orders.iter().map(|order| order.id().map(OrderId::as_str)).collect()
}

fn single(cents: i64) -> ExemptionOrderDetails {
    ExemptionOrderDetails::new(euros(cents), date(1, 1), MaritalStatus::Single)
}

/// What the bank executed: the order's document
/// (`amount|from|to|status|partner|submitted`).
fn executed(bank: &MockBank) -> Vec<(Transaction, String)> {
    let ledger = bank.ledger();
    let text = |document: &[u8]| String::from_utf8(document.to_vec()).unwrap();
    ledger.executed().iter().map(|order| (order.transaction(), text(order.document()))).collect()
}

both_drivers!(
    the_list_is_read_in_every_version,
    a_list_of_version_4_is_read_across_pages,
    a_cut_list_that_cannot_be_continued_is_no_complete_list,
    the_years_are_asked_for_and_checked,
    all_institutions_are_asked_for_where_the_bank_lets_one,
    an_order_whose_bank_is_unclear_is_not_touched,
    an_order_without_a_bank_code_of_the_only_bank_goes_to_it,
    an_entry_the_library_does_not_know_is_left_out_and_said,
    an_answer_with_neither_orders_nor_3010_is_no_empty_list,
    an_order_is_submitted_changed_and_deleted_each_with_a_tan,
    a_joint_order_needs_the_partner,
    what_no_bank_can_accept_is_refused_before_sending,
    an_order_the_bank_did_not_describe_enough_is_not_deleted,
    a_certificate_can_be_neither_changed_nor_deleted,
    the_banks_refusals_are_rejections_not_doubts,
    a_deletion_that_found_no_entry_is_in_doubt_not_done,
    a_lost_answer_leaves_the_order_in_doubt,
    the_permission_belongs_to_the_user_and_not_to_an_account,
);

fn the_list_is_read_in_every_version<F: Flavour>() {
    let named = vec![fixtures::iban(fixtures::SECOND_IBAN)];
    let order = MockExemptionOrder::new("F-2", euros(80_000), date(1, 1)).used(euros(12_550)).naming(named);
    for version in [2, 3, 4] {
        let scenario = Scenario::new().exemption_order(order.clone()).segment_versions(LIST, &[version]);
        let (_bank, mut access) = session::<F>(scenario);
        let reply = listed(&mut access);
        assert!(!reply.diagnostics().iter().any(|said| matches!(said, Diagnostic::Incomplete(_))));
        let order = &reply.value()[0];
        assert_eq!((order.kind(), order.amount()), (ExemptionKind::Order, Some(euros(80_000))));
        // Version 2 has no order until revoked.
        let end = (version == 2).then(|| date(12, 31));
        assert_eq!((order.valid_from(), order.valid_to()), (date(1, 1), end));
        let accounts = match (version, order.accounts()) {
            (2, ExemptionAccounts::AppliesTo(accounts)) | (3 | 4, ExemptionAccounts::ExceptFor(accounts)) => accounts,
            other => panic!("{other:?}"),
        };
        assert_eq!(accounts[0].number(), Some(&fixtures::SECOND_IBAN[12..]));
        // Version 2 knows neither the id nor what was used nor the status.
        let more = version > 2;
        assert_eq!(order.id().is_some(), more);
        assert_eq!(order.used(), more.then(|| euros(12_550)));
        assert_eq!(order.marital_status(), more.then_some(MaritalStatus::Single));
        let shown = format!("{order:?}{:?}", single(80_000));
        for hidden in ["800", "Single", "F-2", "2026"] {
            assert!(!shown.contains(hidden), "{shown}");
        }
    }
}

fn a_list_of_version_4_is_read_across_pages<F: Flavour>() {
    let (bank, mut access) = session::<F>(exempted().entries_per_page(LIST, 1));
    let credentials = fixtures::credentials();
    let mut all = Vec::new();
    let mut pages = access.pages(&credentials, ExemptionOrders::all().in_years([2025, 2026]));
    while let Some(page) = <F::Access<_> as Driver>::next_page(&mut pages) {
        all.extend(done(page).into_value());
    }
    drop(pages);
    assert_eq!(ids(&all), [Some("F-1"), Some("F-2")]);
    assert_eq!(bank.ledger().submissions(LIST), 2);
}

fn a_cut_list_that_cannot_be_continued_is_no_complete_list<F: Flavour>() {
    for version in [2, 3] {
        let scenario = exempted().entries_per_page(LIST, 1).segment_versions(LIST, &[version]);
        let (bank, mut access) = session::<F>(scenario);
        let credentials = fixtures::credentials();
        let mut pages = access.pages(&credentials, ExemptionOrders::all());
        let first = done(<F::Access<_> as Driver>::next_page(&mut pages).unwrap());
        assert_eq!((first.value().len(), first.touchdown()), (1, None));
        let cut = Diagnostic::Incomplete(Incomplete::CutWithoutContinuation);
        assert_eq!(first.diagnostics(), [cut]);
        assert!(<F::Access<_> as Driver>::next_page(&mut pages).is_none());
        drop(pages);
        assert_eq!(bank.ledger().submissions(LIST), 1);
        // Fewer years fit into one answer.
        let reply = run(&mut access, ExemptionOrders::all().in_years([2025])).unwrap();
        assert_eq!((reply.value().len(), reply.diagnostics()), (1, [].as_slice()));
    }
}

fn the_years_are_asked_for_and_checked<F: Flavour>() {
    let (bank, mut access) = session::<F>(exempted());
    let of = |years: &[u16]| ExemptionOrders::all().in_years(years.iter().copied());
    let reply = run(&mut access, of(&[2025])).unwrap();
    assert_eq!(ids(reply.value()), [Some("F-1")]);
    let sent = flow::messages(&bank);
    let ten: Vec<u16> = (2020..2030).collect();
    for years in [ten.as_slice(), &[26], &[0], &[10_000]] {
        let error = access.execute(&fixtures::credentials(), of(years)).unwrap_err();
        assert!(matches!(error, Error::Invalid(EncodeError::Invalid { field: "years" })), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent);
}

fn all_institutions_are_asked_for_where_the_bank_lets_one<F: Flavour>() {
    let here = MockExemptionOrder::new("F-1", euros(50_000), date(1, 1)).at_institution(1);
    let there = MockExemptionOrder::new("F-2", euros(30_000), date(1, 1)).at_institution(2);
    let scenario = Scenario::new()
        .exemption_institutions(&[(1, "Testbank"), (2, "Testfonds")])
        .exemption_order(here)
        .exemption_order(there);
    let (_bank, mut access) = session::<F>(scenario);
    let reply = listed(&mut access);
    let names: Vec<_> = reply.value().iter().map(ExemptionOrder::institution).collect();
    assert_eq!(names, [Some("Testbank"), Some("Testfonds")]);
}

fn an_order_whose_bank_is_unclear_is_not_touched<F: Flavour>() {
    let order = MockExemptionOrder::new("F-2", euros(30_000), date(1, 1));
    let listed_bank = |institution: &str| format!("+280:{}+{institution}+", fixtures::BANK_CODE).into_bytes();
    let several = [(1, "Testbank"), (2, "Testfonds")];
    // An institution without its bank code, one the parameters do not name,
    // neither of both where there are several, and an unreadable bank code.
    let cases = [
        (Some(2), "++2+", several.as_slice(), Some("Testfonds")),
        (Some(2), "++7+", &several, Some("7")),
        (None, "+++", &several, None),
        (None, "+280:1234567X++", &[], None),
    ];
    for (institution, replace, institutions, shown) in cases {
        let (order, find) = match institution {
            Some(id) => (order.clone().at_institution(id), listed_bank(&id.to_string())),
            None => (order.clone(), listed_bank("")),
        };
        let edit = Reshape::Bytes { segment: SegmentId::from_static("HIFRD"), find, replace: replace.into() };
        let scenario = Scenario::new()
            .exemption_institutions(institutions)
            .exemption_order(order)
            .reshape(At::Transaction(LIST), [edit]);
        let (bank, mut access) = session::<F>(scenario);
        let entry = listed(&mut access).into_value().remove(0);
        assert_eq!((entry.institution(), entry.bank(), entry.bank_is_unclear()), (shown, None, true), "{replace}");
        let sent = flow::messages(&bank);
        let credentials = fixtures::credentials();
        let change = ChangeExemptionOrder::new(fixtures::account(), &entry, single(100));
        for error in [
            access.execute(&credentials, change).unwrap_err(),
            access.execute(&credentials, DeleteExemptionOrder::new(fixtures::account(), &entry)).unwrap_err(),
        ] {
            assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
        }
        assert_eq!(flow::messages(&bank), sent);
    }
}

fn an_order_without_a_bank_code_of_the_only_bank_goes_to_it<F: Flavour>() {
    let find = format!("+280:{}++", fixtures::BANK_CODE).into_bytes();
    let edit = Reshape::Bytes { segment: SegmentId::from_static("HIFRD"), find, replace: b"+++".to_vec() };
    let (bank, mut access) = session::<F>(exempted().reshape(At::Transaction(LIST), [edit]));
    let entry = listed(&mut access).into_value().remove(0);
    assert_eq!((entry.bank(), entry.bank_is_unclear()), (None, false));
    run(&mut access, DeleteExemptionOrder::new(fixtures::account(), &entry)).unwrap();
    let sent = String::from_utf8_lossy(bank.ledger().sent("HKFRL").last().unwrap()).into_owned();
    assert!(sent.contains(&format!("280:{}+", fixtures::BANK_CODE)), "the user's bank: {sent}");
}

fn an_entry_the_library_does_not_know_is_left_out_and_said<F: Flavour>() {
    let hifrd = SegmentId::from_static("HIFRD");
    let edit = Reshape::Bytes { segment: hifrd, find: b"+F+20250101".to_vec(), replace: b"+X+20250101".to_vec() };
    let (_bank, mut access) = session::<F>(exempted().reshape(At::Transaction(LIST), [edit]));
    let reply = listed(&mut access);
    assert_eq!(ids(reply.value()), [Some("F-2")]);
    let left_out = |said: &Diagnostic| matches!(said, Diagnostic::Incomplete(Incomplete::EntriesLeftOut { .. }));
    assert!(reply.diagnostics().iter().any(left_out), "{:?}", reply.diagnostics());
}

fn an_answer_with_neither_orders_nor_3010_is_no_empty_list<F: Flavour>() {
    let hifrd = SegmentId::from_static("HIFRD");
    let other_version =
        Reshape::Bytes { segment: hifrd, find: b"HIFRD:4:4:".to_vec(), replace: b"HIFRD:4:5:".to_vec() };
    for edit in [Reshape::Omit(hifrd), other_version] {
        let order = MockExemptionOrder::new("F-1", euros(50_000), date(1, 1));
        let scenario = Scenario::new().exemption_order(order).reshape(At::Transaction(LIST), [edit]);
        let (_bank, mut access) = session::<F>(scenario);
        let error = access.execute(&fixtures::credentials(), ExemptionOrders::all()).unwrap_err();
        assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if *id == hifrd), "{error:?}");
    }
    let (_bank, mut access) = session::<F>(Scenario::new());
    assert!(listed(&mut access).value().is_empty(), "3010");
}

fn an_order_is_submitted_changed_and_deleted_each_with_a_tan<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();

    let create = CreateExemptionOrder::new(fixtures::account(), single(80_000)).with_reference(fixtures::order_ref(1));
    let asked = challenge(access.execute(&credentials, create));
    assert!(executed(&bank).is_empty(), "nothing before the TAN");
    let receipt = flow::finish(&mut access, asked).unwrap();
    let order = listed(&mut access).into_value().remove(0);
    assert_eq!(receipt.value().order_id(), order.id(), "the bank's id of the new order");
    assert_eq!(access.accepted_orders()[0].reference(), Some(&fixtures::order_ref(1)));

    // An order over nothing is one, too.
    let details = ExemptionOrderDetails::new(euros(0), date(2, 1), MaritalStatus::Divorced).until(date(12, 31));
    let asked =
        challenge(access.execute(&credentials, ChangeExemptionOrder::new(fixtures::account(), &order, details)));
    let receipt = flow::finish(&mut access, asked).unwrap();
    assert_eq!(receipt.value().order_id(), order.id());
    let changed = listed(&mut access).into_value().remove(0);
    assert_eq!((changed.amount(), changed.valid_to()), (Some(euros(0)), Some(date(12, 31))));

    let asked = challenge(access.execute(&credentials, DeleteExemptionOrder::new(fixtures::account(), &changed)));
    let receipt = flow::finish(&mut access, asked).unwrap();
    assert_eq!(receipt.value().order_id(), order.id());
    assert!(listed(&mut access).value().is_empty());
    assert_eq!(
        executed(&bank),
        [
            (CREATE, "800|2026-01-01||Single||".to_owned()),
            (CHANGE, "0|2026-02-01|2026-12-31|Divorced||".to_owned()),
            (DELETE, "0|2026-02-01|2026-12-31|Divorced||".to_owned()),
        ]
    );
    let sent = String::from_utf8_lossy(bank.ledger().sent("HKFRA").last().unwrap()).into_owned();
    assert!(sent.contains(&format!("280:{}+", fixtures::BANK_CODE)), "the user's bank: {sent}");
}

fn a_joint_order_needs_the_partner<F: Flavour>() {
    let joint =
        MockExemptionOrder::new("F-1", euros(100_000), date(1, 1)).marital_status(Some(MaritalStatus::MarriedJointly));
    let (bank, mut access) = session::<F>(Scenario::new().exemption_order(joint));
    let order = listed(&mut access).into_value().remove(0);
    let sent = flow::messages(&bank);
    let details = ExemptionOrderDetails::new(euros(150_000), date(1, 1), MaritalStatus::MarriedJointly);
    let account = fixtures::account();
    let credentials = fixtures::credentials();
    for error in [
        access.execute(&credentials, CreateExemptionOrder::new(account.clone(), details.clone())).unwrap_err(),
        access.execute(&credentials, ChangeExemptionOrder::new(account.clone(), &order, details.clone())).unwrap_err(),
        access.execute(&credentials, DeleteExemptionOrder::new(account.clone(), &order)).unwrap_err(),
    ] {
        assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "partner_consent" })), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent);

    let agreed = details.with_partner_consent();
    run(&mut access, ChangeExemptionOrder::new(account.clone(), &order, agreed)).unwrap();
    let order = listed(&mut access).into_value().remove(0);
    run(&mut access, DeleteExemptionOrder::new(account.clone(), &order).with_partner_consent()).unwrap();
    // The consent says nothing where it is not asked for.
    let needless = single(80_000).with_partner_consent();
    assert!(!needless.partner_consent(), "it is not sent");
    run(&mut access, CreateExemptionOrder::new(account, needless)).unwrap();
    assert_eq!(
        executed(&bank),
        [
            (CHANGE, "1500|2026-01-01||MarriedJointly|J|".to_owned()),
            (DELETE, "1500|2026-01-01||MarriedJointly|J|".to_owned()),
            (CREATE, "800|2026-01-01||Single||".to_owned()),
        ]
    );
}

fn what_no_bank_can_accept_is_refused_before_sending<F: Flavour>() {
    let (bank, mut access) = session::<F>(exempted());
    let order = listed(&mut access).into_value().remove(1);
    let sent = flow::messages(&bank);
    let of = |amount| ExemptionOrderDetails::new(amount, date(3, 1), MaritalStatus::Single);
    let francs = Amount { currency: Currency::new("CHF").unwrap(), ..euros(100) };
    for (details, expected) in [
        (of(euros(-1)), "amount"),
        (of(Amount::eur("0.001").unwrap()), "amount"),
        (of(francs), "amount"),
        (of(euros(100)).until(date(2, 28)), "valid_to"),
    ] {
        let account = fixtures::account();
        let credentials = fixtures::credentials();
        for error in [
            access.execute(&credentials, CreateExemptionOrder::new(account.clone(), details.clone())).unwrap_err(),
            access.execute(&credentials, ChangeExemptionOrder::new(account, &order, details)).unwrap_err(),
        ] {
            assert!(
                matches!(&error, Error::Invalid(EncodeError::Invalid { field }) if *field == expected),
                "{error:?}"
            );
        }
    }
    assert_eq!(flow::messages(&bank), sent);
}

fn an_order_the_bank_did_not_describe_enough_is_not_deleted<F: Flavour>() {
    let nameless = MockExemptionOrder::new("F-1", euros(100), date(1, 1)).without_listed_id();
    let open = MockExemptionOrder::new("F-2", euros(100), date(1, 1)).marital_status(None);
    let (bank, mut access) = session::<F>(Scenario::new().exemption_order(nameless).exemption_order(open));
    let orders = listed(&mut access).into_value();
    let sent = flow::messages(&bank);
    for (order, expected) in orders.iter().zip(["order_id", "marital_status"]) {
        let op = DeleteExemptionOrder::new(fixtures::account(), order);
        let error = access.execute(&fixtures::credentials(), op).unwrap_err();
        assert!(matches!(&error, Error::Invalid(EncodeError::Missing { field }) if *field == expected), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent);
    // The user says what the bank did not list.
    let told = orders[1].clone().with_marital_status(MaritalStatus::Widowed);
    run(&mut access, DeleteExemptionOrder::new(fixtures::account(), &told)).unwrap();
    assert_eq!(executed(&bank), [(DELETE, "1|2026-01-01||Widowed||".to_owned())]);
}

fn a_certificate_can_be_neither_changed_nor_deleted<F: Flavour>() {
    let certificate = MockExemptionOrder::certificate("N-1", day(2025, 1, 1)).until(day(2027, 12, 31));
    let (bank, mut access) = session::<F>(Scenario::new().exemption_order(certificate));
    let entry = listed(&mut access).into_value().remove(0);
    assert_eq!((entry.kind(), entry.amount()), (ExemptionKind::Certificate, None));
    let sent = flow::messages(&bank);
    let credentials = fixtures::credentials();
    for error in [
        access.execute(&credentials, ChangeExemptionOrder::new(fixtures::account(), &entry, single(1))).unwrap_err(),
        access.execute(&credentials, DeleteExemptionOrder::new(fixtures::account(), &entry)).unwrap_err(),
    ] {
        assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent);
}

fn the_banks_refusals_are_rejections_not_doubts<F: Flavour>() {
    let (bank, mut access) = session::<F>(exempted());
    let order = listed(&mut access).into_value().remove(1);
    let gone = ExemptionOrder::new(OrderId::new("F-9").unwrap(), date(1, 1), euros(80_000))
        .with_marital_status(MaritalStatus::Single);
    let lower = ChangeExemptionOrder::new(fixtures::account(), &order, single(10_000));
    for (error, text) in [
        (run(&mut access, lower).unwrap_err(), "Freistellungsbetrag bereits in Anspruch genommen."),
        (
            run(&mut access, DeleteExemptionOrder::new(fixtures::account(), &gone)).unwrap_err(),
            "Freistellungsauftrag nicht vorhanden.",
        ),
    ] {
        let Error::Rejected(rejection) = &error else { panic!("{error:?}") };
        assert!(rejection.feedback().iter().any(|code| code.text() == text), "{error:?}");
    }
    assert!(executed(&bank).is_empty() && access.orders_in_doubt().is_empty());
}

fn a_deletion_that_found_no_entry_is_in_doubt_not_done<F: Flavour>() {
    // [Messages C.9.1.4] 3010 alone for HKFRL, once without HKTAN and once
    // with the TAN waived (3076).
    let hkfrl = Target::Segment(DELETE.segment());
    for sca in [Sca::NotRequired, Sca::Exempt] {
        let edits = [Reshape::Clear(hkfrl), Reshape::add(hkfrl, ReturnCode::NO_ENTRIES)];
        let scenario = exempted().sca(DELETE, sca).reshape(At::Transaction(DELETE), edits);
        let (bank, mut access) = session::<F>(scenario);
        let order = listed(&mut access).into_value().remove(0);

        let op = DeleteExemptionOrder::new(fixtures::account(), &order);
        let error = access.execute(&fixtures::credentials(), op).unwrap_err();

        assert!(matches!(&error, Error::InDoubt(doubt) if doubt.reason() == DoubtReason::AnswerOpen), "{error:?}");
        assert_eq!((bank.ledger().submissions(DELETE), access.orders_in_doubt().len()), (1, 1));
    }
}

fn a_lost_answer_leaves_the_order_in_doubt<F: Flavour>() {
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    let scenario = Scenario::new().sca(CREATE, Sca::Exempt).fault(At::Transaction(CREATE), lost);
    let (bank, mut access) = session::<F>(scenario);

    let op = CreateExemptionOrder::new(fixtures::account(), single(80_000));
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(doubt) if doubt.reason() == DoubtReason::NoAnswer), "{error:?}");
    assert_eq!((bank.ledger().submissions(CREATE), executed(&bank).len()), (1, 1));
    assert_eq!(access.orders_in_doubt().len(), 1);
}

fn the_permission_belongs_to_the_user_and_not_to_an_account<F: Flavour>() {
    let scenario = exempted().upd_lists_all(true).user_permissions_apart(true).not_offered(CHANGE);
    let (_bank, mut access) = session::<F>(scenario);
    let account = access.state().user().unwrap().accounts()[0].clone();
    let capabilities = access.state().capabilities();
    for service in [Service::ExemptionOrders, Service::CreateExemptionOrder, Service::DeleteExemptionOrder] {
        let availability = capabilities.service(service, Some(&account));
        assert!(matches!(availability, Availability::Offered { .. }), "{service:?} {availability:?}");
    }
    assert_eq!(capabilities.service(Service::ChangeExemptionOrder, None), Availability::NotOffered);
    let order = listed(&mut access).into_value().remove(0);
    let change = ChangeExemptionOrder::new(&account, &order, single(100));
    let error = access.execute(&fixtures::credentials(), change).unwrap_err();
    assert!(matches!(error, Error::NotOffered(NotOffered::Transaction { .. })), "{error:?}");
    run(&mut access, DeleteExemptionOrder::new(&account, &order)).unwrap();
}
