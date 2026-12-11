//! Untrusted XML: entities, well-formedness, bounds and tolerance (the
//! reader's contract, "Tolerance and safety"; ARCHITECTURE §15.1).

use kontofux_fints_formats::diag::LimitKind;
use kontofux_fints_formats::{BalanceKind, DiagnosticKind, Limits, ReadError, camt};

use super::{STATEMENT, entry, read, read_bytes, single};
use crate::support::{has, has_at, variant, vector};

#[test]
fn a_document_with_a_doctype_is_refused() {
    // Entity definitions (an expansion bomb) and an external entity: the
    // reader expands and resolves neither.
    assert!(matches!(read_bytes(&vector("camt/doctype.xml")), Err(ReadError::Malformed(_))));
}

#[test]
fn a_document_that_is_not_well_formed_is_refused() {
    let document = variant(STATEMENT, "</NtryRef>", "</Ntryref>");
    assert!(matches!(read_bytes(&document), Err(ReadError::Malformed(_))));
}

#[test]
fn a_document_that_is_cut_off_is_refused() {
    let document = vector(STATEMENT);
    let half = &document[..document.len() / 2];
    assert!(matches!(read_bytes(half), Err(ReadError::Malformed(_))));
}

#[test]
fn nesting_deeper_than_allowed_is_refused() {
    let mut limits = Limits::default();
    limits.max_depth = 8;
    // Document/BkToCstmrStmt/Stmt/Ntry/NtryDtls/TxDtls/RltdPties/Dbtr/Pty/Nm
    // is ten levels deep.
    assert_eq!(camt::read(&vector(STATEMENT), &limits), Err(ReadError::TooLarge(LimitKind::Depth)));
}

#[test]
fn more_statements_than_allowed_are_refused() {
    let mut limits = Limits::default();
    limits.max_statements = 1;
    let result = camt::read(&vector("camt/camt053_v08_pages.xml"), &limits);
    assert_eq!(result, Err(ReadError::TooLarge(LimitKind::Statements)));
}

#[test]
fn more_entries_than_allowed_are_refused() {
    let mut limits = Limits::default();
    limits.max_entries = 4;
    assert_eq!(camt::read(&vector(STATEMENT), &limits), Err(ReadError::TooLarge(LimitKind::Entries)));
}

#[test]
fn a_text_longer_than_allowed_is_refused() {
    let mut limits = Limits::default();
    limits.max_text_len = 20;
    assert_eq!(camt::read(&vector(STATEMENT), &limits), Err(ReadError::TooLarge(LimitKind::TextLen)));
}

#[test]
fn a_document_larger_than_allowed_is_refused_before_it_is_read() {
    let document = vector(STATEMENT);
    let mut limits = Limits::default();
    limits.max_len = document.len() - 1;
    assert_eq!(camt::read(&document, &limits), Err(ReadError::TooLarge(LimitKind::Len)));
}

#[test]
fn an_unknown_element_is_skipped_and_reported() {
    let document = variant(STATEMENT, "<NtryRef>NTRY-0001</NtryRef>", "<NtryRef>NTRY-0001</NtryRef><Xtra>1</Xtra>");
    let read = read_bytes(&document).unwrap();
    assert_eq!(read.value, super::read(STATEMENT).value);
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, "Ntry"));
}

#[test]
fn an_unknown_balance_type_is_kept_as_other_and_reported() {
    let document = variant(STATEMENT, "<Cd>CLAV</Cd>", "<Cd>XXXX</Cd>");
    let read = read_bytes(&document).unwrap();
    assert_eq!(read.value[0].balances()[2].kind(), BalanceKind::Other);
    assert!(has(&read.diagnostics, DiagnosticKind::UnknownCode));
}

#[test]
fn an_iban_with_wrong_check_digits_is_reported_and_absent() {
    let document = variant(STATEMENT, "<IBAN>DE17123456780000000001</IBAN>", "<IBAN>DE00123456780000000001</IBAN>");
    let read = read_bytes(&document).unwrap();
    let debtor = single(entry(&read.value[0], 0)).counterparty().unwrap();
    assert_eq!((debtor.iban(), debtor.name()), (None, Some("Erika Mustermann")));
    assert_eq!(debtor.account_number(), Some("DE00123456780000000001"));
    assert!(has(&read.diagnostics, DiagnosticKind::InvalidAccount));
}

#[test]
fn the_vectors_are_read_without_diagnostics() {
    for path in [STATEMENT, "camt/camt053_v08_pages.xml", "camt/camt052_v08_pending.xml", "camt/camt053_v02.xml"] {
        assert!(read(path).is_clean(), "{path}");
    }
}

#[test]
fn a_character_xml_does_not_allow_is_refused_also_as_a_reference() {
    // An escape sequence must not reach a name or a purpose.
    let document = variant(STATEMENT, "<Ustrd>", "<Ustrd>&#x1B;[2J");
    assert!(matches!(read_bytes(&document), Err(ReadError::Malformed(_))));
}

#[test]
fn a_document_declared_as_latin_1_is_read_and_other_encodings_are_named() {
    // The declaration is honoured, not ignored.
    let mut latin1 = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n".to_vec();
    let body = String::from_utf8(vector(STATEMENT)).unwrap();
    let body = body.split_once("?>").unwrap().1.replacen("<Ustrd>", "<Ustrd>M\u{fc}ller ", 1);
    latin1.extend(body.chars().map(|character| u8::try_from(u32::from(character)).unwrap()));
    let read = read_bytes(&latin1).unwrap();
    let purposes: Vec<String> =
        read.value[0].transactions().flat_map(|item| item.remittance().unstructured().to_vec()).collect();
    assert!(purposes.iter().any(|purpose| purpose.starts_with("Müller ")), "{purposes:?}");
    let other = variant(STATEMENT, "encoding=\"UTF-8\"", "encoding=\"windows-1252\"");
    assert_eq!(read_bytes(&other), Err(ReadError::UnsupportedEncoding("windows-1252".to_owned())));
}

#[test]
fn an_element_of_another_namespace_is_not_taken_for_the_schemas() {
    // A foreign `Amt` directly below `Ntry` is not the amount.
    let document = variant(STATEMENT, "<NtryRef>", "<x:Amt xmlns:x=\"urn:x\" Ccy=\"EUR\">999.99</x:Amt><NtryRef>");
    let read = read_bytes(&document).unwrap();
    assert_ne!(entry(&read.value[0], 0).amount().value.to_minor_units(2), Some(99_999));
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, "Ntry/{urn:x}Amt"));
}

#[test]
fn an_entry_is_bounded_by_its_number_of_elements_and_skipped_content_is_not() {
    // 64 MiB of `<a/>` must not become gigabytes of tree. What the
    // reader skips (the group header, an unknown element) is not built.
    let mut limits = Limits::default();
    limits.max_nodes = 1_000;
    let filler = "<a/>".repeat(5_000);
    let in_header = variant(STATEMENT, "</GrpHdr>", &format!("<Xtra>{filler}</Xtra></GrpHdr>"));
    assert!(camt::read(&in_header, &limits).is_ok());
    let unknown = variant(STATEMENT, "<GrpHdr>", &format!("<Xtra>{filler}</Xtra><GrpHdr>"));
    assert!(camt::read(&unknown, &limits).is_ok());
    let in_entry = variant(STATEMENT, "<NtryRef>", &format!("<AddtlInfInd>{filler}</AddtlInfInd><NtryRef>"));
    assert_eq!(camt::read(&in_entry, &limits), Err(ReadError::TooLarge(LimitKind::Nodes)));
}
