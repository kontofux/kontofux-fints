//! Operations as the engine sees them: the sealed [`Operation`] trait with
//! the engine's side hidden in it, the closed set of [`OperationKind`]s for
//! persisted values, and the [`OrderIntent`] a request carries when its
//! arrival can execute an order.

use std::fmt;

use super::plan::{AnswerCx, Plan, PlanCx};
use crate::error::Error;
use crate::sealed;
use crate::security::Credentials;
use crate::types::{DialogId, OrderRef, SegmentId, Touchdown};

/// One business transaction or dialog-level flow that the engine can run,
/// suspend and resume.
///
/// Sealed: a suspended operation must be restorable from bytes, which needs a
/// closed set of kinds. The open door for transactions this crate does not
/// know is `op::Custom` (`unstable-protocol`), which sends any segment through the full
/// dialog, security and authentication machinery.
pub trait Operation: sealed::Sealed + fmt::Debug + Send + Sync + Sized + 'static {
    /// What the operation yields when the bank executed it.
    type Output: fmt::Debug + Send + Sync + 'static;

    /// The kind, for persisted challenges.
    const KIND: OperationKind;

    /// For `op::Custom` (`unstable-protocol`): the identifier and version of its request
    /// segment, which a persisted challenge records as part of its kind, so
    /// that the challenge of one custom request cannot be loaded as that of
    /// another. `None` for every typed operation, whose kind says it all.
    #[doc(hidden)]
    const SEGMENT: Option<(SegmentId, u16)> = None;

    /// The application's own reference of the order, for the operations
    /// that submit one and were given one (`with_reference`). The engine
    /// never sends it; it copies it onto every request that may execute the
    /// order ([`OrderIntent::reference`]) and into every challenge that
    /// suspends it ([`Challenge::reference`](crate::sca::Challenge::reference)), so that the order can be
    /// recognised wherever it turns up again.
    fn reference(&self) -> Option<&OrderRef> {
        None
    }

    /// What the operation sends: its segments in the versions the bank
    /// offers, the segment a strong customer authentication refers to, and
    /// whether it submits an order. Refused before anything is sent if the
    /// bank does not offer it or the user may not use it.
    ///
    /// The engine's side of the operation; not callable from outside.
    #[doc(hidden)]
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error>;

    /// Reads the result of the operation from the bank's answer.
    ///
    /// The engine's side of the operation; not callable from outside.
    #[doc(hidden)]
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Self::Output, Error>;

    /// The credentials that are valid once the bank executed the operation,
    /// if it changes them: the new PIN of a [`crate::op::ChangePin`]. A
    /// driver that ends the operation's dialog itself
    /// ([`Access::manage`](crate::blocking::Access::manage)) signs the
    /// dialog end with them [PINTAN B.4.3.1.1]. `None` for every operation
    /// that leaves the credentials as they are.
    ///
    /// A fresh copy on every call, erased when dropped; the operation keeps
    /// its own until it is dropped.
    #[doc(hidden)]
    fn credentials_after(&self) -> Option<Credentials> {
        None
    }
}

/// An operation whose response a bank may cut and continue from a touchdown
/// point (Formals B.6.3).
pub trait Paged: Operation + Clone {
    /// The same request, continued from `touchdown`. Only valid in the dialog
    /// that returned the touchdown point.
    fn continue_from(&self, touchdown: Touchdown) -> Self;
}

