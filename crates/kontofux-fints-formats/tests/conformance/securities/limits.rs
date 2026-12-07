//! Bounds on untrusted input for MT 535 and MT 536 (`Limits`, crate
//! principles): every count and size is checked before it is used.

use kontofux_fints_formats::diag::LimitKind;
use kontofux_fints_formats::{DiagnosticKind, Limits, ReadError, mt535, mt536};

use crate::support::vector;

fn limits(change: impl FnOnce(&mut Limits)) -> Limits {
    let mut limits = Limits::default();
    change(&mut limits);
    limits
}

#[test]
fn more_messages_than_allowed_are_refused() {
    // `mt535/holdings.sta` has two messages.
    let limits = limits(|limits| limits.max_statements = 1);
    assert_eq!(mt535::read(&vector("mt535/holdings.sta"), &limits), Err(ReadError::TooLarge(LimitKind::Statements)));
}

#[test]
fn more_positions_than_allowed_are_refused() {
    // `mt535/statement.sta` has three positions.
    let limits = limits(|limits| limits.max_entries = 2);
    assert_eq!(mt535::read(&vector("mt535/statement.sta"), &limits), Err(ReadError::TooLarge(LimitKind::Entries)));
}

#[test]
fn more_transactions_than_allowed_are_refused() {
    // `mt536/transactions.sta` has three transactions.
    let limits = limits(|limits| limits.max_entries = 2);
    assert_eq!(mt536::read(&vector("mt536/transactions.sta"), &limits), Err(ReadError::TooLarge(LimitKind::Entries)));
}

#[test]
fn a_field_longer_than_allowed_is_refused() {
    let limits = limits(|limits| limits.max_text_len = 20);
    assert_eq!(mt535::read(&vector("mt535/statement.sta"), &limits), Err(ReadError::TooLarge(LimitKind::TextLen)));
    assert_eq!(mt536::read(&vector("mt536/sales.sta"), &limits), Err(ReadError::TooLarge(LimitKind::TextLen)));
}

#[test]
fn a_document_larger_than_allowed_is_refused_before_it_is_read() {
    let document = vector("mt535/statement.sta");
    let limits = limits(|limits| limits.max_len = document.len() - 1);
    assert_eq!(mt535::read(&document, &limits), Err(ReadError::TooLarge(LimitKind::Len)));
    assert_eq!(mt536::read(&document, &limits), Err(ReadError::TooLarge(LimitKind::Len)));
}

#[test]
fn diagnostics_beyond_the_bound_are_counted_and_the_kept_ones_stay_intact() {
    // Three unknown sub-balance qualifiers.
    let document = String::from_utf8(vector("mt535/statement.sta")).unwrap().replace(":93C::TAVI//", ":93C::XAVI//");
    let read = mt535::read(document.as_bytes(), &limits(|limits| limits.max_diagnostics = 2)).unwrap();
    let kinds: Vec<_> = read.diagnostics.iter().map(|diagnostic| diagnostic.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::UnknownCode, DiagnosticKind::UnknownCode]);
    assert_eq!(read.suppressed, 1);
}
