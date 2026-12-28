//! The user's trusted payees through the facade: listed, shown with what
//! changes, submitted and recorded like every order; what cannot be sent is
//! refused by field when it is prepared.

use kontofux_fints_banking::ops::{AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee};
use kontofux_fints_banking::{
    Bic, Error, Field, FieldProblem, OrderFate, OrderId, OrderKind, PreparedOrder, Request, Step, TrustedPayee,
    TrustedPayeeDetails,
};
use kontofux_fints_testkit::bank::{At, Fault, MockTrustedPayee, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

both_facades!(
    an_entry_is_added_changed_and_removed_as_shown,
    kept_orders_read_back_as_shown,
    names_that_cannot_be_sent_are_refused_by_field,
    a_listed_name_outside_the_payment_characters_can_stay,
    what_the_bank_does_not_let_be_changed_is_refused_when_prepared,
    an_entry_the_last_list_does_not_have_unchanged_is_not_touched,
    a_lost_answer_is_in_doubt,
);

fn trusting() -> Scenario {
    let landlord = MockTrustedPayee::new("T-1", "Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN)).called("Miete");
    Scenario::new().trusted_payee(landlord)
}

fn listed<B: Facade>(bank: &mut B) -> Vec<TrustedPayee> {
    let account = flow::first_account(bank);
    let step = bank.trusted_payees(&fixtures::credentials(), &account).unwrap();
    finish(bank, step).unwrap().into_value()
}

fn details(name: &str) -> TrustedPayeeDetails {
    TrustedPayeeDetails::new(name, fixtures::iban(fixtures::PAYEE_IBAN))
}

fn an_entry_is_added_changed_and_removed_as_shown<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    assert!(listed(&mut bank).is_empty());

    let landlord = details("Müller Vermietung");
    let order = bank.prepare_add_trusted_payee(&account, &landlord, Some(fixtures::order_ref(1))).unwrap();
    let summary = order.summary();
    assert_eq!((summary.kind(), summary.message_id()), (OrderKind::AddTrustedPayee, ""));
    assert!(summary.payments().is_empty() && summary.held_order_id().is_none());
    let shown = summary.trusted_payee().unwrap();
    assert_eq!(shown.entry(), None);
    let new = shown.details().unwrap();
    assert_eq!((new.name(), new.entry_name()), ("Müller Vermietung", "Müller Vermietung"));
    assert_eq!(new.iban(), landlord.iban());
    let debug = format!("{order:?}");
    assert!(!debug.contains("Müller"), "{debug}");
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    assert!(matches!(step, Step::Challenge(_)) && mock.ledger().executed().is_empty(), "nothing before the TAN");
    let receipt = finish(&mut bank, step).unwrap();
    let entry = listed(&mut bank).remove(0);
    assert_eq!(receipt.value().order_id(), Some(entry.id()));
    assert_eq!(bank.accepted_orders()[0].reference(), Some(&fixtures::order_ref(1)));

    let renamed = details("Müller Vermietung").called("Miete");
    let order = bank.prepare_change_trusted_payee(&account, &entry, &renamed, None).unwrap();
    let shown = order.summary().trusted_payee().unwrap().clone();
    assert_eq!(order.summary().kind(), OrderKind::ChangeTrustedPayee);
    assert_eq!(shown.entry().and_then(TrustedPayee::entry_name), Some("Müller Vermietung"));
    assert_eq!(shown.details(), Some(&renamed));
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    let entry = listed(&mut bank).remove(0);
    assert_eq!(entry.entry_name(), Some("Miete"));

    let order = bank.prepare_remove_trusted_payee(&account, &entry, None).unwrap();
    let summary = order.summary();
    assert_eq!((summary.kind(), summary.held_order_id()), (OrderKind::RemoveTrustedPayee, Some(entry.id())));
    assert_eq!(summary.trusted_payee().unwrap().details(), None);
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    assert!(listed(&mut bank).is_empty());
    assert_eq!(mock.ledger().executed().len(), 3);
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
    let (mock, mut bank) = logged_in::<F>(trusting());
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let bare = TrustedPayee::from_id(OrderId::new("T-1").unwrap());
    let with_bic = details("Max Vermieter").with_bic(Bic::parse("TESTDEFF").unwrap()).called("Wohnung");

    let reference = Some(fixtures::order_ref(6));
    reads_back(&bank.prepare_add_trusted_payee(&account, &details("Max"), None).unwrap());
    let kept = bank.prepare_add_trusted_payee(&account, &with_bic, reference.clone()).unwrap();
    reads_back(&kept);
    for entry in [&entry, &bare] {
        reads_back(&bank.prepare_change_trusted_payee(&account, entry, &with_bic, reference.clone()).unwrap());
        reads_back(&bank.prepare_remove_trusted_payee(&account, entry, reference.clone()).unwrap());
    }
    // One kind of order is never read as another.
    let bytes = kept.to_bytes();
    assert!(PreparedOrder::<RemoveTrustedPayee>::from_bytes(&bytes).is_err());
    assert!(PreparedOrder::<ChangeTrustedPayee>::from_bytes(&bytes).is_err());

    let read = PreparedOrder::<AddTrustedPayee>::from_bytes(&bytes).unwrap();
    let step = bank.submit(&fixtures::credentials(), read).unwrap();
    finish(&mut bank, step).unwrap();
    let ledger = mock.ledger();
    let written = String::from_utf8(ledger.executed()[0].document().to_vec()).unwrap();
    assert_eq!(written, format!("Wohnung|Max Vermieter|{}", fixtures::PAYEE_IBAN));
}

fn names_that_cannot_be_sent_are_refused_by_field<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(trusting());
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let sent = messages(&mock);
    let long = "x".repeat(71);
    let at = |character, position| FieldProblem::Character { character, position };
    let cases = [
        (details(" "), Field::PayeeName, FieldProblem::Missing),
        (details(&long), Field::PayeeName, FieldProblem::TooLong { max: 70 }),
        (details("Max €"), Field::PayeeName, at('€', 4)),
        (details("Max").called(""), Field::EntryName, FieldProblem::Missing),
        (details("Max").called(long), Field::EntryName, FieldProblem::TooLong { max: 70 }),
        (details("Max").called("Miete\n2"), Field::EntryName, at('\n', 5)),
    ];
    for (details, field, problem) in cases {
        let errors = [
            bank.prepare_add_trusted_payee(&account, &details, None).unwrap_err(),
            bank.prepare_change_trusted_payee(&account, &entry, &details, None).unwrap_err(),
        ];
        for error in errors {
            let Error::Field(found) = &error else { panic!("{error:?}") };
            assert_eq!((found.field(), found.problem()), (field, &problem));
        }
    }
    assert_eq!(messages(&mock), sent);
}

