#![doc = include_str!("../README.md")]
//!
//! # A map of the crate
//!
//! | Where | What |
//! |---|---|
//! | [`blocking::Bank`], [`client::Bank`] | the bank access: setup, dialog, reading, orders, the record |
//! | [`Transfer`], [`DirectDebit`], [`DebitCollection`], [`BatchOptions`] | orders in plain fields |
//! | [`RecipientAccount`], [`ReturnableDebit`] | what the bank lists for an order: accounts for internal transfers, debits to return |
//! | [`TrustedPayee`], [`TrustedPayeeDetails`] | the payees the bank may pay without a TAN |
//! | [`ExemptionOrder`], [`ExemptionOrderDetails`] | the user's exemption orders ("Freistellungsaufträge") |
//! | [`PreparedOrder`], [`OrderSummary`], [`FieldConversion`] | what will be sent, before it is |
//! | [`Transactions`], [`Documents`], [`Holdings`], [`DepotActivity`] | what the bank sent, read |
//! | [`PendingList`] | where the pending transactions come from, and whether they are all |
//! | [`Error`], [`FieldError`], [`Incomplete`] | why a call failed, and what was read anyway |
//! | [`PayeeReport`] | a Verification of Payee per transaction |
//! | [`ops`] | the protocol library's operations, for [`blocking::Bank::execute`] and as challenge types |
//! | [`compat`], [`feedback`], [`protocol`] | details: deviations of a bank, of its feedback, of a protocol failure |
//! | [`statement`], [`securities`] | the document model of `kontofux-fints-formats` |
//! | `directory` (feature `directory`) | the bank directory: from a bank code to an address |

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(clippy::missing_errors_doc, clippy::missing_panics_doc, rustdoc::broken_intra_doc_links)]
#![cfg_attr(docsrs, feature(doc_cfg))]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

pub mod blocking;
mod calls;
pub mod client;
mod collect;
mod depot;
#[cfg(feature = "directory")]
#[cfg_attr(docsrs, doc(cfg(feature = "directory")))]
pub mod directory;
mod documents;
mod entries;
mod error;
mod internal;
mod listed;
mod orders;
mod pages;
mod payee;
mod pending;
mod period;
mod plan;
mod session;
mod transactions;

pub use kontofux_fints::cancel::CancelToken;
pub use kontofux_fints::client::DialogState;
pub use kontofux_fints::error::{
    DialogFate, DialogGone, NotOffered, ProtocolError, Refusal, Remedy, SetupRequired, TanProblem, TanRefusal,
};
pub use kontofux_fints::feedback::{BankMessage, Diagnostic, Feedback, FeedbackSet, Rejection, Reply, ReturnCode};
pub use kontofux_fints::limits::{LimitExceeded, LimitKind, Limits};
pub use kontofux_fints::op::{
    ExemptionAccounts, ExemptionKind, ExemptionOrder, ExemptionOrderDetails, MaritalStatus, OrderReceipt,
    PaymentStatus, RecipientAccount, ReturnReason, ReturnableDebit, SyncSummary, TanMedium, TrustedPayee,
    TrustedPayeeDetails,
};
pub use kontofux_fints::outcome::{
    DoubtReason, InDoubt, Intent, IntentId, OrderFate, OrderIntent, OrderStage, Unsettled,
};
pub use kontofux_fints::sca::{
    AnyChallenge, Challenge, DecoupledChallenge, DecoupledPrompt, EmbeddedChallenge, MatrixCode, PayeeChallenge,
    PayeeCheck, PayeeStatus, Resume, Step, TanChallenge, TanPrompt,
};
pub use kontofux_fints::sca::{Credentials, SecurityMethod};
pub use kontofux_fints::setup::{AccessId, Product, Setup, SetupBuilder, SetupIncomplete};
pub use kontofux_fints::state::{
    Account, AccountLimit, AccountLimitKind, Availability, Capabilities, DebitReturns, ParametersAge, Permission,
    PinLength, SepaOrder, Service, SetupError, StandingOrderChanges, StandingOrderDeletion, StateError,
    StatementFormat, TanMethod, TanNeed, TanPresentation, TrustedPayeeChanges,
};
pub use kontofux_fints::types::{
    AccountRef, Amount, BankCode, Bic, Currency, CustomerId, Date, Decimal, DialogId, DocumentId, ElementRef, Iban,
    InvalidReason, InvalidValue, Language, OrderId, OrderNumber, OrderRef, Pin, ProductId, Protocol, SegmentId,
    SepaDescriptor, Tan, TanMediumName, TanMethodId, Time, Timestamp, Touchdown, UserId, VirtualDate, Weekday,
};
pub use kontofux_fints_formats::charset::{Conversion, Replacement};
pub use kontofux_fints_formats::pain008::SequenceType;

pub use crate::depot::{DepotActivity, Holdings};
pub use crate::documents::Documents;
pub use crate::error::{Error, Field, FieldError, FieldProblem, Gap, Incomplete, OtherError};
pub use crate::listed::{DocumentProblem, Listed};
pub use crate::orders::{
    BatchOptions, CollectionSummary, DebitCollection, DebitMandate, DebitReturnSummary, DirectDebit, Effective,
    ExemptionOrderSummary, FieldConversion, OrderKind, OrderSummary, Payment, PreparedOrder, Speed, Transfer,
    TrustedPayeeSummary,
};
pub use crate::payee::{PayeeReport, PayeeResult};
pub use crate::pending::{PendingFailure, PendingList};
pub use crate::period::Period;
pub use crate::plan::Request;
pub use crate::transactions::Transactions;

