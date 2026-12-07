//! The character set policy of orders from plain fields (ARCHITECTURE.md
//! §21 item 22; `Transfer`, "Characters"): payment documents allow the
//! DK set (the basic SEPA set plus `ä ö ü Ä Ö Ü ß & * $ %`, DFÜ agreement
//! appendix 3, 2.1); names are sent as written, because Verification of
//! Payee compares them [VOP C.10.7], and a name outside the DK set is an
//! error naming the party; the purpose is converted to the
//! basic SEPA set by default, and the conversion is part of the prepared
//! order; nothing is ever replaced silently.

use kontofux_fints_banking::{Error, Field, FieldProblem, Speed, Transfer};
use kontofux_fints_testkit::bank::{MockAccount, MockBank, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

fn to(name: &str) -> Transfer {
    Transfer::new(name, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250))
}

/// The document the bank executed for `transfer`.
fn submitted<F: Flavour>(transfer: &Transfer) -> String {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_transfer(&account, transfer, Speed::Standard).unwrap();
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();
    String::from_utf8(mock.ledger().executed()[0].document().to_vec()).unwrap()
}

/// The field error `prepare_transfer` gives for `transfer`, and whether
/// anything was sent.
fn refused<F: Flavour>(transfer: &Transfer) -> (Error, bool) {
    let (mock, mut bank): (MockBank, _) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let error = bank.prepare_transfer(&account, transfer, Speed::Standard).unwrap_err();
    (error, messages(&mock) != sent)
}

both_facades!(
    the_purpose_as_sent_is_in_the_basic_set_and_every_replacement_is_listed,
    a_kept_purpose_is_sent_as_written,
    a_name_in_the_dk_set_is_sent_as_written,
    every_extra_character_of_the_dk_set_is_kept_in_a_name,
    a_name_outside_the_dk_set_is_refused_naming_the_party,
    the_document_carries_the_purpose_as_shown,
    a_kept_purpose_outside_the_dk_set_is_refused,
    the_length_of_the_purpose_counts_as_sent,
    a_purpose_character_without_replacement_is_refused_naming_it,
    an_own_ordering_name_is_sent_instead_of_the_holders,
    a_holders_name_outside_the_dk_set_is_converted_visibly,
    an_own_ordering_name_outside_the_dk_set_is_refused_naming_it,
);

fn the_purpose_as_sent_is_in_the_basic_set_and_every_replacement_is_listed<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    for (written, sent, replaced) in [
        ("Miete März", "Miete Maerz", 1),
        ("Grüße & Dank", "Gruesse + Dank", 3),
        ("ÄÖÜ äöü ß", "AeOeUe aeoeue ss", 7),
        ("Rechnung 42 – Café", "Rechnung 42 - Cafe", 2),
        ("Rechnung 42/2026", "Rechnung 42/2026", 0),
    ] {
        let order = bank.prepare_transfer(&account, &to(fixtures::PAYEE).purpose(written), Speed::Standard).unwrap();

        assert_eq!(order.summary().payments()[0].purpose(), Some(sent), "{written}");
        let listed: Vec<_> = order.conversions().iter().map(|c| (c.field(), c.original(), c.sent())).collect();
        match replaced {
            0 => assert!(listed.is_empty(), "{written}: nothing converted, nothing listed"),
            _ => assert_eq!(listed, [(Field::Purpose, written, sent)]),
        }
        let count = order.conversions().first().map_or(0, |conversion| conversion.replacements().len());
        assert_eq!(count, replaced, "{written}");
    }
}

fn a_kept_purpose_is_sent_as_written<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let kept = to(fixtures::PAYEE).purpose("Miete März & mehr").keep_purpose();

    let order = bank.prepare_transfer(&account, &kept, Speed::Standard).unwrap();

    assert_eq!(order.summary().payments()[0].purpose(), Some("Miete März & mehr"));
    assert!(order.conversions().is_empty());
}

