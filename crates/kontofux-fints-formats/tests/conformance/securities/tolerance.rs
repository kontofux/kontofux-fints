//! What the MT 535 and MT 536 readers tolerate, report and refuse
//! (`mt535` and `mt536` module documentation, "Tolerance"; crate
//! principles: "tolerant readers with a record").

use kontofux_fints_formats::mt535::Encoding;
use kontofux_fints_formats::securities::{SubBalanceKind, TransactionIndicator};
use kontofux_fints_formats::{DiagnosticKind, ReadError, mt535};

use super::{dec, money, read535, read535_bytes, read536, read536_bytes, units};
use crate::support::{has, has_at, variant, vector};

const EXAMPLE: &str = "mt535/statement.sta";
const TRANSACTIONS: &str = "mt536/transactions.sta";

#[test]
fn lf_line_ends_are_read_and_reported() {
    // [Datenformate C] "Die Tags werden mit <CR><LF> … voneinander getrennt."
    let lf = String::from_utf8(vector(EXAMPLE)).unwrap().replace("\r\n", "\n");
    let read = read535_bytes(lf.as_bytes()).unwrap();
    assert!(has(&read.diagnostics, DiagnosticKind::Structure), "{:?}", read.diagnostics);
    assert_eq!(read.value, read535(EXAMPLE).value);
}

#[test]
fn a_missing_end_marker_is_reported() {
    // [Datenformate C] "Eine Nachricht … wird mit <CR><LF><–> abgeschlossen."
    let document = vector("mt535/empty.sta");
    let cut = &document[..document.len() - 3];
    let read = read535_bytes(cut).unwrap();
    assert_eq!(read.value.len(), 1);
    assert!(has(&read.diagnostics, DiagnosticKind::Structure), "{:?}", read.diagnostics);
}

#[test]
fn a_message_without_leading_line_end_is_read_without_report() {
    // [Datenformate C] "Der Datensatz beginnt mit einem führenden <CR><LF>";
    // the chapter's examples begin with the first field.
    let document = vector("mt535/empty.sta");
    let read = read535_bytes(&document[2..]).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    assert_eq!(read.value, read535("mt535/empty.sta").value);
}

#[test]
fn an_unknown_field_is_reported_and_its_content_not_used() {
    let document = variant(
        EXAMPLE,
        ":93B::AGGR//UNIT/120,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/150,",
        ":93B::AGGR//UNIT/120,\r\n:36B::XYZQ//UNIT/7,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/150,",
    );
    let read = read535_bytes(&document).unwrap();
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, ":36B:"), "{:?}", read.diagnostics);
    assert_eq!(read.value, read535(EXAMPLE).value);
}

#[test]
fn an_unknown_block_is_skipped_as_a_whole() {
    let document =
        variant(EXAMPLE, ":19A::HOLD//EUR2268,", ":16R:FIA\r\n:12A::CLAS//OTHR/X\r\n:16S:FIA\r\n:19A::HOLD//EUR2268,");
    let read = read535_bytes(&document).unwrap();
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, "FIA"), "{:?}", read.diagnostics);
    assert_eq!(read.value, read535(EXAMPLE).value);
}

#[test]
fn an_unknown_sub_balance_qualifier_is_kept_as_other_and_reported() {
    let document = variant(EXAMPLE, ":93C::PEND//UNIT/NAVL/N30,", ":93C::XPND//UNIT/NAVL/N30,");
    let read = read535_bytes(&document).unwrap();
    let sub = &read.value[0].positions()[0].sub_balances()[1];
    assert_eq!((sub.kind(), sub.quantity()), (SubBalanceKind::Other, units("-30")));
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownCode, ":93C:"), "{:?}", read.diagnostics);
}

#[test]
fn a_date_that_is_not_a_day_is_absent_and_reported() {
    let document = variant(EXAMPLE, ":98A::STAT//20261130", ":98A::STAT//20261131");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].as_of(), None);
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidDate, ":98A:"), "{:?}", read.diagnostics);
}

#[test]
fn a_missing_statement_date_is_reported() {
    // [Datenformate C.4] A:98a: "Datum der Aufstellung", status M.
    let document = variant(EXAMPLE, ":98A::STAT//20261130\r\n", "");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].as_of(), None);
    assert!(has(&read.diagnostics, DiagnosticKind::MissingField), "{:?}", read.diagnostics);
}

#[test]
fn a_sub_balance_that_is_not_a_number_is_dropped_and_reported() {
    let document = variant(EXAMPLE, ":93C::PEND//UNIT/NAVL/N30,", ":93C::PEND//UNIT/NAVL/N3O,");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].positions()[0].sub_balances().len(), 1);
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAmount, ":93C:"), "{:?}", read.diagnostics);
}

