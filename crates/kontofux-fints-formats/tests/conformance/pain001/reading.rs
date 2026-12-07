//! The pain.001 reader: a document as a bank lists it with a held order
//! (`HICDB`, `HICSB` [Messages C.10.2.2.3, C.10.2.3.4]) read back into the
//! writer's model. What the writer writes reads back as what it was
//! written from; what a bank writes beyond that is tolerated and reported;
//! a transfer that cannot be read is left out and reported, never guessed.

use kontofux_fints_formats::diag::LimitKind;
use kontofux_fints_formats::pain001::{self, Initiation, Remittance};
use kontofux_fints_formats::{DiagnosticKind, Limits, Read, ReadError, Severity};

use super::{batch, german, instant, scheduled, single};
use crate::support::{date, has, has_at, variant, vector};

fn read(document: &[u8]) -> Read<Initiation> {
    pain001::read(document, &Limits::default()).unwrap()
}

/// The vector at `path`, read cleanly.
fn clean(path: &str) -> Initiation {
    let read = read(&vector(path));
    assert!(read.is_clean(), "{path}: {:?}", read.diagnostics);
    read.value
}

#[test]
fn every_written_vector_reads_back_as_what_it_was_written_from() {
    assert_eq!(clean("pain001/single_v003_03.xml"), single());
    assert_eq!(clean("pain001/scheduled_v09.xml"), scheduled());
    assert_eq!(clean("pain001/batch_v09.xml"), batch());
    assert_eq!(clean("pain001/instant_v09.xml"), instant());
    assert_eq!(clean("pain001/german_v09.xml"), german());
}

#[test]
fn the_execution_date_is_read_in_both_spellings_and_as_soon_as_possible_is_none() {
    // [Messages C.10.2.1]: 1999-01-01 stands for "not scheduled".
    assert_eq!(clean("pain001/scheduled_v09.xml").execution_date(), Some(date(2026, 12, 1)));
    assert_eq!(clean("pain001/single_v003_03.xml").execution_date(), None);
    let plain = variant("pain001/single_v003_03.xml", "1999-01-01", "2027-02-01");
    assert_eq!(read(&plain).value.execution_date(), Some(date(2027, 2, 1)));
}

#[test]
fn what_a_bank_adds_is_tolerated() {
    // A creation time with fractions and zone, no end-to-end id, a postal
    // address of the payee: read, nothing reported.
    let document = variant("pain001/scheduled_v09.xml", "2026-11-18T12:00:05", "2026-11-18T12:00:05.123+01:00");
    let document = String::from_utf8(document)
        .unwrap()
        .replace("RE-2026-0042", "NOTPROVIDED")
        .replace("<Nm>Feinkost O'Neill GmbH</Nm>", "<Nm>Feinkost O'Neill GmbH</Nm><PstlAdr><Ctry>DE</Ctry></PstlAdr>");
    let read = read(document.as_bytes());
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let transfer = &read.value.transfers()[0];
    assert_eq!(transfer.end_to_end_id(), None);
    assert_eq!(transfer.creditor().name(), "Feinkost O'Neill GmbH");
    assert_eq!(read.value.created().second, 5);
}

#[test]
fn an_unknown_element_is_skipped_and_reported() {
    let document = variant("pain001/single_v003_03.xml", "<ChrgBr>SLEV</ChrgBr>", "<ChrgBr>SLEV</ChrgBr><Xtra/>");
    let read = read(&document);
    assert_eq!(read.value, single());
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, "PmtInf/Xtra"), "{:?}", read.diagnostics);
}

#[test]
fn a_transfer_that_cannot_be_read_is_left_out_and_reported() {
    // An IBAN that fails its check digits, and an amount not in euro.
    let wrong_iban = variant("pain001/batch_v09.xml", "DE33123456780000000004", "DE00123456780000000004");
    let read = read(&wrong_iban);
    assert_eq!(read.value.transfers().len(), 1);
    assert_eq!(read.severity(), Some(Severity::Item));
    assert!(has(&read.diagnostics, DiagnosticKind::Unreadable));
    let dollars = variant("pain001/batch_v09.xml", "Ccy=\"EUR\">120.00", "Ccy=\"USD\">120.00");
    let read = self::read(&dollars);
    assert_eq!(read.value.transfers().len(), 1);
    assert_eq!(read.value.transfers()[0].end_to_end_id(), Some("SAL-11-002"));
}

