//! Test support for the `kontofux-fints` crate family: everything a test needs
//! to drive the library offline, deterministically and without real data
//! (`../kontofux-fints/docs/ARCHITECTURE.md` §17).
//!
//! **Status: implemented.** The value types, the scripted transport, the
//! in-memory store, the deterministic clock and entropy, the recorder and
//! the exact replay work. The mock bank runs dialogs, synchronisation, the
//! login with and without strong customer authentication, the TAN media
//! dialog and every business transaction of the library (accounts,
//! balances, statements and pending items with pages, single, instant,
//! scheduled and batch transfers, standing orders, Verification of
//! Payee), with refusals and faults; each transaction is a handler module
//! of its own. A file format
//! for recordings, replay modulo volatile fields and the redaction of
//! recordings are future work (ARCHITECTURE §17).
//!
//! | You want | Use |
//! |---|---|
//! | a bank that runs whole dialogs: TAN, decoupled approval, Verification of Payee, paging, faults | [`bank::MockBank`] with a [`bank::Scenario`] |
//! | to check exact requests against canned answers | [`script::ScriptedTransport`] |
//! | to capture traffic and feed it back | [`record::Recorder`], [`record::Replay`] |
//! | a store that can be told to fail | [`store::MemoryStore`] |
//! | the same timestamps and security references in every run | [`env::FixedClock`], [`env::InsecureCountingEntropy`] |
//! | to run the async driver without a runtime | [`executor::block_on`] |
//! | to check that a store or a transport of your own keeps the contract | [`contract`] |
//! | synthetic setup, credentials, accounts and documents | [`fixtures`] |
//! | a bank that speaks RAH-10 with key files, with keys and cryptography the test hands in | [`bank::RahBank`] with [`bank::Scenario::rah`] |
//!
//! **Unstable:** not covered by semver (`kontofux-fints` docs/API.md §2.3),
//! except the contract tests of [`contract`]. The mock bank speaks the
//! protocol, so this crate enables the core's features `unstable-protocol`
//! and `unstable-rah`; as a development dependency it gives them to the
//! tests of the crate that uses it, never to its library.
//!
//! Every transport here implements both `kontofux_fints::blocking::Transport`
//! and `kontofux_fints::client::Transport`, and every store both store
//! traits, so one test body can run against both drivers.
//!
//! # Rules this crate keeps
//!
//! - **No network, no real bank, no real data.** Nothing here opens a socket
//!   or a file, except the transport contract (feature `transport-contract`),
//!   which listens on 127.0.0.1 only. Fixtures are synthetic: the bank code `00000000`, the
//!   well-known test IBAN `DE89370400440532013000` and IBANs computed for the
//!   bank code `00000000`.
//! - **Determinism.** The mock bank has no clock and no randomness of its
//!   own: dialog ids, order ids and system ids are counters, and the time is
//!   the access's [`env::FixedClock`].
//! - **No panics on input.** A mismatch or a fault is reported as a value
//!   (an error from the transport, a [`script::Mismatch`]), never as a panic
//!   inside the library under test.
//! - **Secrets stay secret.** Requests contain the PIN: `Debug` of a
//!   [`record::Recording`] prints sizes only, and recordings are kept in
//!   memory only.
//!
//! # Example
//!
//! ```no_run
//! use kontofux_fints::blocking::Access;
//! use kontofux_fints::sca::Step;
//! use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Scenario};
//! use kontofux_fints_testkit::env::{InsecureCountingEntropy, FixedClock};
//! use kontofux_fints_testkit::fixtures;
//!
//! # fn main() -> Result<(), kontofux_fints::Error> {
//! let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(2);
//! let bank = MockBank::new(Scenario::new().tan_method(method));
//! let mut access = Access::builder(bank.setup(), bank.clone())
//!     .clock(FixedClock::default())
//!     .entropy(InsecureCountingEntropy::default())
//!     .build();
//! let Step::Done(_summary) = access.synchronize(&fixtures::credentials())? else { return Ok(()) };
//! assert_eq!(bank.ledger().dialogs_opened(), 1);
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod bank;
pub mod contract;
pub mod env;
pub mod executor;
pub mod fixtures;
pub mod record;
pub mod script;
pub mod store;

mod error;
mod shared;

pub use crate::error::Error;
