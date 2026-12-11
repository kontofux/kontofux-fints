//! Bounds on untrusted input (`Limits`, ARCHITECTURE §15.1): every count
//! and size of a document is checked before it is used.

use kontofux_fints_formats::diag::LimitKind;
use kontofux_fints_formats::{DiagnosticKind, Limits, ReadError, mt940};

use crate::support::vector;

#[test]
fn more_statements_than_allowed_are_refused() {
    let mut limits = Limits::default();
    limits.max_statements = 1;
    let result = mt940::read(&vector("mt940/two_days.sta"), &limits);
    assert_eq!(result, Err(ReadError::TooLarge(LimitKind::Statements)));
}

#[test]
fn more_entries_than_allowed_are_refused() {
    let mut limits = Limits::default();
    limits.max_entries = 3;
    let result = mt940::read(&vector("mt940/statement.sta"), &limits);
    assert_eq!(result, Err(ReadError::TooLarge(LimitKind::Entries)));
}

#[test]
fn a_text_longer_than_allowed_is_refused() {
    let mut limits = Limits::default();
    limits.max_text_len = 20;
    let result = mt940::read(&vector("mt940/statement.sta"), &limits);
    assert_eq!(result, Err(ReadError::TooLarge(LimitKind::TextLen)));
}

/// `fields` in one entry.
fn entry_with(fields: &str) -> Vec<u8> {
    format!(
        ":20:X\r\n:25:12345678/1\r\n:60F:C261117EUR1,00\r\n:61:2611181118C1,00NTRFNONREF\r\n{fields}\r\n\
         :62F:C261118EUR2,00\r\n-"
    )
    .into_bytes()
}

#[test]
fn the_further_fields_86_of_an_entry_count_as_one_text() {
    let mut limits = Limits::default();
    limits.max_text_len = 60;
    let long = format!(":86:{}", "x".repeat(30));
    assert!(mt940::read(&entry_with(&[long.as_str(); 2].join("\r\n")), &limits).is_ok());
    let result = mt940::read(&entry_with(&[long.as_str(); 3].join("\r\n")), &limits);
    assert_eq!(result, Err(ReadError::TooLarge(LimitKind::TextLen)));
}

#[test]
fn a_field_of_many_values_is_read_in_linear_time() {
    // Copying the rest of these texts for each value would take minutes;
    // the bound is far from what a slow machine needs.
    let mut limits = Limits::default();
    limits.max_text_len = 1 << 24;
    let start = std::time::Instant::now();
    for value in ["IBAN+DE02120300000000202051", "BIC+BYLADEM1001 ", "PURP+SALA "] {
        let document = entry_with(&format!(":86:116?20{}", value.repeat((1 << 23) / value.len())));
        let read = mt940::read(&document, &limits).unwrap();
        assert_eq!(read.value[0].entries().len(), 1);
        assert!(start.elapsed() < std::time::Duration::from_secs(30), "{value}: {:?}", start.elapsed());
    }
}

#[test]
fn a_document_larger_than_allowed_is_refused_before_it_is_read() {
    let document = vector("mt940/statement.sta");
    let mut limits = Limits::default();
    limits.max_len = document.len() - 1;
    assert_eq!(mt940::read(&document, &limits), Err(ReadError::TooLarge(LimitKind::Len)));
}

#[test]
fn diagnostics_beyond_the_bound_are_counted_and_the_kept_ones_stay_intact() {
    // The vector has four unknown fields and subfields.
    let mut limits = Limits::default();
    limits.max_diagnostics = 2;
    let read = mt940::read(&vector("mt940/unknown_fields.sta"), &limits).unwrap();
    let kinds: Vec<_> = read.diagnostics.iter().map(|diagnostic| diagnostic.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::UnknownField, DiagnosticKind::UnknownField]);
    assert_eq!(read.suppressed, 2);
    limits.max_diagnostics = 0;
    let read = mt940::read(&vector("mt940/unknown_fields.sta"), &limits).unwrap();
    assert!(read.diagnostics.is_empty() && !read.is_clean());
}
