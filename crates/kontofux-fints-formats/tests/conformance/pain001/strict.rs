//! The writer is strict: it refuses what does not fit, before writing
//! anything, and never replaces a character on its own.
//! [DK 2.1] character set (with the default policy, see `charset.rs`),
//! slash rules (EPC230-15), text fields; [DK 2.2.1.x] lengths; [DK 2.3.3]
//! amounts.

use kontofux_fints_formats::charset;
use kontofux_fints_formats::pain001::{Account, CreditTransfer, Initiation, Remittance};
use kontofux_fints_formats::{Decimal, WriteError};

use super::{created, debtor, invalid, outcome, single, to_erika, transfer_to, with_transfer, written};
use crate::support::iban;

#[test]
fn a_character_outside_the_character_set_is_refused_not_replaced() {
    // [DK 2.1] "Character Set": the permitted characters; "é" and "@" are
    // not among them, nor among the additional German ones.
    assert_eq!(outcome(&transfer_to("Café Muster")), invalid("Nm", 'é', 3));
    let remittance = to_erika().with_remittance(Remittance::Unstructured("info@muster".to_owned()));
    assert_eq!(outcome(&with_transfer(remittance)), invalid("Ustrd", '@', 4));
}

#[test]
fn the_debtor_s_name_is_checked_like_the_creditor_s() {
    let debtor = Account::new("Max Mustermann €", iban("DE89370400440532013000"));
    let initiation = Initiation::new("MSG-1", created(), debtor).with_transfer(to_erika());
    assert_eq!(outcome(&initiation), invalid("Nm", '€', 15));
}

#[test]
fn a_text_the_caller_transliterated_is_written_as_it_is() {
    // The conversion is the application's explicit decision
    // (`charset::convert`), never the writer's.
    let name = charset::convert("Nm", "Café Muster").unwrap().into_converted();
    assert_eq!(name, "Cafe Muster");
    assert!(written(&transfer_to(&name), "pain.001.001.09").contains("<Nm>Cafe Muster</Nm>"));
}

#[test]
fn identifications_must_not_start_or_end_with_a_slash_or_contain_two() {
    // [DK 2.1] footnote 8 (EPC230-15): "references, identifications and
    // identifiers are not allowed either to start or to end with a slash
    // „/“ or to contain a double slash „//“".
    let message = Initiation::new("/MSG-1", created(), debtor()).with_transfer(to_erika());
    assert_eq!(outcome(&message), invalid("MsgId", '/', 0));
    assert_eq!(outcome(&with_transfer(to_erika().with_end_to_end_id("RE//42"))), invalid("EndToEndId", '/', 3));
    assert_eq!(outcome(&with_transfer(to_erika().with_end_to_end_id("RE-42/"))), invalid("EndToEndId", '/', 5));
    // A single slash is fine (not in an ISO 11649 reference, whose check
    // digits the writer checks as well, see below).
    let reference = to_erika().with_remittance(Remittance::CreditorReference("INV-2026/42".to_owned()));
    assert_eq!(outcome(&with_transfer(reference)), Ok(()));
    let reference = to_erika().with_remittance(Remittance::CreditorReference("/RF185390".to_owned()));
    assert_eq!(outcome(&with_transfer(reference)), invalid("Ref", '/', 0));
}

#[test]
fn names_have_at_most_70_characters() {
    // [DK 2.2.1.5], [DK 2.2.1.6]: Max140Text, "Name is restricted to 70
    // characters".
    assert_eq!(outcome(&transfer_to(&"A".repeat(70))), Ok(()));
    assert_eq!(outcome(&transfer_to(&"A".repeat(71))), Err(WriteError::Length { field: "Nm", max: 70 }));
}

