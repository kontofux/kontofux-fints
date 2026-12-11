//! The structured field `:86:` of German banks: [DK 8.2.4], [DK 8.2.6],
//! [DK 8.2.7].

use super::{details, entry, only, read, read_bytes};
use crate::support::{iban, variant};

/// Direct debits with long remittance, a return with its amounts.
const SEPA_DETAILS: &str = "mt940/sepa_details.sta";

#[test]
fn the_business_transaction_code_booking_text_and_prima_nota_are_read() {
    // [DK 8.2.4]: transaction code (3 digits, [DK 8.2.6]), ?00 posting
    // text, ?10 journal number.
    let statement = only("mt940/statement.sta");
    let credit = entry(&statement, 0);
    assert_eq!(details(credit).code().gvc(), Some(166));
    assert_eq!(credit.code().booking_text(), Some("SEPA-GUTSCHRIFT"));
    assert_eq!(details(credit).code().prima_nota(), Some("9310"));
    assert_eq!(details(entry(&statement, 1)).code().gvc(), Some(105));
}

#[test]
fn the_counterparty_comes_from_subfields_30_to_33() {
    // [DK 8.2.4]: ?30 BIC of payer/payee, ?31 IBAN, ?32 and ?33 name.
    let statement = only("mt940/statement.sta");
    let payer = details(entry(&statement, 0)).counterparty().unwrap();
    assert_eq!(payer.bic().map(|bic| bic.as_str()), Some("BANKDEFFXXX"));
    assert_eq!(payer.iban(), Some(&iban("DE17123456780000000001")));
    assert_eq!(payer.name(), Some("Erika Mustermann"));
}

#[test]
fn a_name_continues_from_subfield_32_into_33() {
    // [DK 8.2.4]: ?32-?33 name, two subfields of 27 characters.
    let statement = only("mt940/statement.sta");
    let creditor = details(entry(&statement, 1)).counterparty().unwrap();
    assert_eq!(creditor.name(), Some("Muster Versicherung Aktiengesellschaft"));
}

#[test]
fn a_domestic_counterparty_has_bank_code_and_account_number() {
    // [DK 8.2.4]: ?30 German bank code, ?31 German account number (outside
    // SEPA).
    let document =
        variant("mt940/statement.sta", "?30BANKDEFFXXX\r\n?31DE17123456780000000001", "?3012345678\r\n?310000012345");
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let payer = details(entry(&statement, 0)).counterparty().unwrap();
    assert_eq!((payer.bank_code(), payer.account_number()), (Some("12345678"), Some("0000012345")));
    assert_eq!((payer.iban(), payer.bic()), (None, None));
}

#[test]
fn sepa_keywords_give_the_references_of_a_direct_debit() {
    // [DK 8.2.4] subfields 20-29: EREF+ end-to-end reference, MREF+
    // mandate reference, CRED+ creditor identifier.
    let statement = only("mt940/statement.sta");
    let references = details(entry(&statement, 1)).references();
    assert_eq!(references.end_to_end_id(), Some("VERS-2026-11"));
    assert_eq!(references.mandate_id(), Some("M-0815"));
    assert_eq!(references.creditor_id(), Some("DE98ZZZ09999999999"));
}

#[test]
fn kref_is_the_reference_of_the_submitting_customer() {
    // [DK 8.2.4]: KREF+ "Reference of the submitting customer"; [DK 8.2.2]
    // :61: customer reference "KREF+": "the reference number is specified
    // in Tag :86:".
    let statements = read("mt940/two_days.sta").value;
    let references = details(entry(&statements[0], 0)).references();
    assert_eq!(references.payment_information_id(), Some("PMTINF-0001"));
    assert_eq!(references.end_to_end_id(), Some("INV-77"));
}

#[test]
fn the_remittance_text_continues_over_subfields_without_anything_added() {
    // [DK 8.2.4] subfields 20-29: "If the length is exceeded, the
    // information is continued in the following subfield without repeating
    // the identifier."
    let statement = only("mt940/statement.sta");
    assert_eq!(details(entry(&statement, 0)).remittance().unstructured(), ["Rechnung 2026-0042 vom 10.11.2026"]);
    assert_eq!(details(entry(&statement, 1)).remittance().unstructured(), ["Beitrag November 2026"]);
}

