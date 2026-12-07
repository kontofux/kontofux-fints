//! The writer is strict, as the pain.001 writer is: it refuses what does
//! not fit, before writing anything, and never replaces a character on its
//! own. [DK 2.1] character set and text fields, slash rules (EPC230-15);
//! [DK 2.2.2.x] lengths; [DK 2.3.3] amounts; [DK 2.2.2.6] the debtor's
//! address.

use kontofux_fints_formats::charset::{self, CharacterSet};
use kontofux_fints_formats::pain008::{Account, Created, DirectDebit, Initiation, PostalAddress, Remittance};
use kontofux_fints_formats::{Decimal, WriteError};

use super::{
    CREDITOR_ID, b2b_one_off, core_first, created, creditor_id, debit_from, from_erika, initiation, invalid, mandate,
    outcome, outcome_with, swiss, with_debit, written, zurich,
};
use crate::support::{date, iban};

fn from_switzerland(address: Option<PostalAddress>, cents: i64) -> Initiation {
    let debtor = Account::new("Erika Mustermann", iban("CH9300762011623852957"));
    let debit = DirectDebit::new(debtor, Decimal::new(cents, 2).unwrap(), mandate("MANDAT-CH-1"));
    with_debit(match address {
        Some(address) => debit.with_debtor_address(address),
        None => debit,
    })
}

#[test]
fn the_german_characters_are_kept_in_names_and_refused_beyond() {
    // [DK 2.1]: umlauts, ß and & are permitted; "é" and "@" are not; the
    // writer refuses, it does not replace.
    assert_eq!(outcome(&debit_from("Jörg Weiß & Söhne")), Ok(()));
    assert_eq!(outcome(&debit_from("Café Muster")), invalid("Nm", 'é', 3));
    let remittance = from_erika().with_remittance(Remittance::Unstructured("info@muster".to_owned()));
    assert_eq!(outcome(&with_debit(remittance)), invalid("Ustrd", '@', 4));
}

#[test]
fn the_strict_policy_refuses_the_german_characters() {
    // The basic set only, where the caller chose it (`write_with`).
    assert_eq!(outcome_with(&debit_from("Jörg"), CharacterSet::Epc), invalid("Nm", 'ö', 1));
    assert_eq!(outcome_with(&debit_from("Joerg"), CharacterSet::Epc), Ok(()));
    assert_eq!(outcome_with(&b2b_one_off(), CharacterSet::Epc), invalid("Nm", 'ü', 1));
}

#[test]
fn every_name_is_checked() {
    // Creditor, ultimate creditor, debtor, ultimate debtor: [DK 2.2.2.4] to
    // [DK 2.2.2.6] "Name is restricted to 70 characters", [DK 2.1].
    let creditor = Account::new("Verein €", iban("DE89370400440532013000"));
    let initiation = Initiation::new("MSG-1", created(), creditor, creditor_id(CREDITOR_ID), date(2026, 12, 1))
        .with_debit(from_erika());
    assert_eq!(outcome(&initiation), invalid("Nm", '€', 7));
    assert_eq!(
        outcome(&core_first().with_ultimate_creditor("A".repeat(71))),
        Err(WriteError::Length { field: "Nm", max: 70 })
    );
    assert_eq!(outcome(&with_debit(from_erika().with_ultimate_debtor("Kind #2"))), invalid("Nm", '#', 5));
    assert_eq!(outcome(&debit_from(&"A".repeat(70))), Ok(()));
    assert_eq!(outcome(&debit_from(&"A".repeat(71))), Err(WriteError::Length { field: "Nm", max: 70 }));
}

#[test]
fn empty_and_blank_texts_are_refused() {
    // [DK 2.1] "Text Field Configuration": no empty or blank-only fields.
    assert_eq!(outcome(&debit_from("")), Err(WriteError::Length { field: "Nm", max: 70 }));
    assert_eq!(outcome(&debit_from("   ")), Err(WriteError::Length { field: "Nm", max: 70 }));
    let blank = from_erika().with_remittance(Remittance::Unstructured(" ".to_owned()));
    assert_eq!(outcome(&with_debit(blank)), Err(WriteError::Length { field: "Ustrd", max: 140 }));
}