/// The closed set of operation kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OperationKind {
    /// [`Login`](super::Login).
    Login,
    /// [`Synchronize`](super::Synchronize).
    Synchronize,
    /// [`crate::op::Accounts`].
    Accounts,
    /// [`crate::op::Balance`].
    Balance,
    /// [`crate::op::Statement`].
    Statement,
    /// [`TanMedia`](super::TanMedia).
    TanMedia,
    /// [`crate::op::CreditTransfer`].
    CreditTransfer,
    /// [`crate::op::ScheduledTransfer`].
    ScheduledTransfer,
    /// [`crate::op::BatchTransfer`].
    BatchTransfer,
    /// [`crate::op::ScheduledTransfers`].
    ScheduledTransfers,
    /// [`crate::op::ModifyScheduledTransfer`].
    ModifyScheduledTransfer,
    /// [`crate::op::DeleteScheduledTransfer`].
    DeleteScheduledTransfer,
    /// [`crate::op::SuspendStandingOrder`].
    SuspendStandingOrder,
    /// `op::Custom` (`unstable-protocol`).
    Custom,
    /// [`crate::op::StandingOrders`].
    StandingOrders,
    /// [`crate::op::CreateStandingOrder`].
    CreateStandingOrder,
    /// [`crate::op::ModifyStandingOrder`].
    ModifyStandingOrder,
    /// [`crate::op::DeleteStandingOrder`].
    DeleteStandingOrder,
    /// [`crate::op::InstantStatus`].
    InstantStatus,
    /// [`crate::op::DirectDebit`].
    DirectDebit,
    /// [`crate::op::BatchDirectDebit`].
    BatchDirectDebit,
    /// [`crate::op::ScheduledDebits`].
    ScheduledDebits,
    /// [`crate::op::DebitBatches`].
    DebitBatches,
    /// [`crate::op::ModifyDirectDebit`].
    ModifyDirectDebit,
    /// [`crate::op::CancelDirectDebit`].
    CancelDirectDebit,
    /// [`crate::op::CancelDebitBatch`].
    CancelDebitBatch,
    /// [`crate::op::ElectronicStatements`].
    ElectronicStatements,
    /// [`crate::op::AcknowledgeStatements`].
    AcknowledgeStatements,
    /// [`crate::op::StatementOverview`].
    StatementOverview,
    /// [`crate::op::ChangePin`].
    ChangePin,
    /// [`crate::op::LockPin`].
    LockPin,
    /// [`crate::op::UnlockPin`].
    UnlockPin,
    /// [`crate::op::RegisterMobile`].
    RegisterMobile,
    /// [`crate::op::ActivateMobile`].
    ActivateMobile,
    /// [`crate::op::ChangeMobile`].
    ChangeMobile,
    /// [`crate::op::RemoveTanMedium`].
    RemoveTanMedium,
    /// [`crate::op::ActivateTanGenerator`].
    ActivateTanGenerator,
    /// [`crate::op::SynchronizeTanGenerator`].
    SynchronizeTanGenerator,
    /// [`crate::op::DepotStatement`].
    DepotStatement,
    /// [`crate::op::DepotTransactions`].
    DepotTransactions,
    /// [`crate::op::SecuritiesOrder`].
    SecuritiesOrder,
    /// [`crate::op::SecuritiesOrders`].
    SecuritiesOrders,
    /// [`crate::op::ChangeSecuritiesOrder`].
    ChangeSecuritiesOrder,
    /// [`crate::op::CancelSecuritiesOrder`].
    CancelSecuritiesOrder,
    /// [`crate::op::PendingTransactions`].
    PendingTransactions,
    /// [`crate::op::RecipientAccounts`].
    RecipientAccounts,
    /// [`crate::op::InternalTransfer`].
    InternalTransfer,
    /// [`crate::op::ReturnableDebits`].
    ReturnableDebits,
    /// [`crate::op::ReturnDirectDebit`].
    ReturnDirectDebit,
    /// [`crate::op::TrustedPayees`].
    TrustedPayees,
    /// [`crate::op::AddTrustedPayee`].
    AddTrustedPayee,
    /// [`crate::op::ChangeTrustedPayee`].
    ChangeTrustedPayee,
    /// [`crate::op::RemoveTrustedPayee`].
    RemoveTrustedPayee,
    /// [`crate::op::ExemptionOrders`].
    ExemptionOrders,
    /// [`crate::op::CreateExemptionOrder`].
    CreateExemptionOrder,
    /// [`crate::op::ChangeExemptionOrder`].
    ChangeExemptionOrder,
    /// [`crate::op::DeleteExemptionOrder`].
    DeleteExemptionOrder,
}

