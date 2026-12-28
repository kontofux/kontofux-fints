//! Layer (e): the standardised business transactions as typed operations.
//!
//! An operation is a plain value that describes one business transaction in
//! protocol terms: which account, which period, which document. The engine
//! chooses the segment version from what the bank offers, checks the user's
//! permissions, runs security and strong customer authentication, and maps
//! the bank's segments to the version-independent output
//! (docs/ARCHITECTURE.md §9).
//!
//! The library stays a protocol library: operations carry and return
//! documents ([`Payload`], [`SepaDocument`]) without interpreting them, and
//! there is no account or transaction model beyond what the protocol itself
//! defines.
//!
//! [`preflight`] makes the refusals of an operation that need no answer of
//! the bank (not offered, outside the bank's parameters) without sending it:
//! when an order is prepared rather than when it is submitted.
//!
//! [`Operation`] is sealed. The open door for transactions this crate has no
//! type for is `Custom` (feature `unstable-protocol`, not covered by semver).
//!
//! One module per business transaction:
//!
//! | Operation | Segment | Output |
//! |---|---|---|
//! | [`Accounts`] | `HKSPA` | the user's SEPA accounts |
//! | [`Balance`] | `HKSAL` | [`Balances`] |
//! | [`Statement`] | `HKKAZ`, `HKCAZ` | one [`StatementPage`] per page (collect with [`StatementCollector`], count with [`PageCursor`]) |
//! | [`PendingTransactions`] | `HKVMK` | per page a fragment of an MT942 with the transactions not booked yet |
//! | [`TanMedia`] | `HKTAB` | the user's TAN media |
//! | [`CreditTransfer`] | `HKCCS`, instant: `HKIPZ` | [`OrderReceipt`] |
//! | [`RecipientAccounts`] | `HKCUB` | the [`RecipientAccount`]s an [`InternalTransfer`] may go to, per page |
//! | [`InternalTransfer`] | `HKCUM` | [`OrderReceipt`] |
//! | [`InstantStatus`] | `HKIPS` | [`InstantPaymentStatus`] |
//! | [`ScheduledTransfer`] | `HKCSE` | [`OrderReceipt`] |
//! | [`ScheduledTransfers`] | `HKCSB` | the pending [`PendingTransfer`]s, per page |
//! | [`ModifyScheduledTransfer`], [`DeleteScheduledTransfer`] | `HKCSA`, `HKCSL` | [`OrderReceipt`] |
//! | [`BatchTransfer`] | `HKCCM`, instant: `HKIPM` | [`OrderReceipt`] |
//! | [`StandingOrders`] | `HKCDB` | the account's [`StandingOrder`]s, per page |
//! | [`CreateStandingOrder`], [`ModifyStandingOrder`], [`SuspendStandingOrder`], [`DeleteStandingOrder`] | `HKCDE`, `HKCDN`, `HKCDU`, `HKCDL` | [`OrderReceipt`] |
//! | [`ElectronicStatements`], [`AcknowledgeStatements`] | `HKEKA`, `HKEKP`, `HKECA`, `HKQTG` | [`ElectronicStatement`]s, per page |
//! | [`StatementOverview`] | `HKKAU` | [`StatementSummary`]s, per page |
//! | [`ChangePin`], [`LockPin`], [`UnlockPin`] | `HKPAE`, `HKPSP`, `HKPSA` | `()` |
//! | [`RegisterMobile`], [`ActivateMobile`], [`ChangeMobile`], [`RemoveTanMedium`] | `HKMTR` (`HKMTS`), `HKMTF`, `HKMTA` (`HKMTB`), `HKTML` | [`MobileRegistration`] or `()` |
//! | [`ActivateTanGenerator`], [`SynchronizeTanGenerator`] | `HKTAU`, `HKTSY` | `()` |
//! | [`DirectDebit`], [`BatchDirectDebit`] | `HKDSE`, `HKDME`; B2B `HKBSE`, `HKBME` | [`OrderReceipt`] |
//! | [`ScheduledDebits`], [`DebitBatches`] | `HKDBS`, `HKDMB`; B2B `HKBBS`, `HKBMB` | the pending [`ScheduledDebit`]s, [`ScheduledDebitBatch`]es, per page |
//! | [`ModifyDirectDebit`], [`CancelDirectDebit`], [`CancelDebitBatch`] | `HKDSA`, `HKDSL`, `HKDML`; B2B `HKBSA`, `HKBSL`, `HKBML` | [`OrderReceipt`] |
//! | [`ReturnableDebits`] | `HKDSB` | the [`ReturnableDebit`]s of the user's account, per page |
//! | [`ReturnDirectDebit`] | `HKDSW` | [`OrderReceipt`] |
//! | [`TrustedPayees`] | `HKPWB` | the [`TrustedPayee`]s of the user (PSD2 whitelist), per page |
//! | [`AddTrustedPayee`], [`ChangeTrustedPayee`], [`RemoveTrustedPayee`] | `HKPWE`, `HKPWA`, `HKPWL` | [`OrderReceipt`] |
//! | [`ExemptionOrders`] | `HKFRD` | the [`ExemptionOrder`]s of the user (tax on investment income), per page |
//! | [`CreateExemptionOrder`], [`ChangeExemptionOrder`], [`DeleteExemptionOrder`] | `HKFRA`, `HKFRN`, `HKFRL` | [`OrderReceipt`] |
//! | [`DepotStatement`], [`DepotTransactions`] | `HKWPD`, `HKWDU` | per page an MT 535 or MT 536 fragment |
//! | [`SecuritiesOrder`], [`ChangeSecuritiesOrder`], [`CancelSecuritiesOrder`] | `HKWPO`, `HKWOA`, `HKWPS` | [`SecuritiesOrderReceipt`] |
//! | [`SecuritiesOrders`] | `HKWSO` | [`SecuritiesOrderState`]s, per page |
//! | `Custom` (`unstable-protocol`) | any | `RawReply` |
//!
//! Verification of Payee is not an operation of its own: the engine adds
//! `HKVPP` to every credit transfer of a bank that requires it and returns
//! the result as a challenge or in the receipt ([`crate::sca`]); a batch
//! may waive it (`HKVOO`, [`BatchTransfer::without_payee_verification`]).
//!
//! Direct debits ([`DirectDebit`] and its siblings, module `debit`) are the
//! creditor's side of SEPA core and B2B debits ([`DebitScheme`]): single
//! and batch submissions, the pending debits and batches listed with
//! their pages, changes and cancellations of what the bank listed. Like a
//! transfer they carry their pain.008 document unread; the engine adds
//! `HKVPP` only where the bank lists the segment in `HIVPPS`.
//!
//! An operation plugs into the engine with two hidden methods of
//! [`Operation`]: `plan` (its segments in the versions the bank offers,
//! refused before sending where the bank or the UPD do not allow it) and
//! `output` (its result from the answer); `Custom` sends its segment as
//! given and returns the raw answer, and is always treated as an order.
//! What the payment operations share (the document, the
//! schemas a bank accepts for pain.001 and pain.008, single bookings, the
//! conversion of instant payments, the receipt) is the private module
//! `payment`.

