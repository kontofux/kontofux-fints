//! A Rust-native client library for the German online-banking protocols
//! HBCI and FinTS.
//!
//! **Status: implemented, unreleased** (the repository's README has the
//! details). Every business transaction of [`op`] runs against the test
//! kit's mock bank: reading accounts, balances and statements, single,
//! instant, scheduled and batch transfers, standing orders, direct debits,
//! the securities business and the account services, with strong customer
//! authentication and Verification of Payee. The design is described in `docs/ARCHITECTURE.md`, the public
//! interface in `docs/API.md`, its sources in `docs/RESEARCH.md`, and
//! `docs/GUIDE.md` has worked examples. Applications that want accounts,
//! balances and transfers in banking terms use `kontofux-fints-banking`,
//! built on this crate.
//!
//! `kontofux-fints` is a protocol library and nothing else. It turns typed requests
//! into protocol messages, protocol messages into typed results, and runs
//! the dialog, security and authentication state machines in between. It
//! owns no files, sockets, threads, clocks or user interface:
//!
//! - **Storage** is the application's: the library hands out
//!   [`state::AccessState`] and [`sca::Challenge`] as bytes. Optionally a
//!   driver is given a [`client::Store`] or [`blocking::Store`], two
//!   functions over the application's own storage, and then persists by
//!   itself at the moments where it matters, including a write-ahead record
//!   of every order it is about to send ([`store`]).
//! - **User interaction** is the application's: a demand on the user is
//!   returned as a value ([`sca::Step`]), never requested through a callback.
//! - **Transport** is the application's: anything that implements
//!   [`client::Transport`] or [`blocking::Transport`].
//! - **The product registration** is the application's
//!   ([`setup::Product`]); the library has none and supplies no default.
//! - **Credentials** are borrowed per call ([`sca::Credentials`]) and
//!   never stored.
//!
//! # Quick start
//!
//! An access ([`blocking::Access`], or [`client::Access`] for async code)
//! runs operations ([`op`]) against one bank login. Every call that may need
//! the user returns a [`sca::Step`]. Offline, against the test kit's mock
//! bank (an application passes its own transport, for example
//! `kontofux-fints-http`):
//!
//! ```
//! use kontofux_fints::blocking::Access;
//! use kontofux_fints::op::{Accounts, Balance};
//! use kontofux_fints::sca::Step;
//! # use kontofux_fints_testkit::bank::{MockBalance, MockBank, Scenario};
//! # use kontofux_fints_testkit::fixtures;
//! # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
//! # let bank = MockBank::new(Scenario::new().balance(balance));
//! # let (setup, transport, credentials) = (bank.setup(), bank.clone(), fixtures::credentials());
//! # #[cfg(feature = "getrandom")] { // the default entropy source needs it
//! let mut access = Access::builder(setup, transport).build();
//! let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!("no TAN here") };
//! let Step::Done(_) = access.open(&credentials)? else { unreachable!("no TAN here") };
//! let Step::Done(accounts) = access.execute(&credentials, Accounts::all())? else { unreachable!() };
//! for account in accounts.value() {
//!     let Step::Done(balance) = access.execute(&credentials, Balance::of(account))? else { unreachable!() };
//!     println!("{:?}", balance.value());
//! }
//! access.end(&credentials)?;
//! # }
//! # Ok::<(), kontofux_fints::Error>(())
//! ```
//!
//! # Stability
//!
//! The public surface has three tiers (`docs/API.md` §2). Everything that
//! default features make public is **stable**: it changes only in a breaking
//! release. Items public only with a feature named `unstable-*` are
//! **unstable**: documented, but not covered by semver, and each says so
//! ("**Unstable:**"). Everything else is private.
//!
//! # Layers
//!
//! Each layer uses only the layers below it and the neutral modules, and
//! each is usable on its own. The lower layers are the unstable tier.
//!
//! | Layer | Module | Content |
//! |---|---|---|
//! | (f) drivers | [`client`], [`blocking`] | I/O through a transport, nothing else |
//! | (e) operations | [`op`] | business transactions as typed values |
//! | (d) dialog | `dialog` (unstable), [`sca`], [`state`], [`outcome`], [`error`] | the sans-IO engine, challenges, long-lived state |
//! | (c) security | `security`, `rah` (unstable) | PIN/TAN now, key-based mechanisms later |
//! | (b) segments | `v3::segment` (unstable) | typed, versioned segments, negotiation |
//! | (a) wire | `v3::wire` (unstable) | the delimiter syntax, lossless and bounded |
//! | neutral | [`types`], [`limits`], [`payload`], [`mod@env`], [`trace`], [`compat`], [`feedback`], [`transport`], [`setup`], [`store`] | values and contracts shared by all layers |
//!
//! # References to the specifications
//!
//! Documentation in this crate cites the specifications of Die Deutsche
//! Kreditwirtschaft by short name and chapter, for example "Formals H.1":
//! *Formals*, *PINTAN* (security procedure PIN/TAN), *Messages* (business
//! transactions), *VOP* (Verification of Payee) and *Codes* (return codes).
//! `docs/RESEARCH.md` lists the documents and what was verified in them.
//!
//! # Features
//!
//! - `getrandom` (default): `env::OsEntropy`, the default entropy source
//!   of the drivers. Without it an access builder must be given one
//!   (`AccessBuilder::entropy`); forgetting it is a compile error.
//! - `serde`: `Serialize`/`Deserialize` for [`state::AccessState`] and
//!   [`sca::Challenge`], as their canonical bytes.
//! - `unredacted-trace`: `trace::TraceLevel::Full`.
//! - `unstable-protocol` (**not covered by semver**): the modules `v3`,
//!   `dialog`, `security` and `text`, the macros `segment!` and `group!`,
//!   `op::Custom` and the raw parameter catalogue. For test kits, fuzzing
//!   and tools.
//! - `unstable-rah` (**not covered by semver**): the RAH-10 key medium
//!   (`rah`), [`sca::Credentials`] for it and the key calls of the drivers.
//!   Not yet verified against a bank; `kontofux-fints-keys` needs it.

