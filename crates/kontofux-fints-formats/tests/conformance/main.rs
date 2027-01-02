//! Conformance of `kontofux-fints-formats` to the standards of the formats
//! it reads and writes, organised by format and by the chapters of the
//! documents that define them:
//!
//! - MT940 and MT942: DFÜ agreement, appendix 3 ("Specification of Data
//!   Formats"), version 3.8, chapter 8, as FinTS refers to it
//!   ([Messages C.2.1]);
//! - camt.052 and camt.053: ISO 20022 with appendix 3, version 3.9,
//!   chapter 7 ([Messages C.2.3]);
//! - pain.001 and pain.002: ISO 20022 with appendix 3, version 26.11,
//!   chapter 2, and the SEPA business transactions of FinTS
//!   ([Messages C.10]);
//! - pain.008: ISO 20022 with appendix 3, version 26.11, 2.2.2, and the
//!   SEPA direct debits of FinTS ([Messages C.10.2.5], [Messages C.10.3.2]);
//! - the SEPA character sets of the writers and the conversion into the
//!   basic one: appendix 3, version 26.11, 2.1;
//! - robustness: every reader against deterministically mutated vectors,
//!   within `Limits` and without panicking (`robustness`).
//!
//! Each test cites the rule it checks. The vectors under `tests/vectors/`
//! are synthetic and seed the fuzz corpora; the ISO 20022 ones are
//! validated against the official schemas where those are available
//! (`support::xsd`). The examples transcribed from the specifications
//! (`…/spec_*.sta`, `mt940/dk_example.sta`) are local-only: their tests
//! are skipped with a message where a file is absent
//! (`support::spec_vector`), and synthetic vectors cover the same code.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod charset;
mod mt940;
mod mt942;
mod robustness;
mod securities;
mod support;

#[cfg(feature = "xml")]
mod camt;
#[cfg(feature = "xml")]
mod pain001;
#[cfg(feature = "xml")]
mod pain002;
#[cfg(feature = "xml")]
mod pain002_numbers;
#[cfg(feature = "xml")]
mod pain008;
