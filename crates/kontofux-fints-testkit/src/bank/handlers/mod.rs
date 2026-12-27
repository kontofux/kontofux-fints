//! The business transactions the mock bank executes: one module per
//! transaction, each a [`Handler`].
//!
//! The core of the bank (dialogs, security, strong customer authentication,
//! refusals, faults) is the same for every transaction; a handler only says
//! which parameters the transaction has in the BPD and what the bank answers
//! to its request segment once it executes it. A new transaction is a new
//! module and one entry in [`HANDLERS`].

mod accounts;
mod balance;
mod batch;
pub(crate) mod common;
mod debit;
mod exemption;
mod instant;
mod internal;
mod scheduled;
mod securities;
mod services;
mod standing;
mod statement;
mod tan_media;
mod transfer;
mod trusted;

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::wire::RawSegment;

use super::debit::DebitBook;
use super::exemption::MockExemptionOrder;
use super::ledger::Ledger;
use super::scenario::Scenario;
use super::securities::book::SecuritiesBook;
use super::server::Marks;
use super::server::reply::{Answer, Deferred};
use super::services::ServicesState;
use super::standing::MockStandingOrder;
use super::transaction::Transaction;
use super::trusted::MockTrustedPayee;

/// What a handler may use while it executes a request.
pub(crate) struct Cx<'a> {
    pub(crate) scenario: &'a Scenario,
    /// What the bank saw and did: handlers of orders record what they
    /// executed.
    pub(crate) ledger: &'a mut Ledger,
    pub(crate) answer: &'a mut Answer,
    /// The customer segment the answer refers to: the request segment, or
    /// the `HKTAN` that authorised it (PINTAN B.4.2.1.1 Schritt 2b).
    pub(crate) reference: u16,
    /// The standing orders the bank holds.
    pub(crate) standing_orders: &'a mut Vec<MockStandingOrder>,
    /// The user's trusted payees.
    pub(crate) trusted: &'a mut Vec<MockTrustedPayee>,
    /// The user's exemption orders.
    pub(crate) exemptions: &'a mut Vec<MockExemptionOrder>,
    /// The pending direct debits and batches the bank holds.
    pub(crate) debits: &'a mut DebitBook,
    /// The securities orders the bank holds.
    pub(crate) securities: &'a mut SecuritiesBook,
    /// The account services now: PIN, statements, TAN media.
    pub(crate) services: &'a mut ServicesState,
    /// How the order's Verification of Payee went.
    pub(crate) marks: &'a Marks,
}

/// One business transaction of the mock bank.
pub(crate) trait Handler: Sync {
    /// The transaction.
    fn transaction(&self) -> Transaction;

    /// The transaction's parameter segments in the BPD (`HIxxxS`, Formals
    /// D.6), each referring to `reference`.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let _ = (scenario, reference);
        Ok(Vec::new())
    }

    /// The page a request segment asks for: 1 for the first request, `n`
    /// for the one that continues from the touchdown point of page `n - 1`
    /// [Formals B.6.3], 0 for a touchdown point the bank did not issue.
    /// Transactions without pages are always on page 1.
    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        let _ = request;
        1
    }

    /// Executes the request segment: return codes and response segments go
    /// into the answer of `cx`.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError>;
}

/// Every transaction the mock bank executes.
static HANDLERS: &[&dyn Handler] = &[
    &accounts::Accounts,
    &balance::Balance,
    &tan_media::TanMedia,
    &transfer::CreditTransfer,
    &instant::InstantTransfer,
    &instant::InstantBatch,
    &instant::InstantStatus,
    &internal::Recipients,
    &internal::Transfer,
    &scheduled::ScheduledTransfer,
    &batch::BatchTransfer,
    &standing::Create,
    &standing::List,
    &standing::Modify,
    &standing::Delete,
    &standing::Suspend,
    &scheduled::ScheduledTransfers,
    &scheduled::ModifyScheduledTransfer,
    &scheduled::DeleteScheduledTransfer,
    &statement::Mt940,
    &statement::Camt,
    &statement::Pending,
    &debit::DirectDebit,
    &debit::B2bDirectDebit,
    &debit::BatchDirectDebit,
    &debit::B2bBatchDirectDebit,
    &debit::ScheduledDebits,
    &debit::ScheduledB2bDebits,
    &debit::DebitBatches,
    &debit::B2bDebitBatches,
    &debit::ModifyDirectDebit,
    &debit::ModifyB2bDirectDebit,
    &debit::CancelDirectDebit,
    &debit::CancelB2bDirectDebit,
    &debit::CancelDebitBatch,
    &debit::CancelB2bDebitBatch,
    &debit::returned::ReturnableDebits,
    &debit::returned::Return,
    &trusted::List,
    &trusted::Add,
    &trusted::Change,
    &trusted::Remove,
    &exemption::List,
    &exemption::Create,
    &exemption::Change,
    &exemption::Delete,
    &services::ElectronicStatement,
    &services::ElectronicStatementPdf,
    &services::ElectronicStatementCamt,
    &services::StatementOverview,
    &services::Receipt,
    &services::ChangePin,
    &services::LockPin,
    &services::UnlockPin,
    &services::RegisterMobile,
    &services::RegisterMobileSecond,
    &services::ActivateMobile,
    &services::ChangeMobile,
    &services::ChangeMobileSecond,
    &services::RemoveTanMedium,
    &services::ActivateTanGenerator,
    &services::SynchronizeTanGenerator,
    &securities::DepotStatement,
    &securities::DepotTransactions,
    &securities::SecuritiesOrder,
    &securities::SecuritiesOrderStatus,
    &securities::ChangeSecuritiesOrder,
    &securities::CancelSecuritiesOrder,
];

/// The handler of `transaction`.
pub(crate) fn of(transaction: Transaction) -> Option<&'static dyn Handler> {
    HANDLERS.iter().copied().find(|handler| handler.transaction() == transaction)
}

/// The handlers of the transactions the scenario offers.
pub(crate) fn offered(scenario: &Scenario) -> impl Iterator<Item = &'static dyn Handler> + '_ {
    HANDLERS.iter().copied().filter(|handler| scenario.offered.contains(&handler.transaction()))
}