#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(missing_docs)]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

/// Defines a function or method of tier 2 (docs/API.md §2.1) on a tier-1
/// type: public with `unstable-protocol`, crate-private without it. Its
/// documentation starts with the "**Unstable:**" banner.
macro_rules! protocol_fn {
    ($(#[$attribute:meta])* fn $name:ident $($rest:tt)*) => {
        $(#[$attribute])*
        #[cfg(feature = "unstable-protocol")]
        #[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
        pub fn $name $($rest)*

        $(#[$attribute])*
        #[cfg(not(feature = "unstable-protocol"))]
        pub(crate) fn $name $($rest)*
    };
}

pub mod blocking;
pub mod cancel;
pub mod client;
pub mod compat;
pub mod env;
pub mod error;
pub mod feedback;
pub mod limits;
pub mod op;
pub mod outcome;
pub mod payload;
pub mod sca;
pub mod setup;
pub mod state;
pub mod store;
pub mod trace;
pub mod transport;
pub mod types;

// Tier 2 (docs/API.md §2.1): public with their `unstable-*` feature,
// crate-private without it, so moving a module between the tiers is a
// one-line change. Without the feature, items only the public variant of a
// module needs are unused on purpose. The documentation lints of the stable
// API (docs/API.md §9) do not apply to them. (A `macro_rules!` cannot
// declare these pairs: `v3` holds `#[macro_export]` macros.)
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
#[allow(clippy::missing_errors_doc, clippy::missing_panics_doc)]
pub mod dialog;
#[cfg(not(feature = "unstable-protocol"))]
#[allow(dead_code, unreachable_pub, unused_imports)]
pub(crate) mod dialog;
#[cfg(feature = "unstable-rah")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-rah")))]
#[allow(clippy::missing_errors_doc, clippy::missing_panics_doc)]
pub mod rah;
#[cfg(not(feature = "unstable-rah"))]
#[allow(dead_code, unreachable_pub, unused_imports)]
pub(crate) mod rah;
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
#[allow(clippy::missing_errors_doc, clippy::missing_panics_doc)]
pub mod security;
#[cfg(not(feature = "unstable-protocol"))]
#[allow(dead_code, unreachable_pub, unused_imports)]
pub(crate) mod security;
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
#[allow(clippy::missing_errors_doc, clippy::missing_panics_doc)]
pub mod text;
#[cfg(not(feature = "unstable-protocol"))]
#[allow(dead_code, unreachable_pub, unused_imports)]
pub(crate) mod text;
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
#[allow(clippy::missing_errors_doc, clippy::missing_panics_doc)]
pub mod v3;
#[cfg(not(feature = "unstable-protocol"))]
#[allow(dead_code, unreachable_pub, unused_imports)]
pub(crate) mod v3;

mod base64;
mod driver;
mod journal;
mod persist;
mod sealed;

pub use crate::error::Error;

/// The version of this crate, as its package says (`CARGO_PKG_VERSION`).
/// An application on `kontofux-fints-banking` shows that crate's
/// `VERSION`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// The table macros are exported only with `unstable-protocol`; without it
// the crate's own segment definitions reach them at the same paths.
#[cfg(all(test, not(feature = "unstable-protocol")))]
pub(crate) use crate::v3::segment::macros::helpers::__segment_canary;
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use crate::v3::segment::macros::helpers::{
    __group_may_be_empty, __segment_adjust, __segment_debug_field, __segment_marker_known, __segment_markers,
    __segment_repeat, __segment_row, __segment_rules, __segment_status, __segment_tolerated, __table_common,
};
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use crate::v3::segment::macros::{group, segment};
