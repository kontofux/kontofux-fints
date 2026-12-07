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
