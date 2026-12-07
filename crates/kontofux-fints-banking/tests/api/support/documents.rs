//! The statements the mock bank holds in these tests: synthetic documents
//! from `tests/vectors` and the testkit's MT940 statement, cut into pages.

use std::fs;
use std::path::Path;

use kontofux_fints_testkit::bank::MockStatement;
use kontofux_fints_testkit::fixtures;

/// A vector file of this crate's tests.
pub fn vector(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(name);
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The testkit's MT940 statement of the first account (three debits:
/// 12.50, 7.00, 100.00), cut into `pages` pages anywhere, even inside a
/// record [Formals B.6.3].
pub fn mt940(pages: usize) -> MockStatement {
    MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(pages))
}

/// A camt.052 statement of the first account on two pages, each page a
/// complete document [Messages C.2.3.1.1.1, E.7]: page one a single booking
/// of 60.00 and a batch of 150.00 itemised as 100.00 and 50.00, page two a
/// booking of 12.00.
pub fn camt_in_two_pages() -> MockStatement {
    let pages = vec![vector("camt/booked_batch.xml"), vector("camt/booked_later.xml")];
    MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), pages)
}

/// The two documents of [`camt_in_two_pages`] on one page.
pub fn camt_two_documents_on_one_page() -> MockStatement {
    let page = vec![vector("camt/booked_batch.xml"), vector("camt/booked_later.xml")];
    MockStatement::camt_documents(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), vec![page])
}

/// The first page of [`camt_in_two_pages`] alone.
pub fn camt_with_batch() -> MockStatement {
    MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), vec![vector("camt/booked_batch.xml")])
}

/// The camt document with one transaction not booked yet (35.00).
pub fn camt_pending() -> Vec<u8> {
    vector("camt/pending.xml")
}

/// The MT942 document with one transaction not booked yet (35.00).
pub fn mt942_pending() -> Vec<u8> {
    vector("mt942/pending.sta")
}