/// Implements [`Paged`] for operations whose request carries the touchdown
/// point in a field `touchdown` (Formals B.6.3): the continuation is the
/// same request with the point set.
macro_rules! paged_by_touchdown {
    ($operation:ty) => {
        impl $crate::dialog::Paged for $operation {
            fn continue_from(&self, touchdown: $crate::types::Touchdown) -> Self {
                let mut next = self.clone();
                next.touchdown = Some(touchdown);
                next
            }
        }
    };
}

/// "Bereichende darf nicht vor Bereichanfang liegen", "Zeitraum bis" before
/// "Zeitraum von" (9210 [Messages C.2.1.1.1.1, C.2.3.1.1.1, C.4.2.2.3,
/// C.4.3.2]): refused before sending.
fn check_period(from: Option<Date>, to: Option<Date>) -> Result<(), Error> {
    match (from, to) {
        (Some(from), Some(to)) if from > to => Err(Error::Invalid(EncodeError::Invalid { field: "to" })),
        _ => Ok(()),
    }
}

mod accounts;
mod address;
mod balance;
mod batch;
// `Custom` is tier 2 (docs/API.md §2.2): unused without `unstable-protocol`.
#[cfg_attr(not(feature = "unstable-protocol"), allow(dead_code, unreachable_pub))]
mod custom;
mod debit;
mod electronic;
mod exemption;
mod instant;
mod internal;
mod pages;
mod payment;
mod pending;
mod pin;
mod preflight;
mod receipt;
mod schedule;
mod scheduled;
mod schemas;
mod securities;
mod standing;
mod statement;
mod tan_management;
mod transfer;
mod trusted;