fn a_name_in_the_dk_set_is_sent_as_written<F: Flavour>() {
    let document = submitted::<F>(&to("Müller & Söhne GmbH"));

    assert!(document.contains("Müller") && document.contains("Söhne"), "{document}");
    assert!(!document.contains("Mueller"), "the name was transliterated");
}

fn a_name_outside_the_dk_set_is_refused_naming_the_party<F: Flavour>() {
    let (error, sent) = refused::<F>(&to("Café Müller"));

    let Error::Field(field) = &error else { panic!("{error:?}") };
    assert_eq!(field.field(), Field::PayeeName);
    assert_eq!(field.problem(), &FieldProblem::Character { character: 'é', position: 3 });
    assert!(!sent);
}

fn the_document_carries_the_purpose_as_shown<F: Flavour>() {
    let document = submitted::<F>(&to(fixtures::PAYEE).purpose("Miete März & Nebenkosten"));

    assert!(document.contains("Miete Maerz + Nebenkosten"), "{document}");
    assert!(!document.contains("März"));
}

fn a_kept_purpose_outside_the_dk_set_is_refused<F: Flavour>() {
    let (error, sent) = refused::<F>(&to(fixtures::PAYEE).purpose("Café").keep_purpose());

    assert!(matches!(&error, Error::Field(field) if field.field() == Field::Purpose), "{error:?}");
    assert!(!sent);
}

fn the_length_of_the_purpose_counts_as_sent<F: Flavour>() {
    let (error, sent) = refused::<F>(&to(fixtures::PAYEE).purpose("ä".repeat(100)));

    let Error::Field(field) = &error else { panic!("{error:?}") };
    assert_eq!((field.field(), field.problem()), (Field::Purpose, &FieldProblem::TooLong { max: 140 }));
    assert!(!sent);
}

fn every_extra_character_of_the_dk_set_is_kept_in_a_name<F: Flavour>() {
    let document = submitted::<F>(&to("Müller*Söhne 100% $"));

    assert!(document.contains("Müller*Söhne 100% $"), "{document}");
}

fn a_purpose_character_without_replacement_is_refused_naming_it<F: Flavour>() {
    let (error, sent) = refused::<F>(&to(fixtures::PAYEE).purpose("Preis 5*3"));

    let Error::Field(field) = &error else { panic!("{error:?}") };
    assert_eq!(field.field(), Field::Purpose);
    assert_eq!(field.problem(), &FieldProblem::Character { character: '*', position: 7 });
    assert!(!sent);
}

fn an_own_ordering_name_is_sent_instead_of_the_holders<F: Flavour>() {
    let document = submitted::<F>(&to(fixtures::PAYEE).ordering_name("Max Beispiel GmbH"));

    assert!(document.contains("Max Beispiel GmbH"), "{document}");
    assert!(!document.contains(fixtures::HOLDER), "the holder's name is replaced");
}

fn a_holders_name_outside_the_dk_set_is_converted_visibly<F: Flavour>() {
    // "René" in the user parameter data must not block every payment.
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), "René Beispiel");
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().accounts(vec![account]));
    let account = flow::first_account(&mut bank);

    let order = bank.prepare_transfer(&account, &to(fixtures::PAYEE), Speed::Standard).unwrap();

    assert_eq!(order.summary().ordering_name(), "Rene Beispiel");
    let listed: Vec<_> = order.conversions().iter().map(|c| (c.field(), c.original())).collect();
    assert_eq!(listed, [(Field::OrderingName, "René Beispiel")]);
}

fn an_own_ordering_name_outside_the_dk_set_is_refused_naming_it<F: Flavour>() {
    let (error, sent) = refused::<F>(&to(fixtures::PAYEE).ordering_name("Zoë Beispiel"));

    assert!(matches!(&error, Error::Field(field) if field.field() == Field::OrderingName), "{error:?}");
    assert!(!sent);
}
