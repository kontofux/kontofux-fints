//! Messages, pages, separators and line ends, and what is tolerated:
//! [DK 8.1], [DK 8.2.1], [DK 8.2.2]; the tolerance rules of the reader's
//! contract (`kontofux_fints_formats::mt940`, "Tolerance").

use kontofux_fints_formats::{BalanceKind, DiagnosticKind, Location, ReadError};

use super::{details, entry, read, read_bytes};
use crate::support::{date, eur, has, has_at, variant, vector};

/// Where the reader refused `document` as malformed.
fn refused(document: &[u8]) -> Location {
    match read_bytes(document) {
        Err(ReadError::Malformed(location)) => location,
        other => panic!("not refused as malformed: {other:?}"),
    }
}

#[test]
fn a_document_that_follows_the_rules_is_read_without_diagnostics() {
    assert!(read("mt940/statement.sta").is_clean());
    assert!(read("mt940/two_days.sta").is_clean());
    assert!(read("mt940/pages.sta").is_clean());
    assert!(read("mt940/sepa_details.sta").is_clean());
}

#[test]
fn each_message_of_a_document_is_one_statement() {
    // [Messages D "Gebuchte Umsätze"]: one MT940 per booking day, several
    // in one data element, each ended by <CR><LF><-> ([DK 8.1] rule 5).
    let statements = read("mt940/two_days.sta").value;
    let numbers: Vec<_> = statements.iter().map(|statement| statement.sequence()).collect();
    assert_eq!(numbers, [Some("43/1"), Some("44/1")]);
    assert_eq!(statements[0].balance(BalanceKind::Closing).unwrap().amount(), eur(113_457));
    assert_eq!(statements[1].balance(BalanceKind::Opening).unwrap().amount(), eur(113_457));
    assert_eq!(entry(&statements[1], 0).booking_date(), Some(date(2026, 11, 20)));
}

#[test]
fn a_statement_over_two_pages_is_one_statement_per_page_with_interim_balances() {
    // [DK 8.2.2] :28C: sheet number; :60M:/:62M: "with interim balance";
    // [Messages D "Gebuchte Umsätze"]: interim balances "z.B. bei Wechsel
    // der Auszugsnummer".
    let pages = read("mt940/pages.sta").value;
    let numbers: Vec<_> = pages.iter().map(|page| page.sequence()).collect();
    assert_eq!(numbers, [Some("45/1"), Some("45/2")]);
    let kinds = |index: usize| pages[index].balances().iter().map(|balance| balance.kind()).collect::<Vec<_>>();
    // The opening and the closing balance of a page are told
    // apart without relying on their order.
    assert_eq!(kinds(0), [BalanceKind::Opening, BalanceKind::InterimClosing]);
    assert_eq!(kinds(1), [BalanceKind::InterimOpening, BalanceKind::Closing]);
    assert_eq!(pages[1].balances()[0].amount(), eur(118_457));
}

#[test]
fn line_feeds_alone_are_tolerated_and_reported() {
    // [DK 8.1] rule 4: tags are separated by <CR><LF>.
    let original = read("mt940/statement.sta").value;
    let text = String::from_utf8(vector("mt940/statement.sta")).unwrap().replace("\r\n", "\n");
    let tolerated = read_bytes(text.as_bytes()).unwrap();
    assert_eq!(tolerated.value, original);
    assert!(has(&tolerated.diagnostics, DiagnosticKind::Structure));
}

#[test]
fn the_at_signs_of_older_servers_are_tolerated_as_line_ends_and_reported() {
    // Older FinTS servers separate lines with `@@` instead of <CR><LF>
    // (reader contract, "Tolerance").
    let original = read("mt940/statement.sta").value;
    let text = String::from_utf8(vector("mt940/statement.sta")).unwrap().replace("\r\n", "@@");
    let tolerated = read_bytes(text.as_bytes()).unwrap();
    assert_eq!(tolerated.value, original);
    assert!(has(&tolerated.diagnostics, DiagnosticKind::Structure));
}

#[test]
fn a_missing_end_marker_after_the_last_message_is_tolerated_and_reported() {
    // [DK 8.1] rule 5: a message is terminated with <CR><LF><->.
    let original = read("mt940/statement.sta").value;
    let document = variant("mt940/statement.sta", "\r\n-\r\n", "\r\n");
    let tolerated = read_bytes(&document).unwrap();
    assert_eq!(tolerated.value, original);
    assert!(has(&tolerated.diagnostics, DiagnosticKind::Structure));
}

