//! The consumer API of `kontofux-fints-formats`, used as its documentation
//! (crate and module rustdoc, README) shows it: detect a document, read it
//! with the reader for its format, look at the result and what the reader
//! noticed; build a transfer, choose the schema with the bank, write it.
//! These tests protect the promises of the API, not the formats' rules
//! (those are in `tests/conformance/`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod reading;
mod support;

#[cfg(feature = "kontofux-fints")]
mod bridge;
#[cfg(feature = "kontofux-fints")]
mod securities;
#[cfg(feature = "xml")]
mod writing;