#[test]
fn a_name_must_not_be_empty_or_only_blanks() {
    // [DK 2.1] "Text Field Configuration": text fields "must not be filled
    // exclusively with blank spaces".
    assert_eq!(outcome(&transfer_to("")), Err(WriteError::Length { field: "Nm", max: 70 }));
    assert_eq!(outcome(&transfer_to("   ")), Err(WriteError::Length { field: "Nm", max: 70 }));
}

#[test]
fn unstructured_remittance_has_at_most_140_characters() {
    // [DK 2.2.1.7] Ustrd: Max140Text.
    let long = |length: usize| to_erika().with_remittance(Remittance::Unstructured("x".repeat(length)));
    assert_eq!(outcome(&with_transfer(long(140))), Ok(()));
    assert_eq!(outcome(&with_transfer(long(141))), Err(WriteError::Length { field: "Ustrd", max: 140 }));
}

#[test]
fn identifications_and_references_have_at_most_35_characters() {
    // [DK 2.2.1.3] MsgId, [DK 2.2.1.6] EndToEndId, [DK 2.2.1.7]
    // CdtrRefInf/Ref: Max35Text.
    let message = Initiation::new("M".repeat(36), created(), debtor()).with_transfer(to_erika());
    assert_eq!(outcome(&message), Err(WriteError::Length { field: "MsgId", max: 35 }));
    let id = to_erika().with_end_to_end_id("E".repeat(36));
    assert_eq!(outcome(&with_transfer(id)), Err(WriteError::Length { field: "EndToEndId", max: 35 }));
    assert_eq!(outcome(&with_transfer(to_erika().with_end_to_end_id("E".repeat(35)))), Ok(()));
    let reference = to_erika().with_remittance(Remittance::CreditorReference("R".repeat(36)));
    assert_eq!(outcome(&with_transfer(reference)), Err(WriteError::Length { field: "Ref", max: 35 }));
}

#[test]
fn purpose_codes_are_four_upper_case_letters_or_digits() {
    // [DK 2.2.1.6] Purp/Cd, [DK 2.2.1.5] CtgyPurp/Cd: codes of the external
    // ISO 20022 code lists ([DK 2.3.2]).
    let purpose = |code: &str| outcome(&with_transfer(to_erika().with_purpose_code(code)));
    assert_eq!(purpose("SALA"), Ok(()));
    for code in ["SAL", "SALAR", "sala", "SA A"] {
        assert_eq!(purpose(code), Err(WriteError::Code { field: "Purp" }), "{code}");
    }
    let category = single().with_category_purpose("SAL");
    assert_eq!(outcome(&category), Err(WriteError::Code { field: "CtgyPurp" }));
}

#[test]
fn amounts_lie_between_one_cent_and_999_999_999_euro_99() {
    // [DK 2.3.3] ActiveOrHistoricCurrencyAndAmount_SCT_SCTinst: two
    // fraction digits, minimum 0.01, maximum 999999999.99.
    let amount = |value: Decimal| outcome(&with_transfer(CreditTransfer::new(to_erika().creditor().clone(), value)));
    assert_eq!(amount(Decimal::new(1, 2).unwrap()), Ok(()));
    assert_eq!(amount(Decimal::new(99_999_999_999, 2).unwrap()), Ok(()));
    assert_eq!(amount(Decimal::ZERO), Err(WriteError::Amount));
    assert_eq!(amount(Decimal::new(-100, 2).unwrap()), Err(WriteError::Amount));
    assert_eq!(amount(Decimal::new(100_000_000_000, 2).unwrap()), Err(WriteError::Amount));
    assert_eq!(amount(Decimal::new(1, 3).unwrap()), Err(WriteError::Amount));
}

#[test]
fn an_amount_with_more_places_but_no_fraction_of_a_cent_is_written_with_two() {
    // [DK 2.3.3]: two fraction digits; 1.500 is 1.50.
    let transfer = CreditTransfer::new(to_erika().creditor().clone(), Decimal::new(1_500, 3).unwrap());
    let xml = written(&with_transfer(transfer), "pain.001.001.09");
    assert!(xml.contains("<InstdAmt Ccy=\"EUR\">1.50</InstdAmt>"), "{xml}");
    assert!(xml.contains("<CtrlSum>1.50</CtrlSum>"), "{xml}");
}

