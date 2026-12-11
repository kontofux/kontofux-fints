//! SWIFT MT940 as German banks deliver it: DFÜ agreement, appendix 3
//! ("Specification of Data Formats"), version 3.8, chapter 8 (cited as
//! `[DK 8.x]`), which FinTS refers to for its statement business
//! transactions ([Messages C.2.1.1]; [Messages D "Gebuchte Umsätze"]).
//! Chapter 8 was dropped from the appendix in version 3.9, when the German
//! banking industry stopped maintaining MT940 (November 2025); banks still
//! deliver it, and version 3.8 is its last description.
//!
//! Vectors: `tests/vectors/mt940/`, synthetic, CR LF line ends; the
//! example of [DK 8.2.5] (`dk_example.sta`) is local-only (`example`).

mod charset;
mod detailed;
mod example;
mod field61;
mod field86;
mod limits;
mod structure;
mod tolerance;
mod wrapped;

use kontofux_fints_formats::mt940::{self, Encoding};
use kontofux_fints_formats::{Entry, Limits, Read, ReadError, Statement, TransactionDetails};

use crate::support::vector;

/// Reads `document` with default limits.
pub fn read_bytes(document: &[u8]) -> Result<Read<Vec<Statement>>, ReadError> {
    mt940::read(document, &Limits::default())
}

/// Reads the vector at `path`, which must be readable.
pub fn read(path: &str) -> Read<Vec<Statement>> {
    read_bytes(&vector(path)).unwrap()
}

/// Reads `document` in `encoding`, which must be readable.
pub fn read_as(document: &[u8], encoding: Encoding) -> Read<Vec<Statement>> {
    mt940::read_with_encoding(document, encoding, &Limits::default()).unwrap()
}

/// The only statement of the vector at `path`.
pub fn only(path: &str) -> Statement {
    let mut statements = read(path).value;
    assert_eq!(statements.len(), 1, "{path}");
    statements.remove(0)
}

/// The `index`th entry of the statement.
pub fn entry(statement: &Statement, index: usize) -> &Entry {
    statement.entries().get(index).unwrap_or_else(|| panic!("no entry {index}"))
}

/// The one transaction of an MT940 entry.
pub fn details(entry: &Entry) -> &TransactionDetails {
    entry.details().expect("an MT940 entry has exactly one transaction")
}
