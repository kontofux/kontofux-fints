//! Specification conformance of `kontofux-fints`: every rule and example of
//! the FinTS 3.0 documents that the crate implements, as executable tests.
//!
//! # Organisation
//!
//! One module per document and chapter; every test names the passage it
//! checks as `[Formals H.1.3]`, `[PINTAN B.5.2]`, `[Codes B.4]` and so on.
//!
//! | Module | Source | Subject |
//! |---|---|---|
//! | [`syntax`] | [Formals H.1], B.5.1 | delimiters, escaping, binary data, omission, segment head, rejection, limits, round trips |
//! | [`formats`] | [Formals B.4], [Messages B] | data element formats and lengths |
//! | [`message`] | [Formals B.5 to B.8] | message head and tail, size, numbering, references, encryption envelope |
//! | [`segments`] | [Formals C, D, E, I.5], [HBCI B.5], [PINTAN B.5, B.8, B.9, C.3.1] | each administrative, security and PIN/TAN segment version: field table, example, canonical form |
//! | [`codes`] | [Codes], [Formals B.7.5] | return codes: classes, known codes, scope, parameters |
//! | [`dialogs`] | [Formals C], [PINTAN B.4.3] | golden exchanges through the sans-IO engine |
//! | [`business`] | [Messages C], [VOP C.10.7], [Formals B.6.3] | each business transaction segment version, touchdown paging, golden exchanges of whole transactions |
//! | [`rah`] | [HBCI B.1.5, B.2, B.5, B.6], [Formals C.1.3, C.8] | RAH-10: the envelope of customer and bank messages, key management, the medium (stand-in cryptography) |
//! | [`robustness`] | [Formals H.1, B.5 to B.8], [PINTAN A] | every reader of untrusted bytes against deterministically mutated vectors: no panic, output within `Limits` |
//!
//! # Shared pieces
//!
//! - [`support`]: the helpers every module uses: parsing and readable wire
//!   comparison (`support::wire`), single-segment decode and encode with the
//!   conformance mode spelled out (`support::segments`), the fixed setup,
//!   clock and entropy of the golden exchanges (`support::fixture`) and a
//!   deterministic generator for round-trip properties
//!   (`support::generate`).
//! - Vectors: raw FinTS messages under `tests/vectors/<document>/…`, loaded
//!   at compile time with [`vector!`]. `tests/vectors/README.md` lists each
//!   file with its source and the environment it was produced in. They also
//!   seed the fuzz corpora. The examples of the specification made concrete
//!   (`pintan/`, `formals/`) are local-only: read at run time with
//!   `support::spec::spec_vector`, their tests are skipped with a message
//!   where a file is absent.
//!
//! Short segment examples of the specification are written inline, next to
//! the test that uses them, with their passage; whole messages are vector
//! files.
//!
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

// These tests read and write segments and messages, the tier-2 surface of
// docs/API.md §2. They get it through the test kit (a development
// dependency that enables both unstable features); a set-up without it
// would otherwise compile an empty binary and pass.
#[cfg(not(all(feature = "unstable-protocol", feature = "unstable-rah")))]
compile_error!(
    "the conformance tests need the features `unstable-protocol` and `unstable-rah` (through kontofux-fints-testkit)"
);

/// The bytes of a vector file under `tests/vectors/`, embedded at compile
/// time so that a missing vector is a build error.
macro_rules! vector {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/", $path)).as_slice()
    };
}

mod support;

pub(crate) mod business;
mod codes;
pub(crate) mod dialogs;
mod formats;
mod message;
mod rah;
mod robustness;
pub(crate) mod segments;
mod syntax;
