//! The user's trusted payees (`HKPWB`, `HKPWE`, `HKPWA`, `HKPWL`) [Messages
//! C.11.4]: a list of the user and not of an account, and orders that name
//! exactly what the bank asks for, sent once whatever becomes of their
//! answer.

use kontofux_fints::Error;
use kontofux_fints::error::{DoubtReason, EncodeError, NotOffered, ProtocolError};
use kontofux_fints::op::{
    AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee, TrustedPayee, TrustedPayeeDetails, TrustedPayees,
};
use kontofux_fints::state::{Availability, Service, TanNeed};
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::{AccountRef, Bic, OrderId, SegmentId};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockTrustedPayee, Reshape, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, challenge, done, run, session};
use crate::support::{Driver, Flavour};

const LIST: Transaction = Transaction::TrustedPayees;
const ADD: Transaction = Transaction::AddTrustedPayee;
const CHANGE: Transaction = Transaction::ChangeTrustedPayee;
const REMOVE: Transaction = Transaction::RemoveTrustedPayee;

fn trusting() -> Scenario {
    let landlord = MockTrustedPayee::new("T-1", "Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN)).called("Miete");
    let savings = MockTrustedPayee::new("T-2", fixtures::HOLDER, fixtures::iban(fixtures::SECOND_IBAN));
    Scenario::new().trusted_payee(landlord).trusted_payee(savings)
}

fn listed<D: Driver>(access: &mut D) -> Vec<TrustedPayee> {
    run(access, TrustedPayees::of(fixtures::account())).unwrap().into_value()
}

fn landlord() -> TrustedPayeeDetails {
    TrustedPayeeDetails::new("Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN)).called("Miete")
}

/// What the bank executed: the order's document (`entry|name|IBAN`).
fn executed(bank: &MockBank) -> Vec<(Transaction, String)> {
    let ledger = bank.ledger();
    let text = |document: &[u8]| String::from_utf8(document.to_vec()).unwrap();
    ledger.executed().iter().map(|order| (order.transaction(), text(order.document()))).collect()
}

fn last_sent(bank: &MockBank, segment: &str) -> String {
    let ledger = bank.ledger();
    String::from_utf8_lossy(ledger.sent(segment).last().unwrap()).into_owned()
}

both_drivers!(
    the_list_is_read_across_pages_in_both_versions,
    a_payee_is_added_changed_and_removed_each_with_a_tan,
    the_users_account_is_named_only_to_a_bank_that_wants_it,
    a_bank_that_does_not_say_gets_no_account,
    a_change_touches_only_what_the_bank_lets_be_changed,
    a_removal_names_what_the_bank_asks_for,
    names_are_never_cut_or_empty,
    the_banks_refusals_are_rejections_not_doubts,
    a_lost_answer_leaves_the_order_in_doubt,
    an_answer_with_neither_entries_nor_3010_is_no_empty_list,
    a_list_in_a_version_nobody_asked_for_is_no_empty_list,
    the_permission_belongs_to_the_user_and_not_to_an_account,
    what_the_bank_does_not_offer_is_not_sent,
);

fn the_list_is_read_across_pages_in_both_versions<F: Flavour>() {
    for version in [1, 2] {
        let scenario = trusting().entries_per_page(LIST, 1).segment_versions(LIST, &[version]);
        let (bank, mut access) = session::<F>(scenario);
        let credentials = fixtures::credentials();
        let mut all = Vec::new();
        let mut pages = access.pages(&credentials, TrustedPayees::of(fixtures::account()));
        while let Some(page) = <F::Access<_> as Driver>::next_page(&mut pages) {
            all.extend(done(page).into_value());
        }
        drop(pages);
        assert_eq!(all.iter().map(|entry| entry.id().as_str()).collect::<Vec<_>>(), ["T-1", "T-2"]);
        assert_eq!(bank.ledger().submissions(LIST), 2);
        assert_eq!((all[0].entry_name(), all[0].name()), (Some("Miete"), Some("Max Vermieter")));
        let iban = all[0].account().and_then(|account| account.iban()).map(|iban| iban.as_str());
        assert_eq!(iban, Some(fixtures::PAYEE_IBAN));
        let shown = format!("{:?}", all[0]);
        assert!(!shown.contains("Miete") && !shown.contains("Vermieter") && !shown.contains("T-1"), "{shown}");
    }
    // Version 1 may list the ids alone.
    let bare = MockTrustedPayee::new("T-1", "Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN)).id_only();
    let (_bank, mut access) = session::<F>(Scenario::new().trusted_payee(bare).segment_versions(LIST, &[1]));
    let entry = listed(&mut access).remove(0);
    assert_eq!((entry.id().as_str(), entry.entry_name(), entry.name(), entry.account()), ("T-1", None, None, None));
}

fn a_payee_is_added_changed_and_removed_each_with_a_tan<F: Flavour>() {
    for version in [1, 2] {
        let versions = [version];
        let scenario = Scenario::new().segment_versions(ADD, &versions).segment_versions(CHANGE, &versions);
        let (bank, mut access) = session::<F>(scenario);
        let credentials = fixtures::credentials();

        let add = AddTrustedPayee::new(fixtures::account(), landlord()).with_reference(fixtures::order_ref(1));
        let asked = challenge(access.execute(&credentials, add));
        assert!(executed(&bank).is_empty(), "nothing before the TAN");
        let receipt = flow::finish(&mut access, asked).unwrap();
        let entry = listed(&mut access).remove(0);
        assert_eq!(receipt.value().order_id(), Some(entry.id()), "the bank's id of the new entry");
        assert_eq!(access.accepted_orders()[0].reference(), Some(&fixtures::order_ref(1)));

        let bic = Bic::parse("TESTDEFF").unwrap();
        let moved = TrustedPayeeDetails::new("Max Vermieter", fixtures::iban(fixtures::SECOND_IBAN))
            .with_bic(bic)
            .called("Miete neu");
        let asked =
            challenge(access.execute(&credentials, ChangeTrustedPayee::new(fixtures::account(), &entry, moved)));
        let receipt = flow::finish(&mut access, asked).unwrap();
        assert_eq!(receipt.value().order_id(), Some(entry.id()));
        let changed = listed(&mut access).remove(0);
        assert_eq!((changed.id(), changed.entry_name()), (entry.id(), Some("Miete neu")));

        let asked = challenge(access.execute(&credentials, RemoveTrustedPayee::new(fixtures::account(), &changed)));
        flow::finish(&mut access, asked).unwrap();
        assert!(listed(&mut access).is_empty());
        assert_eq!(
            executed(&bank),
            [
                (ADD, format!("Miete|Max Vermieter|{}", fixtures::PAYEE_IBAN)),
                (CHANGE, format!("Miete neu|Max Vermieter|{}", fixtures::SECOND_IBAN)),
                (REMOVE, String::new()),
            ]
        );
    }
}

fn the_users_account_is_named_only_to_a_bank_that_wants_it<F: Flavour>() {
    for needed in [false, true] {
        let (bank, mut access) = session::<F>(trusting().trusted_payees_need_account(needed));
        let entry = listed(&mut access).remove(0);
        let account = fixtures::account();
        run(&mut access, AddTrustedPayee::new(account.clone(), landlord())).unwrap();
        run(&mut access, ChangeTrustedPayee::new(account.clone(), &entry, landlord())).unwrap();
        run(&mut access, RemoveTrustedPayee::new(account, &entry)).unwrap();
        for segment in ["HKPWB", "HKPWE", "HKPWA", "HKPWL"] {
            // The account by its IBAN or its national number.
            let sent = last_sent(&bank, segment);
            assert_eq!(sent.contains(&fixtures::IBAN[12..]), needed, "{sent}");
        }
    }
}

fn a_bank_that_does_not_say_gets_no_account<F: Flavour>() {
    // The parameter is optional in version 1 of HIPWES.
    let hipwes = SegmentId::from_static("HIPWES");
    let silent = Reshape::Bytes { segment: hipwes, find: b"+0+J".to_vec(), replace: b"+0".to_vec() };
    let wanting = Scenario::new().segment_versions(ADD, &[1]).trusted_payees_need_account(true);
    let (bank, mut access) = session::<F>(wanting.reshape(At::Message(1), [silent]));
    // This bank then refuses the order; what was sent is what counts.
    let refused = run(&mut access, AddTrustedPayee::new(fixtures::account(), landlord()));
    assert!(matches!(refused, Err(Error::Rejected(_))), "{refused:?}");
    assert!(!last_sent(&bank, "HKPWE").contains(&fixtures::IBAN[12..]));
}

fn a_change_touches_only_what_the_bank_lets_be_changed<F: Flavour>() {
    let (bank, mut access) = session::<F>(trusting().trusted_payee_changes(true, false, false));
    let changes = access.state().capabilities().trusted_payee_changes().unwrap();
    assert_eq!((changes.entry_name, changes.name, changes.account), (true, false, false));
    let entry = listed(&mut access).remove(0);
    let sent = flow::messages(&bank);

    let other_name = TrustedPayeeDetails::new("Erika Vermieterin", fixtures::iban(fixtures::PAYEE_IBAN));
    let other_account = TrustedPayeeDetails::new("Max Vermieter", fixtures::iban(fixtures::SECOND_IBAN));
    // A BIC the bank did not list could not be sent, so it is refused and
    // not shown as if it were.
    let bare = TrustedPayee::from_id(entry.id().clone())
        .with_name("Max Vermieter")
        .with_account(AccountRef::sepa(fixtures::iban(fixtures::PAYEE_IBAN), None));
    let new_bic = landlord().with_bic(Bic::parse("TESTDEFF").unwrap());
    let unknown = TrustedPayee::from_id(entry.id().clone());
    for (entry, details) in [(&entry, other_name), (&entry, other_account), (&bare, new_bic), (&unknown, landlord())] {
        let op = ChangeTrustedPayee::new(fixtures::account(), entry, details.called("Wohnung"));
        let error = access.execute(&fixtures::credentials(), op).unwrap_err();
        assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent, "what cannot be changed is refused, not dropped");

    run(&mut access, ChangeTrustedPayee::new(fixtures::account(), &entry, landlord().called("Wohnung"))).unwrap();
    assert_eq!(executed(&bank), [(CHANGE, "Wohnung||".to_owned())]);
    let changed = listed(&mut access).remove(0);
    assert_eq!((changed.entry_name(), changed.name()), (Some("Wohnung"), Some("Max Vermieter")));
}

fn a_removal_names_what_the_bank_asks_for<F: Flavour>() {
    // "Senden der Whitelist-Daten erforderlich", "Alle Einträge löschen
    // erlaubt" [Messages C.11.4.4]: only one entry is ever removed.
    for (needs_data, all_deletable, ending) in
        [(false, false, "+T-1'"), (false, true, "+T-1++++N'"), (true, false, "'"), (true, true, "'")]
    {
        let (bank, mut access) = session::<F>(trusting().trusted_payee_removal(needs_data, all_deletable));
        let entry = listed(&mut access).remove(0);
        run(&mut access, RemoveTrustedPayee::new(fixtures::account(), &entry)).unwrap();
        let sent = last_sent(&bank, "HKPWL");
        assert!(sent.ends_with(ending) && sent.contains("Vermieter") == needs_data, "{sent}");
        assert_eq!(listed(&mut access).len(), 1);
    }
    let (bank, mut access) = session::<F>(trusting().trusted_payee_removal(true, false));
    let sent = flow::messages(&bank);
    let op = RemoveTrustedPayee::new(fixtures::account(), &TrustedPayee::from_id(OrderId::new("T-1").unwrap()));
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();
    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "entry_name" })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
}

fn names_are_never_cut_or_empty<F: Flavour>() {
    let (bank, mut access) = session::<F>(trusting());
    let sent = flow::messages(&bank);
    let named = |name: &str| TrustedPayeeDetails::new(name, fixtures::iban(fixtures::PAYEE_IBAN));
    for (details, expected) in [
        (named(&"x".repeat(71)).called("Miete"), EncodeError::Invalid { field: "payee_name" }),
        (named("Max").called("x".repeat(71)), EncodeError::Invalid { field: "entry_name" }),
        (named("Max\nMuster").called("Miete"), EncodeError::Invalid { field: "payee_name" }),
        (named(" ").called("Miete"), EncodeError::Missing { field: "payee_name" }),
        (named("Max").called(""), EncodeError::Missing { field: "entry_name" }),
    ] {
        let op = AddTrustedPayee::new(fixtures::account(), details);
        let error = access.execute(&fixtures::credentials(), op).unwrap_err();
        assert!(matches!(&error, Error::Invalid(found) if *found == expected), "{error:?}");
    }
    assert_eq!(flow::messages(&bank), sent);
}

fn the_banks_refusals_are_rejections_not_doubts<F: Flavour>() {
    let (bank, mut access) = session::<F>(trusting());
    let gone = TrustedPayee::from_id(OrderId::new("T-9").unwrap());
    for error in [
        run(&mut access, ChangeTrustedPayee::new(fixtures::account(), &gone, landlord())).unwrap_err(),
        run(&mut access, RemoveTrustedPayee::new(fixtures::account(), &gone)).unwrap_err(),
    ] {
        let Error::Rejected(rejection) = &error else { panic!("{error:?}") };
        assert!(rejection.feedback().iter().any(|code| code.text() == "Technische Kennung existiert nicht."));
    }
    assert!(executed(&bank).is_empty() && access.orders_in_doubt().is_empty());
}

fn a_lost_answer_leaves_the_order_in_doubt<F: Flavour>() {
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    let scenario = trusting().sca(ADD, Sca::Exempt).fault(At::Transaction(ADD), lost);
    let (bank, mut access) = session::<F>(scenario);

    let op = AddTrustedPayee::new(fixtures::account(), landlord());
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(doubt) if doubt.reason() == DoubtReason::NoAnswer), "{error:?}");
    assert_eq!((bank.ledger().submissions(ADD), executed(&bank).len()), (1, 1));
    assert_eq!(access.orders_in_doubt().len(), 1);
}