impl OperationKind {
    /// Every kind with the number that stands for it in persisted values.
    /// Numbers are never reused.
    pub(super) const CODES: [(Self, u8); 57] = [
        (Self::Login, 1),
        (Self::Synchronize, 2),
        (Self::Accounts, 3),
        (Self::Balance, 4),
        (Self::Statement, 5),
        (Self::TanMedia, 6),
        (Self::CreditTransfer, 7),
        (Self::ScheduledTransfer, 8),
        (Self::BatchTransfer, 9),
        (Self::Custom, 10),
        (Self::StandingOrders, 11),
        (Self::CreateStandingOrder, 12),
        (Self::ModifyStandingOrder, 13),
        (Self::DeleteStandingOrder, 14),
        (Self::InstantStatus, 15),
        (Self::ScheduledTransfers, 16),
        (Self::ModifyScheduledTransfer, 17),
        (Self::DeleteScheduledTransfer, 18),
        (Self::SuspendStandingOrder, 19),
        // The direct debits take 20 to 29.
        (Self::DirectDebit, 20),
        (Self::BatchDirectDebit, 21),
        (Self::ScheduledDebits, 22),
        (Self::DebitBatches, 23),
        (Self::ModifyDirectDebit, 24),
        (Self::CancelDirectDebit, 25),
        (Self::CancelDebitBatch, 26),
        (Self::ReturnableDebits, 27),
        (Self::ReturnDirectDebit, 28),
        // Transfers between the user's own accounts take 30 and 31.
        (Self::RecipientAccounts, 30),
        (Self::InternalTransfer, 31),
        // The trusted payees take 32 to 35.
        (Self::TrustedPayees, 32),
        (Self::AddTrustedPayee, 33),
        (Self::ChangeTrustedPayee, 34),
        (Self::RemoveTrustedPayee, 35),
        // The exemption orders take 36 to 39.
        (Self::ExemptionOrders, 36),
        (Self::CreateExemptionOrder, 37),
        (Self::ChangeExemptionOrder, 38),
        (Self::DeleteExemptionOrder, 39),
        // The account services take 40 to 52.
        (Self::ElectronicStatements, 40),
        (Self::AcknowledgeStatements, 41),
        (Self::StatementOverview, 42),
        (Self::ChangePin, 43),
        (Self::LockPin, 44),
        (Self::UnlockPin, 45),
        (Self::RegisterMobile, 46),
        (Self::ActivateMobile, 47),
        (Self::ChangeMobile, 48),
        (Self::RemoveTanMedium, 49),
        (Self::ActivateTanGenerator, 50),
        (Self::SynchronizeTanGenerator, 51),
        (Self::PendingTransactions, 52),
        // The securities business takes 60 to 69.
        (Self::DepotStatement, 60),
        (Self::DepotTransactions, 61),
        (Self::SecuritiesOrder, 62),
        (Self::SecuritiesOrders, 63),
        (Self::ChangeSecuritiesOrder, 64),
        (Self::CancelSecuritiesOrder, 65),
    ];

    /// The number that stands for the kind in persisted values.
    pub(crate) fn code(self) -> u8 {
        Self::CODES.iter().find(|(kind, _)| *kind == self).map_or(0, |(_, code)| *code)
    }

    /// The kind a number in a persisted value stands for.
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        Self::CODES.iter().find(|(_, known)| *known == code).map(|(kind, _)| *kind)
    }

    /// Whether the bank may not accept the PIN that signed a request of this
    /// kind while its outcome is open: a PIN change (`HKPAE`) and a lock
    /// (`HKPSP`), once the bank executed them, and the lifting of a lock
    /// (`HKPSA`), as long as it did not [PINTAN C.1.1, C.2.2, C.2.3].
    /// Nothing more is sent with that PIN then, because every refused attempt
    /// counts towards the bank's lock.
    pub(crate) fn spends_pin(self) -> bool {
        matches!(self, Self::ChangePin | Self::LockPin | Self::UnlockPin)
    }

    /// Whether a request of this kind submits an order: a transaction whose
    /// arrival can change something at the bank (a payment, a standing
    /// order, a securities order, a change of the trusted payees, the
    /// exemption orders, the PIN or
    /// the TAN media).
    /// The one definition the engine (write-ahead intent of a request), the
    /// challenges (an order that is suspended) and the record (a damaged
    /// challenge) all use. A custom operation counts as an order: the
    /// library cannot tell what it does.
    pub fn is_order(self) -> bool {
        match self {
            Self::CreditTransfer
            | Self::InternalTransfer
            | Self::ScheduledTransfer
            | Self::BatchTransfer
            | Self::Custom
            | Self::CreateStandingOrder
            | Self::ModifyStandingOrder
            | Self::DeleteStandingOrder
            | Self::ModifyScheduledTransfer
            | Self::DeleteScheduledTransfer
            | Self::SuspendStandingOrder
            | Self::DirectDebit
            | Self::BatchDirectDebit
            | Self::ModifyDirectDebit
            | Self::CancelDirectDebit
            | Self::CancelDebitBatch
            | Self::ReturnDirectDebit
            | Self::AddTrustedPayee
            | Self::ChangeTrustedPayee
            | Self::RemoveTrustedPayee
            | Self::CreateExemptionOrder
            | Self::ChangeExemptionOrder
            | Self::DeleteExemptionOrder
            | Self::ChangePin
            | Self::LockPin
            | Self::UnlockPin
            | Self::RegisterMobile
            | Self::ActivateMobile
            | Self::ChangeMobile
            | Self::RemoveTanMedium
            | Self::ActivateTanGenerator
            | Self::SynchronizeTanGenerator
            | Self::SecuritiesOrder
            | Self::ChangeSecuritiesOrder
            | Self::CancelSecuritiesOrder => true,
            Self::Login
            | Self::Synchronize
            | Self::Accounts
            | Self::Balance
            | Self::Statement
            | Self::PendingTransactions
            | Self::RecipientAccounts
            | Self::TanMedia
            | Self::StandingOrders
            | Self::InstantStatus
            | Self::ScheduledTransfers
            | Self::ScheduledDebits
            | Self::DebitBatches
            | Self::ReturnableDebits
            | Self::TrustedPayees
            | Self::ExemptionOrders
            | Self::ElectronicStatements
            | Self::AcknowledgeStatements
            | Self::StatementOverview
            | Self::DepotStatement
            | Self::DepotTransactions
            | Self::SecuritiesOrders => false,
        }
    }
}