use crate::error::Error;
use crate::types::Date;
use crate::v3::segment::EncodeError;

pub use self::accounts::Accounts;
pub use self::balance::{Balance, BalanceEntry, Balances};
pub use self::batch::BatchTransfer;
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
pub use self::custom::{Custom, RawReply};
pub use self::debit::{
    BatchDirectDebit, CancelDebitBatch, CancelDirectDebit, Cancellation, DebitBatches, DebitScheme, DirectDebit,
    ModifyDirectDebit, ReturnDirectDebit, ReturnReason, ReturnableDebit, ReturnableDebits, ScheduledDebit,
    ScheduledDebitBatch, ScheduledDebits,
};
pub use self::electronic::{
    AcknowledgeStatements, DocumentFormat, ElectronicStatement, ElectronicStatements, ReceiptStatus, StatementOverview,
    StatementReceipt, StatementSummary,
};
pub use self::exemption::{
    ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder, ExemptionAccounts, ExemptionKind, ExemptionOrder,
    ExemptionOrderDetails, ExemptionOrders, MaritalStatus,
};
pub use self::instant::{InstantPaymentStatus, InstantStatus, PaymentStatus};
pub use self::internal::{InternalTransfer, RecipientAccount, RecipientAccounts};
pub use self::pages::PageCursor;
pub use self::pending::{PendingTransactions, PendingTransactionsPage};
pub use self::pin::{ChangePin, LockPin, UnlockPin};
pub use self::preflight::preflight;
pub use self::receipt::OrderReceipt;
pub use self::schedule::{ScheduleUnit, StandingOrderSchedule};
pub use self::scheduled::{
    DeleteScheduledTransfer, ModifyScheduledTransfer, PendingTransfer, ScheduledTransfer, ScheduledTransfers,
};
pub use self::securities::{
    CancelSecuritiesOrder, ChangeSecuritiesOrder, DepotStatement, DepotStatementPage, DepotTransactions,
    DepotTransactionsPage, ImportantInformation, InformationKind, InformationRef, PriceQuality, ReferenceKind,
    SecuritiesOrder, SecuritiesOrderReceipt, SecuritiesOrderRef, SecuritiesOrderState, SecuritiesOrderStatus,
    SecuritiesOrders, SecurityRef, TargetMarketCriterion,
};
pub use self::standing::{
    CreateStandingOrder, DeleteStandingOrder, ModifyStandingOrder, StandingOrder, StandingOrders, SuspendStandingOrder,
    Suspension,
};
pub use self::statement::{Booked, Statement, StatementCollector, StatementDocuments, StatementFormat, StatementPage};
pub use self::tan_management::{
    ActivateMobile, ActivateTanGenerator, ChangeMobile, MobileRegistration, RegisterMobile, Removal, RemoveTanMedium,
    SynchronizeTanGenerator,
};
pub use self::transfer::CreditTransfer;
pub use self::trusted::{
    AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee, TrustedPayee, TrustedPayeeDetails, TrustedPayees,
};
pub use crate::dialog::{Login, Operation, OperationKind, Paged, SyncSummary, Synchronize, TanMedia, TanMedium};
pub use crate::payload::{CollectError, Collector, Payload, PayloadFormat, RequestedExecution, SepaDocument};
pub use crate::v3::segment::CodeValue;