#[test]
fn identifications_follow_the_slash_rules() {
    // [DK 2.1] footnote (EPC230-15): no leading or trailing "/", no "//".
    let message = initiation("/MSG-1").with_debit(from_erika());
    assert_eq!(outcome(&message), invalid("MsgId", '/', 0));
    assert_eq!(outcome(&with_debit(from_erika().with_end_to_end_id("RE//42"))), invalid("EndToEndId", '/', 3));
    let reference = from_erika().with_remittance(Remittance::CreditorReference("/RF185390".to_owned()));
    assert_eq!(outcome(&with_debit(reference)), invalid("Ref", '/', 0));
}

#[test]
fn a_transliteration_the_caller_chose_is_written_as_it_is() {
    let name = charset::convert("Nm", "Café Muster").unwrap().into_converted();
    assert!(written(&debit_from(&name), "pain.008.001.08").contains("<Nm>Cafe Muster</Nm>"));
}

#[test]
fn codes_are_four_upper_case_letters_or_digits() {
    // [DK 2.3.2]: purpose and category purpose codes from the ISO lists.
    assert_eq!(outcome(&with_debit(from_erika().with_purpose_code("rinp"))), Err(WriteError::Code { field: "Purp" }));
    assert_eq!(outcome(&core_first().with_category_purpose("SUP")), Err(WriteError::Code { field: "CtgyPurp" }));
}

#[test]
fn amounts_are_euro_cents_within_the_scheme() {
    // [DK 2.3.3]: 0.01 to 999 999 999.99, at most two decimal places;
    // [XSD GBIC_5] ActiveOrHistoricCurrencyAndAmount_SDD.
    let amount = |value: Decimal| {
        with_debit(DirectDebit::new(
            Account::new("Erika Mustermann", iban("DE17123456780000000001")),
            value,
            mandate("M-1"),
        ))
    };
    assert_eq!(outcome(&amount(Decimal::new(1, 2).unwrap())), Ok(()));
    assert_eq!(outcome(&amount(Decimal::new(99_999_999_999, 2).unwrap())), Ok(()));
    assert_eq!(outcome(&amount(Decimal::new(100_000_000_000, 2).unwrap())), Err(WriteError::Amount));
    assert_eq!(outcome(&amount(Decimal::ZERO)), Err(WriteError::Amount));
    assert_eq!(outcome(&amount(Decimal::new(-100, 2).unwrap())), Err(WriteError::Amount));
    assert_eq!(outcome(&amount(Decimal::new(1_001, 3).unwrap())), Err(WriteError::Amount));
    assert_eq!(outcome(&amount(Decimal::new(1_500, 3).unwrap())), Ok(()), "1.500 has two places");
}

#[test]
fn a_debtor_outside_the_eea_needs_an_address() {
    // [DK 2.2.2.6] Dbtr/PstlAdr: "The allocation of this element group is
    // mandatory for payments when the debtor's address is in a state beyond
    // the EU/EEA (i.e. if the payer's payment service provider is not
    // located in an EU/EEA country)", whatever the amount (FinTS names the
    // older limit of 1000 euro, [Messages C.10.2.5.4.1] "Gemäß GTVO …").
    assert_eq!(outcome(&from_switzerland(None, 3_000)), Err(WriteError::Missing { field: "PstlAdr" }));
    assert_eq!(outcome(&from_switzerland(None, 150_000)), Err(WriteError::Missing { field: "PstlAdr" }));
    assert_eq!(outcome(&from_switzerland(Some(zurich()), 3_000)), Ok(()));
    assert_eq!(outcome(&swiss()), Ok(()));
}

#[test]
fn a_debtor_outside_the_eea_needs_no_bic_from_the_writer() {
    // [EPC016-06 SDD Core Rulebook 2025 v1.0, 4.8.26 AT-D002], likewise
    // [EPC222-07 SDD B2B Rulebook 2025 v1.0, 4.8.26]: in the collection
    // from the creditor to its bank (DS-03) the debtor bank's BIC "has to
    // be provided only when the Creditor PSP explicitly requests the BIC of
    // the Debtor PSP whereby at least one of the two PSPs is located in a
    // non-EEA SEPA country or territory". Whether the creditor's bank asks
    // for it is its agreement with the creditor, which the writer cannot
    // know: a debtor in Switzerland without a BIC is written with the
    // debtor agent `NOTPROVIDED` [DK 2.2.2.6], and the BIC is the caller's
    // to give where the bank asks for it.
    let xml = written(&swiss(), "pain.008.001.08");
    assert!(
        xml.contains("<DbtrAgt>\n          <FinInstnId>\n            <Othr>\n              <Id>NOTPROVIDED</Id>"),
        "{xml}"
    );
}

