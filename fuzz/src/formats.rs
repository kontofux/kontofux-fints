//! Bounds of the formats readers' output, checked by the formats targets.

use kontofux_fints_formats::{Card, Limits, Read, ReadError, Statement, TransactionDetails};

/// Small limits, so that a bound is reachable by a fuzz input.
pub fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_len = 1 << 20;
    limits.max_statements = 8;
    limits.max_entries = 64;
    limits.max_text_len = 256;
    limits.max_depth = 16;
    limits.max_diagnostics = 16;
    limits
}

/// Statements, entries and what is kept of unreadable ones within their
/// bounds; no transaction without an entry; no card number in clear.
pub fn check_statements(result: Result<Read<Vec<Statement>>, ReadError>, limits: &Limits) {
    let Ok(read) = result else { return };
    check_diagnostics(&read, limits);
    assert!(read.value.len() <= limits.max_statements, "more statements than the limit");
    let entries: usize = read.value.iter().map(|statement| statement.entries().len()).sum();
    assert!(entries <= limits.max_entries, "more entries than the limit");
    for statement in &read.value {
        let flat = statement.transactions().count();
        let least = statement.entries().len();
        assert!(flat >= least, "the flat view drops an entry");
        for item in statement.transactions() {
            if item.entry().transactions().len() <= 1 {
                assert_eq!(item.amount(), Some(item.entry().amount()), "a single transaction shows another amount");
            }
            let cards = [item.entry().card(), item.details().and_then(TransactionDetails::card)];
            for number in cards.into_iter().flatten().filter_map(Card::masked_number) {
                let digits = number.chars().filter(char::is_ascii_digit).count();
                assert!(digits <= 10, "a card number is not masked");
            }
        }
        for unreadable in statement.unreadable() {
            let position = unreadable.location.entry.unwrap_or(usize::MAX);
            assert!(position <= statement.entries().len(), "an unreadable entry is located beyond the entries");
            let content = unreadable.content().map_or(0, str::len);
            assert!(content <= limits.max_text_len, "more of an unreadable entry than the limit");
        }
        assert_eq!(statement.is_complete(), statement.unreadable().is_empty());
    }
}

/// MT 5xx messages within the bound of statements (one value per message)
/// and the diagnostics within theirs; the entries of a message are counted
/// by the reader against `max_entries`, which refuses beyond it.
pub fn check_messages<T>(result: Result<Read<Vec<T>>, ReadError>, limits: &Limits) {
    let Ok(read) = result else { return };
    check_diagnostics(&read, limits);
    assert!(read.value.len() <= limits.max_statements, "more messages than the limit");
}

/// Diagnostics within their bound; only a full record suppresses any, and
/// a read with suppressed ones is not clean.
pub fn check_diagnostics<T>(read: &Read<T>, limits: &Limits) {
    assert!(read.diagnostics.len() <= limits.max_diagnostics, "more diagnostics than the limit");
    if read.suppressed > 0 {
        assert_eq!(read.diagnostics.len(), limits.max_diagnostics, "suppressed before the bound");
        assert!(!read.is_clean(), "suppressed diagnostics leave the read clean");
    }
}
