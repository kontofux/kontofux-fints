//! ISO 20022 camt.052 (account report), camt.053 (account statement) and
//! camt.054 (debit and credit notification, `notification`)
//! with the profile of the German banking industry: DFÜ agreement,
//! appendix 3, version 3.9, chapter 7 (cited as `[DK 7.x]`), which FinTS
//! refers to for its camt business transactions ([Messages C.2.3];
//! [Messages D "Gebuchte camt-Umsätze"]). Element names and versions are
//! those of the ISO 20022 schemas `camt.05x.001.02` and `camt.05x.001.08`.
//!
//! Vectors: `tests/vectors/camt/`, synthetic; they validate against the
//! ISO schemas (`schema.rs`).

mod batch;
mod consistency;
mod detailed;
mod details;
mod notification;
mod safety;
mod schema;
mod sides;
mod statement;
mod versions;

use kontofux_fints_formats::{Entry, Limits, Read, ReadError, Statement, TransactionDetails, camt};

use crate::support::vector;

/// Reads `document` with default limits.
pub fn read_bytes(document: &[u8]) -> Result<Read<Vec<Statement>>, ReadError> {
    camt::read(document, &Limits::default())
}

/// Reads the vector at `path`, which must be readable.
pub fn read(path: &str) -> Read<Vec<Statement>> {
    read_bytes(&vector(path)).unwrap()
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

/// The details of an entry of one transaction.
pub fn single(entry: &Entry) -> &TransactionDetails {
    entry.details().expect("a single booking has exactly one transaction")
}

/// The rich camt.053 vector.
pub const STATEMENT: &str = "camt/camt053_v08.xml";