fn an_answer_with_neither_entries_nor_3010_is_no_empty_list<F: Flavour>() {
    let hipwb = SegmentId::from_static("HIPWB");
    let (_bank, mut access) = session::<F>(trusting().reshape(At::Transaction(LIST), [Reshape::Omit(hipwb)]));
    let error = access.execute(&fixtures::credentials(), TrustedPayees::of(fixtures::account())).unwrap_err();
    assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if *id == hipwb), "{error:?}");

    let (_bank, mut access) = session::<F>(Scenario::new());
    assert!(listed(&mut access).is_empty(), "3010");
}

fn a_list_in_a_version_nobody_asked_for_is_no_empty_list<F: Flavour>() {
    let hipwb = SegmentId::from_static("HIPWB");
    let edit = Reshape::Bytes { segment: hipwb, find: b":2:".to_vec(), replace: b":3:".to_vec() };
    let (_bank, mut access) = session::<F>(trusting().reshape(At::Transaction(LIST), [edit]));
    let error = access.execute(&fixtures::credentials(), TrustedPayees::of(fixtures::account())).unwrap_err();
    assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if *id == hipwb), "{error:?}");
}

fn the_permission_belongs_to_the_user_and_not_to_an_account<F: Flavour>() {
    // "nicht kontobezogene Geschäftsvorfälle" in an HIUPD of their own
    // [Formals E.3], and the UPD list everything that is allowed.
    let (_bank, mut access) = session::<F>(trusting().upd_lists_all(true).user_permissions_apart(true));
    let account = access.state().user().unwrap().accounts()[0].clone();
    assert!(!account.permits(SegmentId::from_static("HKPWB")), "the account does not list it");
    let services =
        [Service::TrustedPayees, Service::AddTrustedPayee, Service::ChangeTrustedPayee, Service::RemoveTrustedPayee];
    for service in services {
        for account in [None, Some(&account)] {
            let availability = access.state().capabilities().service(service, account);
            assert!(matches!(availability, Availability::Offered { .. }), "{service:?} {availability:?}");
        }
    }
    let entry = run(&mut access, TrustedPayees::of(&account)).unwrap().into_value().remove(0);
    run(&mut access, RemoveTrustedPayee::new(&account, &entry)).unwrap();
}

fn what_the_bank_does_not_offer_is_not_sent<F: Flavour>() {
    let (bank, mut access) = session::<F>(trusting().not_offered(CHANGE).sca(REMOVE, Sca::NotRequired));
    let entry = listed(&mut access).remove(0);
    let sent = flow::messages(&bank);

    let op = ChangeTrustedPayee::new(fixtures::account(), &entry, landlord());
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::Transaction { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.trusted_payee_changes(), None);
    assert_eq!(capabilities.service(Service::ChangeTrustedPayee, None), Availability::NotOffered);
    let need = |service| match capabilities.service(service, None) {
        Availability::Offered { tan } => tan,
        other => panic!("{other:?}"),
    };
    assert_eq!(need(Service::RemoveTrustedPayee), TanNeed::NotRequired);
    assert_ne!(need(Service::AddTrustedPayee), TanNeed::NotRequired);
}