#[test]
fn a_line_break_inside_a_subfield_is_not_part_of_it() {
    // [DK 8.2.2] :86: "The lines are separated by <CR><LF>": line ends
    // within the 6 x 65 characters are not content. The vector breaks the
    // IBAN of the fourth entry across two lines.
    let statement = only("mt940/statement.sta");
    let payee = details(entry(&statement, 3)).counterparty().unwrap();
    assert_eq!(payee.iban(), Some(&iban("DE17123456780000000001")));
}

#[test]
fn abwa_is_the_ultimate_party_of_the_counterparty() {
    // [DK 8.2.4]: ABWA+ "payee's / creditor's reference party (in the case
    // of a direct debit)".
    let statement = only("mt940/statement.sta");
    let creditor = details(entry(&statement, 1)).counterparty().unwrap();
    assert_eq!(creditor.ultimate_name(), Some("Muster Holding"));
}

#[test]
fn notprovided_is_no_end_to_end_reference() {
    // [DK 8.2.4]: EREF+ "NOTPROVIDED will not be entered"; where a bank
    // does, the reference is absent.
    let page = &read("mt940/pages.sta").value[1];
    assert_eq!(details(entry(page, 0)).references().end_to_end_id(), None);
    assert_eq!(details(entry(page, 0)).remittance().unstructured(), ["Miete Dezember"]);
}

#[test]
fn the_text_key_extension_comes_from_subfield_34() {
    // [DK 8.2.4] ?34 text key addition; [DK 8.2.7.1]: for GVC 159 and 181
    // the SEPA reason as a number (901 is AC01, 912 is MD06).
    let statement = only("mt940/statement.sta");
    assert_eq!(details(entry(&statement, 2)).code().text_key_extension(), Some(912));
    assert_eq!(details(entry(&statement, 3)).code().text_key_extension(), Some(901));
    assert_eq!(details(entry(&statement, 0)).code().text_key_extension(), None);
}

#[test]
fn remittance_subfields_without_keywords_are_one_piece_each() {
    // [DK 8.2.4] subfields 20-29 outside SEPA: free text, one subfield per
    // piece.
    let page = &read("mt940/pages.sta").value[0];
    let deposit = details(entry(page, 0));
    assert_eq!(deposit.code().gvc(), Some(82));
    assert_eq!(deposit.remittance().unstructured(), ["Einzahlung Filiale", "Hauptstrasse 1"]);
}

#[test]
fn an_unstructured_field_86_is_kept_line_by_line() {
    // [DK 8.2.4] footnote 50: the structured assignment is optional; a
    // field without it is narrative (6 lines of 65 characters).
    let statement = only("mt940/unstructured.sta");
    let standing_order = details(entry(&statement, 0));
    assert_eq!(standing_order.remittance().unstructured(), ["Dauerauftrag Hausverwaltung", "Stellplatz 7"]);
    assert_eq!(standing_order.code().gvc(), None);
    assert_eq!(standing_order.code().swift(), Some("NSTO"));
}

#[test]
fn field_86_after_the_closing_balance_is_about_the_statement() {
    // [DK 8.2.2]: the :86: after :62a:/:64:/:65: carries "only unstructured
    // information"; "Information on individual transactions must not be
    // filled in": it belongs to no entry.
    let statement = only("mt940/statement.sta");
    assert_eq!(statement.additional_information(), Some("Kontoauszug 42 Blatt 1"));
    let last = details(entry(&statement, 3));
    assert!(last.remittance().unstructured().iter().all(|piece| !piece.contains("Kontoauszug")));
}

#[test]
fn the_remittance_continues_from_subfield_29_into_60() {
    // [DK 8.2.4] subfields 60-63: "Continuation of ?20 to ?29".
    let statement = only(SEPA_DETAILS);
    assert_eq!(
        details(entry(&statement, 0)).remittance().unstructured(),
        ["Mitgliedsbeitrag 2027 fuer Sportverein Musterstadt e.V., Abteilung Leichtathletik und Schwimmen, \
             inklusive Hallennutzung und Versicherung gemaess Satzung, Paragraph 7 Absatz 2 in der Fassung vom 1. \
             Januar 2026"]
    );
}

#[test]
fn abwe_of_a_charged_direct_debit_is_the_owner_s_reference_party() {
    // [DK 8.2.4]: ABWE+ (the payee's reference party of a credit transfer,
    // the payer's of a direct debit) starts a subfield of its own.
    let statement = only(SEPA_DETAILS);
    let debit = details(entry(&statement, 0));
    assert!(debit.remittance().unstructured().iter().all(|piece| !piece.contains("Erika")));
    assert_eq!(debit.counterparty().and_then(|party| party.ultimate_name()), None);
    assert_eq!(debit.own_party().and_then(|party| party.ultimate_name()), Some("Erika Mustermann"));
}

