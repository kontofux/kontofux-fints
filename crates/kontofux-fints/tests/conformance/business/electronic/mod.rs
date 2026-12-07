//! The electronic statement [Messages C.2.1.1.3, C.2.1.1.4, C.2.3.1.2.1,
//! C.2.5, C.9.4]: each segment version with its table, an example decoded,
//! the canonical encoding and the round trip, as in [`crate::segments`].
//!
//! | Specification | Segments (versions) | Module |
//! |---|---|---|
//! | [Messages C.2.1.1.3] Kontoauszug | HKEKA, HIEKA, HIEKAS (3, 4, 5, 6) | [`statement`] |
//! | [Messages C.2.5] Kontoauszug PDF | HKEKP, HIEKP, HIEKPS (1, 2) | [`pdf`] |
//! | [Messages C.2.3.1.2.1] Kontoauszug camt | HKECA, HIECA, HIECAS (1) | [`camt`] |
//! | [Messages C.2.1.1.4] Übersicht Kontoauszüge | HKKAU, HIKAU, HIKAUS (1, 2, 3) | [`overview`] |
//! | [Messages C.9.4] Empfangsquittung | HKQTG, HIQTGS (1) | [`receipt`] |
//!
//! None of the examples is from the specification (its business chapters
//! show no segment examples); each is built from the segment's table.

mod camt;
mod overview;
mod pdf;
mod receipt;
mod statement;

use crate::business::values::binary;

/// The user's account as `kti` on the wire.
pub const KTI: &str = "DE89370400440532013000:TESTDEFFXXX";

/// The user's account as `ktv` on the wire.
pub const KTV: &str = "1234567890::280:12345678";

/// A synthetic MT 940 statement number 11 (field 28C), as HIEKA carries it.
pub const MT940: &[u8] = b":20:STARTUMS\r\n:25:12345678/1234567890\r\n:28C:11/1\r\n-";

/// A synthetic PDF: only the header and the trailer, with the syntax
/// characters `+ : ' ? @` that travel unescaped inside binary data
/// [Formals H.1.4].
pub const PDF: &[u8] = b"%PDF-1.7\n% +:'?@\n%%EOF\n";

/// The receipt code of the examples.
pub const RECEIPT_CODE: &[u8] = b"QTG-2026-11";

/// The camt.053 schema of the examples, and its escaped wire form
/// [Formals H.1.3].
pub const CAMT_053: &str = "urn:iso:std:iso:20022:tech:xsd:camt.053.001.08";
pub const CAMT_053_WIRE: &str = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.053.001.08";

/// Joins the parts of a segment's wire form; binary parts are given as
/// their wire form already ([`binary`]).
pub fn wire(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// `data` as binary on the wire.
pub fn bin(data: &[u8]) -> Vec<u8> {
    binary(data)
}