#[test]
fn a_value_that_is_not_a_number_is_absent_and_reported() {
    let document = variant(EXAMPLE, ":19A::HOLD//EUR2268,", ":19A::HOLD//EUR22x8,");
    let read = read535_bytes(&document).unwrap();
    assert!(read.value[0].positions()[0].market_values().is_empty());
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAmount, ":19A:"), "{:?}", read.diagnostics);
}

#[test]
fn a_position_whose_total_cannot_be_read_is_dropped_and_reported() {
    let document = variant(
        EXAMPLE,
        ":93B::AGGR//UNIT/120,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/150,",
        ":93B::AGGR//UNIT/1Z0,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/150,",
    );
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].positions().len(), 2);
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAmount, ":93B:"), "{:?}", read.diagnostics);
    // The statement records the position it lacks.
    assert!(!read.value[0].is_complete());
    assert_eq!(read.value[0].unreadable()[0].location.field, ":93B::AGGR");
}

#[test]
fn a_total_that_is_not_the_sum_of_its_sub_balances_is_reported_and_kept() {
    // [Datenformate C.4] B:93B: "Die Stückzahl muss der Summe der
    // Untersalden aus Feld B1:93C: entsprechen".
    let document = variant(EXAMPLE, ":93B::AGGR//FAMT/8000,", ":93B::AGGR//FAMT/8001,");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].positions()[1].total().value(), dec("8001"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":93B:"), "{:?}", read.diagnostics);
}

#[test]
fn a_total_value_that_is_not_the_sum_of_the_positions_is_reported_and_kept() {
    // [Datenformate C.4] C:19A: "Summe der Beträge aus B:19A:".
    let document = variant(EXAMPLE, ":19A::HOLP//EUR10114,98", ":19A::HOLP//EUR10114,99");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].total_value(), Some(money("10114.99", "EUR")));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":19A:"), "{:?}", read.diagnostics);
}

#[test]
fn holdings_that_contradict_the_activity_flag_are_read_and_reported() {
    // [Datenformate C.4] A:17B: "„N“, wenn keine Depotbestände vorhanden
    // (dann muss Folge B ausgelassen werden)".
    let document = variant(EXAMPLE, ":17B::ACTI//Y", ":17B::ACTI//N");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].positions().len(), 3);
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":17B:"), "{:?}", read.diagnostics);
}

#[test]
fn characters_outside_the_character_set_are_reported() {
    // [Datenformate C] "Zeichensatz": the SWIFT set and the upper half of
    // ISO 8859-1; "das empfangende System sollte … keine Aufträge ablehnen".
    let document = variant(EXAMPLE, "Beispiel Technik AG", "Beispiel\u{1} Technik AG");
    let read = read535_bytes(&document).unwrap();
    assert_eq!(read.value[0].positions().len(), 3);
    assert!(has(&read.diagnostics, DiagnosticKind::Charset), "{:?}", read.diagnostics);
}

#[test]
fn latin_1_text_is_read_as_latin_1() {
    // FinTS sends ISO 8859-1; the upper half is part of the character set.
    let text = String::from_utf8(vector(EXAMPLE)).unwrap().replace("Beispiel Technik AG", "M\u{fc}ller AG");
    let document: Vec<u8> = text.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
    let read = mt535::read_with_encoding(&document, Encoding::Latin1, &Default::default()).unwrap();
    assert_eq!(read.value[0].positions()[0].security().description(), "Müller AG");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
}

#[test]
fn what_gives_the_rest_its_meaning_must_be_there() {
    // `mt535`, "Not tolerated": sequence A, the depot, closed blocks, the
    // security of a position.
    let cases = [
        (variant("mt535/empty.sta", ":16R:GENL", ":16R:GENX"), "GENL"),
        (variant("mt535/empty.sta", ":97A::SAFE//12345678/9900000002\r\n", ""), ":97A:"),
        (variant(EXAMPLE, ":16S:FIN\r\n:16R:ADDINFO", ":16R:ADDINFO"), "FIN"),
        (
            variant(EXAMPLE, ":35B:ISIN XS000TEST002\r\nBeispiel Finance 4,25% 2024(2031)\r\nUSD-Tranche\r\n", ""),
            ":35B:",
        ),
    ];
    for (document, field) in cases {
        match read535_bytes(&document) {
            Err(ReadError::Malformed(location)) => assert!(location.field.contains(field), "{field}: {location:?}"),
            other => panic!("{field}: expected Malformed, got {other:?}"),
        }
    }
}

