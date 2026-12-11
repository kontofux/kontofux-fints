//! Readers and writers for the documents German online banking carries:
//! MT940/MT942 and camt.052/camt.053/camt.054 statements, pain.001 transfers,
//! pain.008 direct debits and pain.002 status reports.
//!
//! **Status:** the readers (MT940/MT942, camt.052/053/054, pain.002) and the
//! pain.001 and pain.008 writers are implemented, with the value types
//! ([`types`]), the SEPA character sets and transliteration ([`charset`]),
//! schema names and their negotiation ([`iso20022`]) and format detection
//! ([`detect()`]). The two writers share the parts both messages have
//! (group header, parties, accounts, agents, remittance, rules, canonical
//! XML). The securities formats are implemented as well: the readers of
//! MT 535, MT 536, MT 513, MT 515 and of MT 502 copies, and the MT 502
//! writer, on the SWIFT syntax they share with MT940.
//!
//! The crate is independent of the protocol that transports the documents.
//! It reads a file a user exported from a banking website just as well as a
//! payload received over FinTS or EBICS. The optional feature `kontofux-fints` adds
//! the few conversions to the payload types of the `kontofux-fints` protocol library
//! (`bridge`).
//!
//! # Formats
//!
//! | Module | Format | Direction |
//! |---|---|---|
//! | [`mt940`] | SWIFT MT940 and MT942, with the German structure of field 86 | read |
//! | [`mt535`], [`mt536`] | SWIFT MT 535 and MT 536, depot holdings and transactions ([`securities`]) | read |
//! | [`mt502`] | SWIFT MT 502 "(erweitert)", securities order ([`securities::Order`]) and its copy ([`securities::OrderCopy`]) | write, read (copies) |
//! | [`mt513`], [`mt515`] | SWIFT MT 513 and MT 515, execution notice and settlement of an order ([`securities`]) | read |
//! | [`camt`] | ISO 20022 camt.052, camt.053 and camt.054 | read |
//! | [`pain001`] | ISO 20022 pain.001, credit transfer initiation | write |
//! | [`pain002`] | ISO 20022 pain.002, payment status report | read |
//! | [`pain008`] | ISO 20022 pain.008, direct debit initiation | write |
//!
//! Statements of either family are read into one model ([`model`]) of two
//! levels, as camt has them: a [`Statement`] with its [`Balance`]s and
//! [`Entry`]s, each entry being what the bank booked as one line (dates,
//! exact amount, reversal, the bank's reference, a [`Batch`]), and each
//! entry consisting of [`TransactionDetails`] (references such as
//! end-to-end, mandate and creditor identifier, counterparty, remittance
//! information). [`Statement::transactions`] is the flat view, one
//! [`Transaction`] per transaction.
//!
//! # Principles
//!
//! - **Tolerant readers with a record.** A deviation that leaves the
//!   meaning clear is read and reported ([`Read::diagnostics`], with a
//!   [`Severity`]); nothing is guessed. An item that cannot be read is not
//!   dropped silently: the statement it belongs to records it
//!   ([`Statement::unreadable`], [`Statement::is_complete`]). See [`diag`].
//! - **Strict writers.** One canonical output; input that does not fit is
//!   refused, never silently altered. See [`pain001`].
//! - **Untrusted input.** Every reader is a pure function of the bytes it
//!   is given, bounded by [`Limits`], linear in time, does not panic, and
//!   the XML readers refuse document types, so that no entity is defined,
//!   expanded or resolved.
//! - **Exact amounts.** [`Decimal`], never floating point.
//! - **No domain model beyond the formats.** No categories, no
//!   deduplication, no ledger.
//! - **Personal data stays out of `Debug`.** Names, account numbers and
//!   remittance texts are never printed by the types of this crate.
//!
//! # Features
//!
//! - `xml` (default): the ISO 20022 formats and the detection of their
//!   schemas; brings the XML parser `quick-xml`. Without it only the
//!   SWIFT formats (MT940/MT942 and the securities messages) remain,
//!   without any dependency.
//! - `kontofux-fints`: the module `bridge` for the payload types of the `kontofux-fints`
//!   protocol library.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]
// This page links to the ISO 20022 modules, which do not exist without the
// feature `xml`.
#![cfg_attr(not(feature = "xml"), allow(rustdoc::broken_intra_doc_links))]

pub mod charset;
pub mod detect;
pub mod diag;
pub mod model;
pub mod mt502;
pub mod mt513;
pub mod mt515;
pub mod mt535;
pub mod mt536;
mod mt5xx;
pub mod mt940;
pub mod securities;
mod swift;
pub mod types;

#[cfg(feature = "xml")]
pub mod camt;
#[cfg(feature = "xml")]
pub mod iso20022;
#[cfg(feature = "xml")]
mod pain;
#[cfg(feature = "xml")]
pub mod pain001;
#[cfg(feature = "xml")]
pub mod pain002;
#[cfg(feature = "xml")]
pub mod pain008;
#[cfg(feature = "xml")]
mod xml;

#[cfg(feature = "kontofux-fints")]
pub mod bridge;

pub use crate::detect::{Format, detect};
pub use crate::diag::{
    Diagnostic, DiagnosticKind, Limits, Location, Read, ReadError, Severity, Unreadable, WriteError,
};
pub use crate::model::{
    Address, AmountDetails, AmountKind, Balance, BalanceKind, Batch, Card, Charge, ChargeBearer, CreditLine, DateTime,
    DocumentAmount, DocumentAmountKind, Entry, EntryStatus, ExchangeRate, Interest, InterestRate, NamedAmount,
    OtherField, OtherReference, Party, References, ReferredDocument, Remittance, ReturnDetails, Statement,
    StructuredRemittance, Summary, Tax, TimeRange, Totals, Transaction, TransactionCode, TransactionDates,
    TransactionDetails,
};
pub use crate::types::{
    Amount, BankCode, Bic, Currency, Date, Decimal, Iban, InvalidReason, InvalidValue, Time, Timestamp,
};
