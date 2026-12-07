//! Character set and encoding: [DK 8.1] ("Character Set": the SWIFT set
//! as a subset of ISO 8859, with its upper half; braces not in text),
//! [Messages C.2.1.1] ("Auf die Verwendung des vom HBCI-Zeichensatz
//! abweichenden S.W.I.F.T.-Zeichensatzes ist zu achten").

use kontofux_fints_formats::DiagnosticKind;
use kontofux_fints_formats::mt940::Encoding;

use super::{details, entry, read, read_as, read_bytes};
use crate::support::{has, variant, vector};

fn payer_name(statements: &[kontofux_fints_formats::Statement]) -> Option<String> {
    let entry = entry(&statements[0], 0);
    details(entry).counterparty().and_then(|party| party.name()).map(str::to_owned)
}

#[test]
fn iso_8859_1_is_read_when_the_document_is_not_utf_8() {
    let read = read("mt940/latin1.sta");
    assert_eq!(payer_name(&read.value).as_deref(), Some("Erika Müller"));
    assert!(read.is_clean());
}

#[test]
fn utf_8_is_read_when_the_document_is_valid_utf_8() {
    let read = read("mt940/utf8.sta");
    assert_eq!(payer_name(&read.value).as_deref(), Some("Erika Müller"));
    assert!(read.is_clean());
}

#[test]
fn both_encodings_of_a_statement_read_the_same() {
    assert_eq!(read("mt940/latin1.sta").value, read("mt940/utf8.sta").value);
}

#[test]
fn a_known_encoding_overrides_the_guess() {
    // UTF-8 bytes of "ü" read as ISO 8859-1 are two characters.
    let read = read_as(&vector("mt940/utf8.sta"), Encoding::Latin1);
    assert_eq!(payer_name(&read.value).as_deref(), Some("Erika MÃ¼ller"));
}

#[test]
fn bytes_that_are_not_valid_in_the_given_encoding_are_reported() {
    let read = read_as(&vector("mt940/latin1.sta"), Encoding::Utf8);
    assert_eq!(read.value[0].entries().len(), 4);
    assert!(has(&read.diagnostics, DiagnosticKind::Charset));
    assert!(payer_name(&read.value).unwrap().contains('\u{fffd}'));
}

#[test]
fn braces_in_a_text_are_outside_the_character_set_and_reported() {
    // [DK 8.1]: "Although the brace characters are part of the set ...,
    // they may not be used in the text of a message."
    let document = variant("mt940/statement.sta", "?32Muster Versicherung AG", "?32Muster {Versicherung} AG");
    let read = read_bytes(&document).unwrap();
    assert!(has(&read.diagnostics, DiagnosticKind::Charset));
    let creditor = details(entry(&read.value[0], 2)).counterparty().unwrap();
    assert_eq!(creditor.name(), Some("Muster {Versicherung} AG"));
}
