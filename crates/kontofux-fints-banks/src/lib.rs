//! A directory of German banks and their FinTS endpoints.
//!
//! **Status: API and implementation complete, real data embedded.**
//! Lookup, data format, run-time replacement and overlay work and are
//! tested. The embedded data ([`Directory::embedded`]) is derived from the
//! FinTS institute list of Die Deutsche Kreditwirtschaft; it is not covered
//! by the code's licence. A sample of banks that do not exist
//! ([`Directory::sample`]) serves examples and tests. `docs/DATA.md`
//! describes the format, the import tool, the mapping of the list's columns
//! and the terms of the data.
//!
//! The crate answers one question for an application that sets up online
//! banking: *given what the user knows (a Bankleitzahl, a BIC from a bank
//! card, or the bank's name), which bank is it and where is its FinTS
//! access?*
//!
//! ```
//! use kontofux_fints_banks::{BankCode, Directory, Service};
//!
//! // The banks of the institute list are in `Directory::embedded()`; the
//! // example uses the sample, whose banks do not exist.
//! let directory = Directory::sample();
//! // The user typed a Bankleitzahl …
//! let bank = directory.by_bank_code(&BankCode::germany("00000001")?).ok_or("unknown bank")?;
//! assert_eq!(bank.name(), "Beispielbank Musterstadt");
//! // … or part of a name.
//! let found = directory.search("sparkasse nirgend", 10);
//! assert_eq!(found.len(), 1);
//!
//! // What the application needs for its transport. Always https.
//! let url = bank.pin_tan_url().ok_or("this bank has no PIN/TAN access")?;
//! assert!(url.starts_with("https://") && bank.offers(Service::PinTan));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Position in the crate family
//!
//! The directory is optional and independent: it has no dependencies and
//! knows nothing of the protocol library, whose configuration always takes
//! explicit values. The directory only helps an application to fill them
//! in. It can equally serve a client that is not built on that library.
//!
//! # Data is never fresh
//!
//! Banks merge, move their servers and change their addresses several
//! times a year, so any directory is out of date at some point:
//!
//! - [`Directory::info`] says which day the data describes and what kind
//!   of data it is. An application can show the age and should refuse to
//!   offer real banking from [`DataKind::Sample`] data.
//! - An application can load a newer data file at run time
//!   ([`Directory::from_bytes`]) and lay it over the embedded data
//!   ([`Directory::overlay`]), or correct single banks
//!   ([`Directory::insert`]), without a new release of this crate.
//! - A lookup result is a *suggestion to the user*, never a decision: let
//!   the user confirm the bank and, when a connection fails, edit the
//!   address. An address the user types is the user's own responsibility;
//!   an address from a data file is only as trustworthy as that file, so
//!   load data files only from where the application itself comes from.
//!
//! Whatever the source, only `https://` addresses without user information
//! are ever stored or handed out ([`Bank::pin_tan_url`]).

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

mod directory;
mod entry;
pub mod format;

pub use crate::directory::Directory;
pub use crate::entry::{Bank, BankCode, Bic, InvalidEntry, ProtocolVersion, Service};
pub use crate::format::{DataInfo, DataKind, Limits, LoadError, Loaded};
pub use kontofux_fints_types::{Date, InvalidValue};

/// The code in the README and in `docs/DATA.md` is compiled and run with
/// the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
#[doc = include_str!("../docs/DATA.md")]
mod documents {}