#[test]
fn coam_and_oamt_of_a_return_are_recognised_and_not_part_of_the_remittance() {
    // [DK 8.2.4]: COAM+ compensation amount, OAMT+ original amount of a
    // returned direct debit, before SVWZ+; [DK 8.2.4] footnote 52: SVWZ+ of
    // an R-transaction starts with RETURN; [DK 8.2.7.1]: 902 is AC04.
    let statement = only(SEPA_DETAILS);
    let returned = details(entry(&statement, 1));
    assert_eq!(returned.remittance().unstructured(), ["RETURN AC04"]);
    assert_eq!(returned.references().end_to_end_id(), Some("ABO-2026-11-0007"));
    assert_eq!(returned.references().creditor_id(), Some("DE98ZZZ09999999999"));
    assert_eq!((returned.code().gvc(), returned.code().text_key_extension()), (Some(109), Some(902)));
}

#[test]
fn the_sequence_type_of_a_recurrent_direct_debit_is_992() {
    // [DK 8.2.7.2]: GVC 104 and 105, 992 RCUR.
    let statement = only(SEPA_DETAILS);
    assert_eq!(details(entry(&statement, 0)).code().text_key_extension(), Some(992));
}

/// The ultimate party of the counterparty of the first entry of `document`.
fn ultimate_of_first(document: &[u8]) -> Option<String> {
    let statement = read_bytes(document).unwrap().value.remove(0);
    details(entry(&statement, 0)).counterparty().and_then(|party| party.ultimate_name().map(str::to_owned))
}

#[test]
fn abwe_of_an_outgoing_transfer_is_the_payee_s_ultimate_party() {
    // [DK 8.2.4]: ABWE+ "payee's/creditor's reference party (in the case of
    // a credit transfer (CT-AT28)"; the payee is the counterparty of a
    // transfer the account owner sent (GVC 116, a debit).
    let document = variant("mt940/two_days.sta", "?22SVWZ+Rechnung 77", "?22SVWZ+Rechnung 77?23ABWE+Muster Tochter");
    assert_eq!(ultimate_of_first(&document).as_deref(), Some("Muster Tochter"));
    let statement = read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(details(entry(&statement, 0)).remittance().unstructured(), ["Rechnung 77"]);
}

#[test]
fn abwa_of_an_outgoing_transfer_is_the_owner_s() {
    // [DK 8.2.4]: ABWA+ "payer's/debtor's reference party (in the case of a
    // credit transfer (CT-AT08)": the account owner's side.
    let document = variant("mt940/two_days.sta", "?22SVWZ+Rechnung 77", "?22SVWZ+Rechnung 77?23ABWA+Max Holding");
    assert_eq!(ultimate_of_first(&document), None);
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let own = details(entry(&statement, 0)).own_party();
    assert_eq!(own.and_then(|party| party.ultimate_name()), Some("Max Holding"));
}

#[test]
fn abwa_of_a_received_transfer_is_the_payer_s_ultimate_party() {
    // [DK 8.2.4]: ABWA+ of a credit transfer, received (GVC 166, a credit):
    // the payer is the counterparty.
    let document = variant(
        "mt940/statement.sta",
        "?22 10.11.2026?30BANKDEFFXXX",
        "?22 10.11.2026?23ABWA+Muster Holding?30BANKDEFFXXX",
    );
    assert_eq!(ultimate_of_first(&document).as_deref(), Some("Muster Holding"));
}

#[test]
fn abwe_of_a_returned_direct_debit_is_the_debtor_s_ultimate_party() {
    // [DK 8.2.4] footnote 53: "In the case of R-transactions, these
    // statements always refer to the original transaction": the return of a
    // direct debit the owner collected (GVC 109, [DK 8.2.6]) names the
    // debtor's reference party with ABWE+ (DD-AT15).
    let document = variant("mt940/sepa_details.sta", "?25SVWZ+RETURN AC04", "?25SVWZ+RETURN AC04?26ABWE+Erika Tochter");
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let debtor = details(entry(&statement, 1)).counterparty().unwrap();
    assert_eq!(debtor.ultimate_name(), Some("Erika Tochter"));
    assert_eq!(details(entry(&statement, 1)).remittance().unstructured(), ["RETURN AC04"]);
}
