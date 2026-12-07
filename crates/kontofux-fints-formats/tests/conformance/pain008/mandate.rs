//! The mandate ([DK 2.2.2.7]) and its amendments ([DK 2.2.2.8]).

use kontofux_fints_formats::WriteError;
use kontofux_fints_formats::pain008::{Amendment, DirectDebit, OriginalDebtorAccount};
use kontofux_fints_formats::{Decimal, pain008::Account};

use super::{creditor_id, from_erika, invalid, mandate, outcome, with_debit, written};
use crate::support::{date, iban};

fn erika_under(mandate: kontofux_fints_formats::pain008::Mandate) -> DirectDebit {
    DirectDebit::new(
        Account::new("Erika Mustermann", iban("DE17123456780000000001")),
        Decimal::new(100, 2).unwrap(),
        mandate,
    )
}

#[test]
fn the_mandate_identification_is_an_identification() {
    // [DK 2.2.2.7] MndtId: "The allowed character set for this Id is
    // restricted/checked ... by a pattern" ([DK 2.3.1]); at most 35.
    assert_eq!(outcome(&with_debit(erika_under(mandate("MANDAT 2026/001")))), Ok(()));
    assert_eq!(outcome(&with_debit(erika_under(mandate("MANDAT-Ä")))), invalid("MndtId", 'Ä', 7));
    assert_eq!(
        outcome(&with_debit(erika_under(mandate(&"M".repeat(36))))),
        Err(WriteError::Length { field: "MndtId", max: 35 })
    );
    assert_eq!(outcome(&with_debit(erika_under(mandate("//M")))), invalid("MndtId", '/', 0));
}

#[test]
fn a_blank_in_the_mandate_identification_is_kept() {
    // [DK 2.2.2] "Mandate ID": "The blank character is permitted for
    // mandate IDs"; the identification is written as given.
    let xml = written(&with_debit(erika_under(mandate("123aaa 45678"))), "pain.008.001.08");
    assert!(xml.contains("<MndtId>123aaa 45678</MndtId>"), "{xml}");
}

#[test]
fn the_date_of_signature_is_written_as_an_iso_date() {
    // [DK 2.2.2.7] DtOfSgntr ISODate.
    let signed = kontofux_fints_formats::pain008::Mandate::new("M-1", date(2024, 2, 29));
    let xml = written(&with_debit(erika_under(signed)), "pain.008.001.08");
    assert!(xml.contains("<DtOfSgntr>2024-02-29</DtOfSgntr>"), "{xml}");
}

#[test]
fn an_amendment_must_name_a_change() {
    // [DK 2.2.2.7] AmdmntInfDtls "Mandatory if AmendmentIndicator = True":
    // an amendment without any original value has nothing to say.
    let empty = mandate("M-1").with_amendment(Amendment::new());
    assert_eq!(outcome(&with_debit(erika_under(empty))), Err(WriteError::Missing { field: "AmdmntInfDtls" }));
}

#[test]
fn an_amendment_of_the_mandate_identification_alone() {
    // [DK 2.2.2.8] OrgnlMndtId "Mandatory if changes occur in
    // MandateIdentification, otherwise not to be used".
    let amended = mandate("M-NEU").with_amendment(Amendment::new().with_original_mandate_id("M-ALT"));
    let xml = written(&with_debit(erika_under(amended)), "pain.008.001.08");
    assert!(
        xml.contains("<AmdmntInd>true</AmdmntInd>\n            <AmdmntInfDtls>\n              <OrgnlMndtId>M-ALT</OrgnlMndtId>\n            </AmdmntInfDtls>\n"),
        "{xml}"
    );
    assert!(!xml.contains("OrgnlCdtrSchmeId") && !xml.contains("OrgnlDbtrAcct"), "{xml}");
}

#[test]
fn the_original_mandate_identification_is_an_identification() {
    let amended = mandate("M-NEU").with_amendment(Amendment::new().with_original_mandate_id("M-ÄLT"));
    assert_eq!(outcome(&with_debit(erika_under(amended))), invalid("OrgnlMndtId", 'Ä', 2));
}

#[test]
fn an_amendment_of_the_creditor_identifier_alone_has_no_name() {
    // [DK 2.2.2.8] OrgnlCdtrSchmeId: the name only "If this original name
    // is allocated".
    let amended =
        mandate("M-1").with_amendment(Amendment::new().with_original_creditor_id(creditor_id("DE09ZZZ00000000001")));
    let xml = written(&with_debit(erika_under(amended)), "pain.008.001.08");
    assert!(xml.contains("<OrgnlCdtrSchmeId>\n                <Id>\n"), "{xml}");
    assert!(xml.contains("<Id>DE09ZZZ00000000001</Id>"), "{xml}");
}

#[test]
fn the_original_creditor_name_is_checked_like_a_name() {
    // [DK 2.2.2.8] OrgnlCdtrSchmeId/Nm: "Name is restricted to 70
    // characters"; [DK 2.1] the character set.
    let long = mandate("M-1").with_amendment(Amendment::new().with_original_creditor_name("A".repeat(71)));
    assert_eq!(outcome(&with_debit(erika_under(long))), Err(WriteError::Length { field: "Nm", max: 70 }));
    let foreign = mandate("M-1").with_amendment(Amendment::new().with_original_creditor_name("Café"));
    assert_eq!(outcome(&with_debit(erika_under(foreign))), invalid("Nm", 'é', 3));
}

#[test]
fn an_account_at_another_bank_is_the_code_smnda() {
    // [DK 2.2.2.8] OrgnlDbtrAcct/Id/Othr/Id: "Permitted code: SMNDA (Same
    // Mandate New Debtor Account)"; SeqTp is free in that case ([DK
    // 2.2.2.5] SeqTp, note on mandate modifications).
    let amended =
        mandate("M-1").with_amendment(Amendment::new().with_original_debtor_account(OriginalDebtorAccount::OtherBank));
    let first = super::initiation("MSG-1")
        .with_sequence(kontofux_fints_formats::pain008::SequenceType::Recurring)
        .with_debit(erika_under(amended));
    let xml = written(&first, "pain.008.001.08");
    assert!(xml.contains("<Othr>\n                    <Id>SMNDA</Id>\n"), "{xml}");
}

#[test]
fn every_amendment_is_written_in_the_older_schema_too() {
    // pain.008.001.02 (GBIC 3) has the same amendment elements.
    crate::support::xsd::validate("pain.008.001.02", written(&super::amended(), "pain.008.001.02").as_bytes());
}

#[test]
fn a_debit_keeps_its_mandate() {
    let debit = from_erika();
    assert_eq!((debit.mandate().id(), debit.mandate().signed()), ("MANDAT-2026-001", date(2026, 1, 15)));
    assert!(debit.mandate().amendment().is_none());
}
