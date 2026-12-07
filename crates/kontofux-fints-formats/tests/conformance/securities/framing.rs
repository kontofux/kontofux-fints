//! The framing of the securities messages [Datenformate C] "Allgemeine
//! Syntaxvereinbarungen", beyond what `tolerance` checks: where an end
//! marker is missing, the next sequence A starts the next message.

use kontofux_fints_formats::{DiagnosticKind, Limits, mt513};

use super::{read535_bytes, read536};
use crate::support::{has, vector};

#[test]
fn a_missing_end_marker_between_messages_ends_the_first_at_the_next_sequence_a() {
    // "Eine Nachricht bzw. Teilnachricht wird mit <CR><LF><–>
    // abgeschlossen"; the next message begins with ":16R:GENL".
    let text = String::from_utf8(vector("mt535/holdings.sta")).unwrap();
    let joined = text.replacen("-\r\n:16R:GENL", ":16R:GENL", 1);
    assert_ne!(joined, text, "the vector has two messages");
    let read = read535_bytes(joined.as_bytes()).unwrap();
    assert_eq!(read.value, read535_bytes(text.as_bytes()).unwrap().value);
    assert!(has(&read.diagnostics, DiagnosticKind::Structure), "{:?}", read.diagnostics);
}

#[test]
fn a_block_of_another_sequence_named_like_a_message_start_does_not_split_it() {
    // Only `:16R:GENL` starts a message: the `:16R:LINK` of an MT 536
    // transaction and the `:20C::RELA//` in it belong to the message.
    let read = read536("mt536/transactions.sta");
    assert_eq!(read.value.len(), 1);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
}

#[test]
fn several_confirmations_in_one_document_are_one_each() {
    let mut document = vector("mt513/buy.sta");
    document.extend_from_slice(&vector("mt513/partial_fills.sta"));
    let read = mt513::read(&document, &Limits::default()).unwrap();
    assert_eq!(read.value.len(), 2);
    assert_eq!(read.value[1].partial_fills().len(), 3);
}

#[test]
fn the_statements_of_holdings_and_of_transactions_are_detected() {
    // [Datenformate C.4] sequence A of MT 535 dates the statement
    // (`:98a::STAT//`); [Datenformate C.5] that of MT 536 names its period
    // (`:69a::STAT//`). Orders and their confirmations are not guessed.
    use kontofux_fints_formats::{Format, detect};
    for file in ["mt535/statement.sta", "mt535/holdings.sta", "mt535/empty.sta"] {
        assert_eq!(detect(&vector(file)), Some(Format::Mt535), "{file}");
    }
    for file in ["mt536/sales.sta", "mt536/transactions.sta", "mt536/empty.sta"] {
        assert_eq!(detect(&vector(file)), Some(Format::Mt536), "{file}");
    }
    for file in ["mt502/buy_market_wkn.sta", "mt513/buy.sta", "mt515/buy.sta"] {
        assert_eq!(detect(&vector(file)), None, "{file}");
    }
}

#[test]
fn a_narrative_line_that_starts_with_a_hyphen_does_not_end_the_message() {
    // A wrapped `:70E:` line such as "- Kurs vom …".
    let text = String::from_utf8(vector("mt535/statement.sta")).unwrap();
    let wrapped = text.replacen("218,42+EUR\r\n", "218,42+EUR\r\n- Kurs vom 11.11.\r\n", 1);
    assert_ne!(wrapped, text);
    let read = read535_bytes(wrapped.as_bytes()).unwrap();
    let original = read535_bytes(text.as_bytes()).unwrap();
    assert_eq!(read.value.len(), original.value.len());
    assert_eq!(read.value[0].positions().len(), original.value[0].positions().len());
    assert!(has(&read.diagnostics, DiagnosticKind::Structure), "{:?}", read.diagnostics);
}