/// Which message of an order a request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OrderStage {
    /// The order itself, also when it is resubmitted with a confirmed
    /// Verification of Payee. A bank that needs no strong customer
    /// authentication executes it on arrival (return code 3076).
    Submission,
    /// The TAN that authorises a submitted order.
    Authorisation,
    /// The status request of a decoupled approval, which lets the bank
    /// execute an order the user approved.
    StatusRequest,
}

impl OrderStage {
    pub(super) const CODES: [(Self, u8); 3] =
        [(Self::Submission, 1), (Self::Authorisation, 2), (Self::StatusRequest, 3)];

    pub(crate) fn code(self) -> u8 {
        Self::CODES.iter().find(|(stage, _)| *stage == self).map_or(0, |(_, code)| *code)
    }

    pub(crate) fn from_code(code: u8) -> Option<Self> {
        Self::CODES.iter().find(|(_, known)| *known == code).map(|(stage, _)| *stage)
    }
}

/// What a request may set in motion at the bank: present on every request
/// whose arrival can execute an order (`Transmit::order` of the engine).
///
/// It is what a caller records *before* it sends such a request, so that a
/// crash or a lost answer leaves a trace of an order with an unknown
/// outcome instead of nothing (docs/ARCHITECTURE.md §11.1). The drivers do
/// that when they have a store. It names no account and no amount: the
/// order document is not interpreted by this crate. What ties it to a
/// payment of the application is the reference the application gave the
/// operation ([`OrderIntent::reference`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderIntent {
    kind: OperationKind,
    stage: OrderStage,
    dialog: DialogId,
    message: u16,
    reference: Option<OrderRef>,
}

impl OrderIntent {
    /// An intent as the engine attaches it to a request, or as it was read
    /// back from a store.
    pub(crate) fn new(kind: OperationKind, stage: OrderStage, dialog: DialogId, message: u16) -> Self {
        Self { kind, stage, dialog, message, reference: None }
    }

    /// The same intent for the order the application calls `reference`.
    #[must_use]
    pub(crate) fn with_reference(mut self, reference: Option<OrderRef>) -> Self {
        self.reference = reference;
        self
    }

    /// The kind of operation the order belongs to.
    pub fn kind(&self) -> OperationKind {
        self.kind
    }

    /// Which message of the order the request is.
    pub fn stage(&self) -> OrderStage {
        self.stage
    }

    /// The dialog the request belongs to.
    pub fn dialog(&self) -> &DialogId {
        &self.dialog
    }

    /// The number of the request in its dialog.
    pub fn message_number(&self) -> u16 {
        self.message
    }

    /// The application's own reference of the order
    /// ([`Operation::reference`]): the same on the order, on the TAN that
    /// authorises it and on a status request, in this process and after a
    /// restart. `None` if the application gave the operation none.
    pub fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }
}