#[test]
fn a_document_without_the_leading_line_end_reads_the_same() {
    // [DK 8.1] rule 6: "The data record begins with a leading <CR><LF>";
    // documents from files often lack it.
    let original = read("mt940/statement.sta").value;
    let document = vector("mt940/statement.sta");
    assert_eq!(read_bytes(&document[2..]).unwrap().value, original);
}

#[test]
fn a_message_without_transaction_reference_is_malformed() {
    // [DK 8.2.2] :20: is mandatory; the reader does not tolerate its
    // absence.
    let document = variant("mt940/statement.sta", ":20:STARTUMSE\r\n", "");
    assert_eq!(refused(&document).field, ":20:");
}

#[test]
fn a_message_without_account_is_malformed() {
    // [DK 8.2.2] :25: is mandatory.
    let document = variant("mt940/statement.sta", ":25:37040044/0532013000\r\n", "");
    assert_eq!(refused(&document).field, ":25:");
}

#[test]
fn a_balance_whose_amount_is_not_a_number_is_malformed() {
    // [DK 8.2.2] :62F: amount, format d: digits with one decimal comma.
    let document = variant("mt940/statement.sta", ":62F:C261118EUR1234,56", ":62F:C261118EUR12,34,56");
    let location = refused(&document);
    assert!(location.field.contains("62"), "{location:?}");
}

#[test]
fn an_entry_whose_amount_is_not_a_number_makes_the_statement_incomplete() {
    // [DK 8.2.2] :61: amount, format d; the other entries are read, and the
    // statement records the one that could not be.
    let document = variant("mt940/statement.sta", "D20,50NDDT", "D20,5,0NDDT");
    let read = read_bytes(&document).unwrap();
    let statement = &read.value[0];
    assert_eq!(statement.entries().len(), 3);
    assert!(!statement.is_complete());
    let unreadable = &statement.unreadable()[0];
    assert_eq!((unreadable.reason, unreadable.location.field.as_str()), (DiagnosticKind::InvalidAmount, ":61:"));
    assert_eq!((unreadable.location.statement, unreadable.location.entry), (Some(0), Some(1)));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Unreadable, ":61:"));
}

#[test]
fn a_date_that_is_not_a_day_is_reported_and_absent() {
    // [DK 8.2.2] :61: value date YYMMDD; there is no 13th month.
    let document = variant("mt940/statement.sta", "2611181118D20,50NDDT", "2613181318D20,50NDDT");
    let read = read_bytes(&document).unwrap();
    let debit = entry(&read.value[0], 1);
    assert_eq!((debit.value_date(), debit.booking_date()), (None, None));
    assert_eq!(debit.amount(), eur(-2_050));
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidDate, ":61:"));
}

#[test]
fn an_iban_with_wrong_check_digits_is_reported_and_absent() {
    // [DK 8.2.4] ?31: IBAN of the payer or payee (ISO 13616 check digits).
    let document = variant(
        "mt940/statement.sta",
        "?31DE87123456780000000002?32Muster Versicherung Aktieng",
        "?31DE00123456780000000002?32Muster Versicherung Aktieng",
    );
    let read = read_bytes(&document).unwrap();
    let creditor = details(entry(&read.value[0], 1)).counterparty().unwrap();
    assert_eq!(creditor.iban(), None);
    assert_eq!(creditor.name(), Some("Muster Versicherung Aktiengesellschaft"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAccount, ":86:"));
}

#[test]
fn unknown_fields_are_skipped_and_reported() {
    // The DFÜ agreement lists the fields of an MT940 ([DK 8.2.1]); others
    // are not used, and every one of them is reported.
    let read = read("mt940/unknown_fields.sta");
    let statement = &read.value[0];
    assert_eq!(statement.entries().len(), 1);
    assert_eq!(statement.balance(BalanceKind::Closing).unwrap().amount(), eur(108_000));
    let unknown = read.diagnostics.iter().filter(|diagnostic| diagnostic.location.field == ":NS:").count();
    assert_eq!(unknown, 3);
}

#[test]
fn unknown_subfields_of_field_86_are_skipped_and_reported() {
    // [DK 8.2.4] lists the subfields; ?99 is none of them.
    let read = read("mt940/unknown_fields.sta");
    let credit = details(entry(&read.value[0], 0));
    assert_eq!(credit.remittance().unstructured(), ["Erstattung"]);
    assert_eq!(credit.counterparty().and_then(|party| party.name()), Some("Erika Mustermann"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, ":86:"));
}