fn a_listed_name_outside_the_payment_characters_can_stay<F: Flavour>() {
    // The bank has the name already; the user only renames the entry.
    let name = "Max @ Vermieter §";
    let payee = MockTrustedPayee::new("T-1", name, fixtures::iban(fixtures::PAYEE_IBAN));
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().trusted_payee(payee));
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);

    assert!(matches!(bank.prepare_add_trusted_payee(&account, &details(name), None), Err(Error::Field(_))));
    let order = bank.prepare_change_trusted_payee(&account, &entry, &details(name).called("Miete"), None).unwrap();
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    let changed = listed(&mut bank).remove(0);
    assert_eq!((changed.entry_name(), changed.name()), (Some("Miete"), Some(name)));
}

fn what_the_bank_does_not_let_be_changed_is_refused_when_prepared<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(trusting().trusted_payee_changes(true, false, false));
    let account = flow::first_account(&mut bank);
    let entry = listed(&mut bank).remove(0);
    let sent = messages(&mock);
    let refused = bank.prepare_change_trusted_payee(&account, &entry, &details("Erika"), None);
    assert!(matches!(refused, Err(Error::NotOffered(_))), "{refused:?}");

    let (_other, mut bank) = logged_in::<F>(trusting().not_offered(Transaction::ChangeTrustedPayee));
    let refused = bank.prepare_change_trusted_payee(&account, &entry, &details("Erika"), None);
    assert!(matches!(refused, Err(Error::NotOffered(_))), "{refused:?}");

    // An entry known by its id alone, where the bank asks what it says.
    let (_other, mut bank) = logged_in::<F>(trusting().trusted_payee_removal(true, false));
    let bare = TrustedPayee::from_id(entry.id().clone());
    let refused = bank.prepare_remove_trusted_payee(&account, &bare, None);
    assert!(matches!(refused, Err(Error::Other(_))), "{refused:?}");
    assert_eq!(messages(&mock), sent);
}