#[test]
fn a_missing_name_or_bad_bic_is_reported_and_the_transfer_kept() {
    let document = variant("pain001/scheduled_v09.xml", "<BICFI>BANKDEFFXXX</BICFI>", "<BICFI>NOBIC</BICFI>");
    let read = read(&document);
    assert_eq!(read.value.transfers()[0].creditor().bic(), None);
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAccount, "CdtrAgt"), "{:?}", read.diagnostics);
    let nameless = variant("pain001/single_v003_03.xml", "<Nm>Erika Mustermann</Nm>", "");
    let read = self::read(&nameless);
    assert_eq!(read.value.transfers()[0].creditor().name(), "");
    assert!(has_at(&read.diagnostics, DiagnosticKind::MissingField, "Cdtr/Nm"), "{:?}", read.diagnostics);
}

#[test]
fn a_structured_reference_and_several_unstructured_lines_are_kept() {
    let scheduled = clean("pain001/scheduled_v09.xml");
    assert_eq!(scheduled.transfers()[0].remittance(), &Remittance::CreditorReference("RF18539007547034".to_owned()));
    let lines = variant(
        "pain001/single_v003_03.xml",
        "<Ustrd>Rechnung 42</Ustrd>",
        "<Ustrd>Rechnung</Ustrd><Ustrd> 42</Ustrd>",
    );
    let read = read(&lines);
    assert_eq!(read.value.transfers()[0].remittance(), &Remittance::Unstructured("Rechnung 42".to_owned()));
}

#[test]
fn other_documents_are_refused_as_a_whole() {
    let other_message = variant("pain001/single_v003_03.xml", "pain.001.003.03", "pain.008.001.08");
    assert_eq!(pain001::read(&other_message, &Limits::default()), Err(ReadError::NotRecognised));
    let older = variant("pain001/single_v003_03.xml", "pain.001.003.03", "pain.001.001.02");
    assert_eq!(
        pain001::read(&older, &Limits::default()),
        Err(ReadError::UnsupportedSchema("pain.001.001.02".to_owned()))
    );
    let mut tiny = Limits::default();
    tiny.max_len = 16;
    assert_eq!(pain001::read(&vector("pain001/single_v003_03.xml"), &tiny), Err(ReadError::TooLarge(LimitKind::Len)));
    let headless =
        br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pain.001.001.09"><CstmrCdtTrfInitn/></Document>"#;
    assert!(matches!(pain001::read(headless, &Limits::default()), Err(ReadError::Malformed(_))));
    let no_time = variant("pain001/single_v003_03.xml", "2026-11-18T12:00:05", "yesterday");
    assert!(matches!(pain001::read(&no_time, &Limits::default()), Err(ReadError::Malformed(_))));
}

#[test]
fn a_second_payment_information_block_is_left_out_and_reported() {
    // FinTS carries one block per document [Messages C.10.3].
    let text = String::from_utf8(vector("pain001/single_v003_03.xml")).unwrap();
    let start = text.find("<PmtInf>").unwrap();
    let end = text.find("</PmtInf>").unwrap() + "</PmtInf>".len();
    let doubled = format!("{}{}{}", &text[..end], &text[start..end], &text[end..]);
    let read = read(doubled.as_bytes());
    assert_eq!(read.value, single());
    assert!(has_at(&read.diagnostics, DiagnosticKind::Unreadable, "PmtInf"), "{:?}", read.diagnostics);
}

#[test]
fn the_schemas_read_include_the_older_variants_banks_list() {
    let names: Vec<String> = pain001::READABLE.iter().map(ToString::to_string).collect();
    assert_eq!(names, ["pain.001.001.09", "pain.001.001.03", "pain.001.003.03", "pain.001.002.03"]);
    let old = variant("pain001/single_v003_03.xml", "pain.001.003.03", "pain.001.002.03");
    assert_eq!(read(&old).value, single());
}
