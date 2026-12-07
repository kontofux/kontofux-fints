//! Deviations of real banks the reader reads rather than refuse or
//! misread: what is read, and that each is reported.

use kontofux_fints_formats::{DiagnosticKind, Party};

use super::{details, entry, read, read_bytes};
use crate::support::{date, eur, has_at, iban, variant, vector};

const STATEMENT: &str = "mt940/statement.sta";

#[test]
fn a_wrapped_line_that_starts_with_a_hyphen_continues_its_field() {
    // [DK 8.1] rule 7 forbids it, rule 9 asks receivers not to reject on
    // such deviations; cutting the statement there lost the whole page.
    let document = variant(STATEMENT, "?24 2026?25ABWA+", "?24 2026\r\n-11?25ABWA+");
    let read = read_bytes(&document).unwrap();
    assert_eq!(read.value.len(), 1);
    let statement = &read.value[0];
    assert!(statement.is_complete() && statement.entries().len() == 4);
    assert_eq!(details(entry(statement, 1)).remittance().unstructured(), ["Beitrag November 2026-11"]);
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, "-"));
}

#[test]
fn a_hyphen_line_in_the_last_field_of_a_message_is_kept() {
    let document =
        variant(STATEMENT, ":86:Kontoauszug 42 Blatt 1\r\n", ":86:Kontoauszug 42 Blatt 1\r\n- Seite 1 von 1\r\n");
    let read = read_bytes(&document).unwrap();
    assert_eq!(read.value[0].additional_information(), Some("Kontoauszug 42 Blatt 1\n- Seite 1 von 1"));
}

#[test]
fn a_lone_hyphen_inside_a_field_is_text_and_only_one_before_a_message_ends_it() {
    let document = variant(STATEMENT, "?24 2026?25ABWA+", "?24 2026\r\n-\r\n?25ABWA+");
    let read = read_bytes(&document).unwrap();
    assert_eq!(read.value.len(), 1);
    assert_eq!(read.value[0].entries().len(), 4);
}

#[test]
fn a_field_the_reader_does_not_know_does_not_part_an_entry_from_its_details() {
    // `:NS:` between `:61:` and `:86:`.
    let document = variant(STATEMENT, "BANKREF-0001\r\n:86:", "BANKREF-0001\r\n:NS:22X\r\n:86:");
    let read = read_bytes(&document).unwrap();
    let statement = &read.value[0];
    assert_eq!(entry(statement, 0).counterparty().and_then(Party::name), Some("Erika Mustermann"));
    assert_eq!(statement.additional_information(), Some("Kontoauszug 42 Blatt 1"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, ":NS:"));
}

#[test]
fn a_second_details_field_continues_the_first() {
    // The counterparty's name in a second `:86:`.
    let document = variant(STATEMENT, "?31DE17123456780000000001?32Erika", "?31DE17123456780000000001\r\n:86:?32Erika");
    let read = read_bytes(&document).unwrap();
    assert_eq!(entry(&read.value[0], 0).counterparty().and_then(Party::name), Some("Erika Mustermann"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":86:"));
}

#[test]
fn an_identifier_outside_the_list_is_not_glued_onto_the_value_before_it() {
    // `IBAN+` and `BIC+` are known and fill the counterparty where
    // `?31` and `?30` are empty; any other identifier ends the value.
    let document = variant(
        STATEMENT,
        "?22 10.11.2026?30BANKDEFFXXX\r\n?31DE17123456780000000001?32",
        "?22 10.11.2026?23IBAN+DE02120300000000202051?24BIC+BYLADEM1001?25BREF+4711\r\n?32",
    );
    let read = read_bytes(&document).unwrap();
    let credit = details(entry(&read.value[0], 0));
    assert_eq!(credit.remittance().unstructured(), ["Rechnung 2026-0042 vom 10.11.2026", "BREF+4711"]);
    let party = credit.counterparty().unwrap();
    assert_eq!(
        (party.iban(), party.bic().map(|bic| bic.as_str())),
        (Some(&iban("DE02120300000000202051")), Some("BYLADEM1001"))
    );
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, ":86:BREF+"));
}

#[test]
fn a_value_date_of_30_february_is_the_last_day_of_february() {
    // Interest months of 30 days; reported, not dropped.
    let document = variant(STATEMENT, "2611181118D20,50NDDT", "2602300230D20,50NDDT");
    let read = read_bytes(&document).unwrap();
    let debit = entry(&read.value[0], 1);
    assert_eq!((debit.value_date(), debit.booking_date()), (Some(date(2026, 2, 28)), Some(date(2026, 2, 28))));
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidDate, ":61:"));
}

#[test]
fn an_entry_without_entry_date_has_the_booking_day_of_its_statement() {
    // The posting date of the closing balance ([DK 8.2.2]).
    let document = variant(STATEMENT, ":61:2611181118CR155,34", ":61:261118CR155,34");
    let read = read_bytes(&document).unwrap();
    let credit = entry(&read.value[0], 0);
    assert_eq!((credit.booking_date(), credit.booking_date_or_statement()), (None, Some(date(2026, 11, 18))));
    assert!(read.is_clean());
}

#[test]
fn charges_with_a_slash_after_the_currency_are_read() {
    // Deutsche Bank's `/CHGS/EUR/3,00/` (AqBanking).
    let document = variant(STATEMENT, "/OCMT/EUR20,50//CHGS/EUR3,00/", "/OCMT/EUR20,50//CHGS/EUR/3,00/");
    let read = read_bytes(&document).unwrap();
    assert_eq!(details(entry(&read.value[0], 2)).charges(), Some(eur(300)));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":61:"));
}

#[test]
fn an_amount_without_its_decimal_comma_is_read_and_the_balances_are_checked() {
    // The booking is not lost; here the bank also changed the sum,
    // which no longer leads from the opening to the closing balance.
    let document = variant(STATEMENT, "D20,50NDDT", "D20NDDT");
    let read = read_bytes(&document).unwrap();
    let statement = &read.value[0];
    assert!(statement.is_complete());
    assert_eq!(entry(statement, 1).amount(), eur(-2_000));
    // [SWIFT `d`] the comma is mandatory: a value finding, not a form one,
    // because cents written so would read 100 times too high.
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAmount, ":61:"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Inconsistent, ":62a:"));
}

#[test]
fn a_file_in_a_swift_envelope_reads_like_the_bare_statement() {
    // `{1:…}{2:…}{4:` … `-}` of exported files.
    let bare = String::from_utf8(vector(STATEMENT)).unwrap();
    let body = bare.trim_end().strip_suffix('-').unwrap();
    let enveloped = format!("{{1:F01BANKDEFFAXXX0000000000}}{{2:I940BANKDEFFXXXXN}}{{4:{body}-}}{{5:{{CHK:0}}}}\r\n");
    let unwrapped = read_bytes(enveloped.as_bytes()).unwrap();
    assert_eq!(unwrapped.value, read(STATEMENT).value);
    assert!(unwrapped.is_clean(), "{:?}", unwrapped.diagnostics);
}