fn an_entry_the_last_list_does_not_have_unchanged_is_not_touched<F: Flavour>() {
    // Another login has another payee under the same id.
    let other = MockTrustedPayee::new("T-1", "Erika Vermieterin", fixtures::iban(fixtures::SECOND_IBAN));
    let (_mock, mut elsewhere) = logged_in::<F>(Scenario::new().trusted_payee(other));
    let foreign = listed(&mut elsewhere).remove(0);
    let (mock, mut bank) = logged_in::<F>(trusting());
    let account = flow::first_account(&mut bank);
    let own = listed(&mut bank).remove(0);
    let bare = TrustedPayee::from_id(own.id().clone());
    let sent = messages(&mock);
    let new = details("Max Vermieter").called("Wohnung");
    for entry in [&foreign, &bare] {
        let change = bank.prepare_change_trusted_payee(&account, entry, &new, None).unwrap();
        let remove = bank.prepare_remove_trusted_payee(&account, entry, None).unwrap();
        let errors = [
            bank.submit(&fixtures::credentials(), change).unwrap_err(),
            bank.submit(&fixtures::credentials(), remove).unwrap_err(),
        ];
        for error in errors {
            let Error::Field(found) = &error else { panic!("{error:?}") };
            assert_eq!((found.field(), found.problem()), (Field::TrustedPayee, &FieldProblem::NotListed));
        }
    }
    assert_eq!(messages(&mock), sent, "nothing was sent");
    assert!(bank.orders_in_doubt().is_empty());

    // An order on the entry uses it up: a second one from the same view is
    // refused until the list is read again, and then because it shows what
    // the entry no longer is.
    let change = bank.prepare_change_trusted_payee(&account, &own, &new, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), change).unwrap();
    finish(&mut bank, step).unwrap();
    let sent = messages(&mock);
    let second = bank.prepare_remove_trusted_payee(&account, &own, None).unwrap();
    let error = bank.submit(&fixtures::credentials(), second).unwrap_err();
    assert!(matches!(&error, Error::Field(found) if *found.problem() == FieldProblem::NotListed), "{error:?}");
    assert_eq!(messages(&mock), sent);
    let current = listed(&mut bank).remove(0);
    let stale = bank.prepare_remove_trusted_payee(&account, &own, None).unwrap();
    assert!(matches!(bank.submit(&fixtures::credentials(), stale), Err(Error::Field(_))));

    // In a dialog in which no list was read nothing is compared.
    bank.logout(&fixtures::credentials()).unwrap();
    let step = bank.login(&fixtures::credentials()).unwrap();
    finish(&mut bank, step).unwrap();
    let remove = bank.prepare_remove_trusted_payee(&account, &current, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), remove).unwrap();
    finish(&mut bank, step).unwrap();
    assert!(listed(&mut bank).is_empty());
}

fn a_lost_answer_is_in_doubt<F: Flavour>() {
    let lost = Fault::ConnectionLost(kontofux_fints::transport::Delivery::Unknown);
    let transaction = Transaction::AddTrustedPayee;
    let scenario = trusting().sca(transaction, Sca::Exempt).fault(At::Transaction(transaction), lost);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_add_trusted_payee(&account, &details("Max"), None).unwrap();

    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

    assert_eq!(error.order_fate(), OrderFate::InDoubt, "{error:?}");
    assert_eq!((mock.ledger().submissions(transaction), bank.orders_in_doubt().len()), (1, 1));
}