#[test]
fn every_amount_of_a_batch_and_their_sum_are_written_exactly() {
    // [DK 2.3.3] two fraction digits, a point as separator; [DK 2.2.1]
    // `CtrlSum` is the total of all individual amounts. The amounts as an
    // application enters them: with fewer, the same or more places.
    let amounts = [
        (Decimal::new(1, 2).unwrap(), "0.01"),
        (Decimal::new(10, 2).unwrap(), "0.10"),
        (Decimal::new(1, 0).unwrap(), "1.00"),
        (Decimal::new(125, 1).unwrap(), "12.50"),
        (Decimal::new(1_500, 3).unwrap(), "1.50"),
        (Decimal::new(99_999_999_999, 2).unwrap(), "999999999.99"),
    ];
    let mut batch = Initiation::new("MSG-1", created(), debtor());
    for (amount, _) in amounts {
        batch = batch.with_transfer(CreditTransfer::new(to_erika().creditor().clone(), amount));
    }
    for schema in ["pain.001.001.03", "pain.001.001.09"] {
        let xml = written(&batch, schema);
        let written: Vec<&str> = xml
            .split("<InstdAmt Ccy=\"EUR\">")
            .skip(1)
            .filter_map(|rest| rest.split_once("</InstdAmt>").map(|(value, _)| value))
            .collect();
        let expected: Vec<&str> = amounts.iter().map(|(_, text)| *text).collect();
        assert_eq!(written, expected, "{schema}");
        assert_eq!(xml.matches("<CtrlSum>1000000015.10</CtrlSum>").count(), 2, "{schema}: {xml}");
        assert_eq!(xml.matches("<NbOfTxs>6</NbOfTxs>").count(), 2, "{schema}");
    }
}

#[test]
fn nothing_is_written_when_one_amount_of_a_batch_is_refused() {
    // [DK 2.3.3] each amount on its own: one refused amount refuses the
    // document, whatever the sum.
    for refused in [Decimal::ZERO, Decimal::new(-1, 2).unwrap(), Decimal::new(1, 3).unwrap()] {
        let batch = single().with_transfer(CreditTransfer::new(to_erika().creditor().clone(), refused));
        assert_eq!(outcome(&batch), Err(WriteError::Amount), "{refused}");
    }
}

#[test]
fn nothing_is_written_when_one_transfer_of_a_batch_is_refused() {
    let initiation = single().with_transfer(to_erika().with_end_to_end_id("RE//42"));
    assert!(matches!(outcome(&initiation), Err(WriteError::InvalidCharacter { field: "EndToEndId", .. })));
}

#[test]
fn an_instant_transfer_is_refused_in_the_schema_that_has_no_local_instrument() {
    // `PaymentTypeInformationSCT1` of pain.001.003.03 (DFÜ agreement
    // appendix 3, version 2.7) has `InstrPrty`, `SvcLvl`, `CtgyPurp` only.
    let instant = super::instant();
    assert_eq!(
        super::write(&instant, "pain.001.003.03").map(|_| ()),
        Err(WriteError::NotAllowed { field: "PmtTpInf/LclInstrm" })
    );
    for schema in ["pain.001.001.09", "pain.001.001.03"] {
        crate::support::xsd::validate(schema, super::written(&instant, schema).as_bytes());
    }
}

#[test]
fn an_rf_creditor_reference_with_wrong_check_digits_is_refused() {
    // ISO 11649, check digits by ISO 7064 mod 97.
    let wrong = to_erika().with_remittance(Remittance::CreditorReference("RF19539007547034".to_owned()));
    assert_eq!(outcome(&with_transfer(wrong)), Err(WriteError::Code { field: "Ref" }));
}