#[test]
fn a_document_of_another_kind_is_not_recognised_and_an_empty_one_has_no_statements() {
    for other in [&b"%PDF-1.7"[..], b"<?xml version='1.0'?><Document/>", b"Depot;ISIN\r\n:16R:GENL"] {
        assert_eq!(read535_bytes(other), Err(ReadError::NotRecognised));
        assert_eq!(read536_bytes(other), Err(ReadError::NotRecognised));
    }
    for empty in [&b""[..], b"\r\n"] {
        assert!(read535_bytes(empty).unwrap().value.is_empty());
        assert!(read536_bytes(empty).unwrap().value.is_empty());
    }
}

#[test]
fn an_mt_536_transaction_without_details_is_not_kept_and_makes_its_statement_incomplete() {
    // [Datenformate C.5] B1b "Einzelheiten der Transaktion", status O: a B1
    // without it carries nothing but its constant link.
    let document = variant(
        TRANSACTIONS,
        ":16S:TRAN\r\n:16S:FIN\r\n:16R:FIN\r\n:35B:ISIN XS000TEST002",
        ":16S:TRAN\r\n:16R:TRAN\r\n:16R:LINK\r\n:20C::RELA//NONREF\r\n:16S:LINK\r\n:16S:TRAN\r\n:16S:FIN\r\n:16R:FIN\r\n:35B:ISIN XS000TEST002",
    );
    let read = read536_bytes(&document).unwrap();
    assert_eq!(read.value[0].securities()[0].transactions().len(), 2);
    // The statement records what it lacks.
    assert!(!read.value[0].is_complete());
    assert_eq!(read.value[0].unreadable()[0].reason, DiagnosticKind::MissingField);
    assert!(has(&read.diagnostics, DiagnosticKind::Unreadable), "{:?}", read.diagnostics);
}

#[test]
fn an_mt_536_transaction_without_a_known_direction_is_dropped() {
    // [Datenformate C.5] B1b:22H::REDE//, status M, "DELI" or "RECE": a
    // transaction without it would be guessed.
    for (from, to, kind) in [
        (
            ":22H::REDE//RECE\r\n:22H::PAYM//FREE\r\n:98C::ESET",
            ":22H::PAYM//FREE\r\n:98C::ESET",
            DiagnosticKind::MissingField,
        ),
        (
            ":22H::REDE//RECE\r\n:22H::PAYM//FREE\r\n:98C::ESET",
            ":22H::REDE//XXXX\r\n:22H::PAYM//FREE\r\n:98C::ESET",
            DiagnosticKind::UnknownCode,
        ),
    ] {
        let read = read536_bytes(&variant(TRANSACTIONS, from, to)).unwrap();
        assert_eq!(read.value[0].securities()[0].transactions().len(), 1, "{to}");
        assert!(has_at(&read.diagnostics, kind, ":22H:"), "{to}: {:?}", read.diagnostics);
    }
}

#[test]
fn an_unknown_transaction_indicator_is_kept_as_other_and_reported() {
    let document = variant(TRANSACTIONS, ":22F::TRAN//CORP", ":22F::TRAN//XYZZ");
    let read = read536_bytes(&document).unwrap();
    assert_eq!(read.value[0].securities()[1].transactions()[0].indicator(), TransactionIndicator::Other);
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownCode, ":22F:"), "{:?}", read.diagnostics);
}

#[test]
fn a_missing_period_is_absent_and_reported() {
    // [Datenformate C.5] A:69a: "Periode für die Aufstellung", status M.
    let document = variant(TRANSACTIONS, ":69B::STAT//20261101000000/20261130235959\r\n", "");
    let read = read536_bytes(&document).unwrap();
    assert_eq!(read.value[0].period(), None);
    assert!(has(&read.diagnostics, DiagnosticKind::MissingField), "{:?}", read.diagnostics);
}

#[test]
fn an_mt_536_without_its_depot_is_malformed() {
    let document = variant(TRANSACTIONS, ":97A::SAFE//12345678/9900000001\r\n", "");
    assert!(
        matches!(read536_bytes(&document), Err(ReadError::Malformed(location)) if location.field.contains(":97A:"))
    );
}

#[test]
fn the_readers_do_not_take_each_others_messages() {
    // An MT 535 has no `:69a:` and its positions no transactions; read as
    // MT 536 the period is missing and nothing moved. The readers do not
    // guess the message type: each reports what it misses.
    let read = read536("mt536/empty.sta");
    assert!(read.is_clean());
    let as_536 = read536_bytes(&vector("mt535/empty.sta")).unwrap();
    assert!(has(&as_536.diagnostics, DiagnosticKind::MissingField), "{:?}", as_536.diagnostics);
}