/// The version of this crate, as its package says (`CARGO_PKG_VERSION`):
/// for an application's "about" information.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The operations of the protocol library: the second type of a [`Step`]
/// (what a challenge continues), and what [`blocking::Bank::execute`] runs
/// where the facade has no call of its own.
pub mod ops {
    pub use kontofux_fints::op::{
        Accounts, AcknowledgeStatements, ActivateMobile, ActivateTanGenerator, AddTrustedPayee, Balance, BalanceEntry,
        Balances, BatchDirectDebit, BatchTransfer, Booked, CancelDebitBatch, CancelDirectDebit, CancelSecuritiesOrder,
        Cancellation, ChangeExemptionOrder, ChangeMobile, ChangePin, ChangeSecuritiesOrder, ChangeTrustedPayee,
        CodeValue, CreateExemptionOrder, CreateStandingOrder, CreditTransfer, DebitBatches, DebitScheme,
        DeleteExemptionOrder, DeleteScheduledTransfer, DeleteStandingOrder, DepotStatement, DepotStatementPage,
        DepotTransactions, DepotTransactionsPage, DirectDebit, DocumentFormat, ElectronicStatement,
        ElectronicStatements, ExemptionOrders, ImportantInformation, InformationKind, InformationRef,
        InstantPaymentStatus, InstantStatus, InternalTransfer, LockPin, Login, MobileRegistration, ModifyDirectDebit,
        ModifyScheduledTransfer, ModifyStandingOrder, Operation, OperationKind, Paged, Payload, PayloadFormat,
        PendingTransactions, PendingTransactionsPage, PendingTransfer, PriceQuality, ReceiptStatus, RecipientAccounts,
        ReferenceKind, RegisterMobile, Removal, RemoveTanMedium, RemoveTrustedPayee, ReturnDirectDebit,
        ReturnableDebits, ScheduleUnit, ScheduledDebit, ScheduledDebitBatch, ScheduledDebits, ScheduledTransfer,
        ScheduledTransfers, SecuritiesOrder, SecuritiesOrderReceipt, SecuritiesOrderRef, SecuritiesOrderState,
        SecuritiesOrderStatus, SecuritiesOrders, SecurityRef, SepaDocument, StandingOrder, StandingOrderSchedule,
        StandingOrders, Statement, StatementOverview, StatementPage, StatementReceipt, StatementSummary,
        SuspendStandingOrder, Suspension, Synchronize, SynchronizeTanGenerator, TanMedia, TargetMarketCriterion,
        TrustedPayees, UnlockPin,
    };
    pub use kontofux_fints::payload::RequestedExecution;
}

/// How the access deals with banks that deviate from the specification:
/// the settings of a [`Setup`] and what a [`Reply`] or an [`InDoubt`]
/// reports.
pub mod compat {
    pub use kontofux_fints::compat::{
        Conformance, Deviation, DeviationKind, Location, Match, Quirk, QuirkRule, QuirkTable, Symptom,
    };
}

/// The details of the bank's feedback: what a [`ReturnCode`], a
/// [`Feedback`] and a [`Diagnostic`] hold.
pub mod feedback {
    pub use kontofux_fints::feedback::{Class, EndFailure, Incomplete, Known, Scope};
}

/// The errors of the protocol library below the facade: the cause an
/// [`InDoubt`] or a [`Challenge`] names, and the details of a
/// [`ProtocolError`]. The facade's own [`crate::Error`] classifies them
/// ([`crate::Error::Other`] where nothing more specific fits).
pub mod protocol {
    pub use kontofux_fints::Error;
    pub use kontofux_fints::error::{
        CryptoError, ElementError, EncodeError, MediumError, MessageError, SecurityError, SegmentError, WireError,
    };
}

/// The model of account statements (`kontofux-fints-formats`): what
/// [`Transactions`] holds.
pub mod statement {
    pub use kontofux_fints_formats::charset::InvalidCharacter;
    pub use kontofux_fints_formats::diag::LimitKind;
    pub use kontofux_fints_formats::iso20022::{Message, Schema};
    pub use kontofux_fints_formats::{
        Address, AmountDetails, AmountKind, Balance, BalanceKind, Batch, Card, Charge, ChargeBearer, CreditLine,
        DateTime, Diagnostic, DiagnosticKind, DocumentAmount, DocumentAmountKind, Entry, EntryStatus, ExchangeRate,
        Format, Interest, InterestRate, Limits, Location, NamedAmount, OtherField, OtherReference, Party, ReadError,
        References, ReferredDocument, Remittance, ReturnDetails, Severity, Statement, StructuredRemittance, Summary,
        Tax, TimeRange, Totals, Transaction, TransactionCode, TransactionDates, TransactionDetails, Unreadable,
        WriteError,
    };
}

/// The model of depot statements (`kontofux-fints-formats`): what
/// [`Holdings`] and [`DepotActivity`] hold.
pub mod securities {
    pub use kontofux_fints_formats::securities::*;
}

/// The transport the access talks to the bank through: the HTTPS transport
/// of `kontofux-fints-http`, or the application's own.
pub mod transport {
    pub use kontofux_fints::transport::{Delivery, Error, Kind};
}

/// The store that keeps the record of the access: the file store of
/// `kontofux-fints-store-fs`, the in-memory one, or the application's own.
pub mod store {
    pub use kontofux_fints::store::{Durability, Error, Generation, Kind, MemoryStore, Record};
}

/// The environment of the access: time, randomness, tracing.
pub mod env {
    pub use kontofux_fints::env::{Clock, Entropy, EntropyChoice, EntropyError, OsEntropy, Set, SystemClock, Unset};
    pub use kontofux_fints::trace::{Direction, TraceEvent, TraceLevel, TraceSink};
}