#[test]
fn a_debtor_within_the_eea_needs_no_address_but_may_have_one() {
    // Germany, Austria (EU), Norway (EEA).
    for account in ["DE17123456780000000001", "AT611904300234573201", "NO9386011117947"] {
        let debit = DirectDebit::new(
            Account::new("Erika Mustermann", iban(account)),
            Decimal::new(100, 2).unwrap(),
            mandate("M-1"),
        );
        assert_eq!(outcome(&with_debit(debit.clone())), Ok(()), "{account}");
        assert_eq!(outcome(&with_debit(debit.with_debtor_address(PostalAddress::new("DE", "Berlin")))), Ok(()));
    }
}

#[test]
fn an_address_follows_the_rules_of_its_fields() {
    // [DK 2.2.2.10.1] TwnNm Max35Text, StrtNm Max70Text, BldgNb and PstCd
    // Max16Text; Ctry a country code; the texts in the chosen character set.
    let address = |address: PostalAddress| outcome(&from_switzerland(Some(address), 100));
    assert_eq!(address(PostalAddress::new("CH", "A".repeat(36))), Err(WriteError::Length { field: "TwnNm", max: 35 }));
    assert_eq!(
        address(PostalAddress::new("CH", "Zürich").with_post_code("1".repeat(17))),
        Err(WriteError::Length { field: "PstCd", max: 16 })
    );
    assert_eq!(
        address(PostalAddress::new("CH", "Zürich").with_street("S".repeat(71), None)),
        Err(WriteError::Length { field: "StrtNm", max: 70 })
    );
    assert_eq!(
        address(PostalAddress::new("CH", "Zürich").with_street("Weg", Some("1".repeat(17)))),
        Err(WriteError::Length { field: "BldgNb", max: 16 })
    );
    assert_eq!(address(PostalAddress::new("ch", "Zürich")), Err(WriteError::Code { field: "Ctry" }));
    assert_eq!(address(PostalAddress::new("CHE", "Zürich")), Err(WriteError::Code { field: "Ctry" }));
    // Positions count characters from zero (`charset::InvalidCharacter`):
    // G e n è, so 'è' is at 3.
    assert_eq!(address(PostalAddress::new("CH", "Genève")), invalid("TwnNm", 'è', 3));
}

#[test]
fn the_address_lines_of_the_older_schema_have_at_most_70_characters() {
    // [XSD pain.008.001.02_GBIC_3] PostalAddressSEPA/AdrLine Max70Text.
    let street = "S".repeat(68);
    let long =
        from_switzerland(Some(PostalAddress::new("CH", "Zürich").with_street(street, Some("12".to_owned()))), 100);
    let written = super::write(&long, "pain.008.001.02");
    assert_eq!(written, Err(WriteError::Length { field: "AdrLine", max: 70 }));
}

#[test]
fn a_document_without_a_debit_is_refused() {
    assert_eq!(outcome(&initiation("MSG-1")), Err(WriteError::Empty));
}

#[test]
fn an_invalid_creation_time_is_refused() {
    let late = Created { hour: 24, ..created() };
    let initiation = Initiation::new("MSG-1", late, super::creditor(), creditor_id(CREDITOR_ID), date(2026, 12, 1))
        .with_debit(from_erika());
    assert_eq!(outcome(&initiation), Err(WriteError::InvalidTime));
}

#[test]
fn personal_data_is_not_printed() {
    let debug = format!("{:?}", swiss());
    for personal in ["Mustermann", "Zürich", "Bahnhof", "Kursgebuehr", "2385"] {
        assert!(!debug.contains(personal), "{personal} in {debug}");
    }
    assert!(debug.contains("CH"), "{debug}");
}
