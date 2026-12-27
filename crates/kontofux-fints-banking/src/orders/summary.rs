//! What a prepared order sends, for the user to confirm: every field of the
//! payment document and of the order around it.
//! The document is written from this summary ([`super::document`]) and the
//! operation is made from it, so the two cannot disagree.

use std::fmt;

use kontofux_fints::op::{DebitScheme, StandingOrderSchedule, Suspension};
use kontofux_fints::types::{AccountRef, Amount, Bic, Date, Iban, OrderId};
use kontofux_fints_formats::pain008::SequenceType;

use super::checks;
use super::exemption::ExemptionOrderSummary;
use super::recipe::Recipe;
use super::returned::DebitReturnSummary;
use super::trusted::TrustedPayeeSummary;

/// What kind of order a [`PreparedOrder`](crate::PreparedOrder) is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OrderKind {
    /// A SEPA credit transfer.
    Transfer,
    /// A SEPA instant credit transfer.
    InstantTransfer,
    /// A transfer to one of the accounts the bank keeps as recipients
    /// ("SEPA-Übertrag").
    InternalTransfer,
    /// A credit transfer on a later date.
    ScheduledTransfer,
    /// A change of a scheduled transfer.
    ChangeScheduledTransfer,
    /// Several credit transfers as one batch.
    BatchTransfer,
    /// Several instant credit transfers as one batch.
    InstantBatchTransfer,
    /// A new standing order.
    StandingOrder,
    /// A change of a standing order.
    ChangeStandingOrder,
    /// A suspension of a standing order.
    SuspendStandingOrder,
    /// A deletion of a standing order.
    DeleteStandingOrder,
    /// A deletion of a scheduled transfer.
    DeleteScheduledTransfer,
    /// A SEPA direct debit.
    DirectDebit,
    /// Several SEPA direct debits as one batch.
    DebitBatch,
    /// The return of a direct debit by its payer ("Lastschriftwiderspruch").
    ReturnDirectDebit,
    /// A new entry of the user's trusted payees ("PSD2 Whitelist").
    AddTrustedPayee,
    /// A change of an entry of the trusted payees.
    ChangeTrustedPayee,
    /// The removal of an entry of the trusted payees.
    RemoveTrustedPayee,
    /// A new exemption order for investment income
    /// ("Freistellungsauftrag").
    CreateExemptionOrder,
    /// A change of an exemption order.
    ChangeExemptionOrder,
    /// The deletion of an exemption order.
    DeleteExemptionOrder,
}

impl OrderKind {
    /// Whether the order is a batch: one document, several transactions.
    pub(crate) fn is_batch(self) -> bool {
        matches!(self, Self::BatchTransfer | Self::InstantBatchTransfer | Self::DebitBatch)
    }
}

/// The mandate a direct debit is collected under, as it will be sent.
#[derive(Clone, PartialEq, Eq)]
pub struct DebitMandate {
    pub(crate) id: String,
    pub(crate) signed: Date,
}

impl DebitMandate {
    /// The mandate reference (`MndtId`).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The date the debtor signed the mandate (`DtOfSgntr`).
    pub fn signed(&self) -> Date {
        self.signed
    }
}

impl fmt::Debug for DebitMandate {
    /// Nothing: the mandate reference is payment data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DebitMandate").finish_non_exhaustive()
    }
}

/// One payment of an order, as it will be sent.
#[derive(Clone, PartialEq, Eq)]
pub struct Payment {
    pub(crate) name: String,
    pub(crate) iban: Iban,
    pub(crate) bic: Option<Bic>,
    pub(crate) amount: Amount,
    pub(crate) purpose: Option<String>,
    pub(crate) end_to_end_id: Option<String>,
    pub(crate) mandate: Option<DebitMandate>,
}

impl Payment {
    /// The other party: the payee of a transfer, the debtor of a debit.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The other party's IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }

    /// The BIC of the other party's bank; `None`: none is sent.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    /// The amount, with its currency (always euro).
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// The purpose as it will be sent, converted where it was.
    pub fn purpose(&self) -> Option<&str> {
        self.purpose.as_deref()
    }

    /// The end-to-end id as it will be sent: the application's, or in a
    /// batch without one an id generated for the transaction, unique in the
    /// batch, so that the bank's per-transaction reports (the payee check,
    /// a status report) can be matched. `None`: none is sent (`NOTPROVIDED`,
    /// the value the format prescribes for none).
    pub fn end_to_end_id(&self) -> Option<&str> {
        self.end_to_end_id.as_deref()
    }

    /// The mandate of a direct debit; `None` for a transfer.
    pub fn mandate(&self) -> Option<&DebitMandate> {
        self.mandate.as_ref()
    }
}

impl fmt::Debug for Payment {
    /// The amount only: names, IBANs and purposes are the user's data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Payment").field("amount", &self.amount.to_string()).finish_non_exhaustive()
    }
}

/// What the direct debits of an order share, as it will be sent.
#[derive(Clone, PartialEq, Eq)]
pub struct CollectionSummary {
    pub(crate) creditor_id: String,
    /// The collection date (`ReqdColltnDt`), shown as
    /// [`OrderSummary::execution_date`].
    pub(crate) date: Date,
    pub(crate) scheme: DebitScheme,
    pub(crate) sequence: SequenceType,
}

impl CollectionSummary {
    /// The creditor identifier (`CdtrSchmeId`).
    pub fn creditor_id(&self) -> &str {
        &self.creditor_id
    }

    /// The scheme: core or business-to-business (`LclInstrm`).
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The sequence type of the debits (`SeqTp`).
    pub fn sequence(&self) -> SequenceType {
        self.sequence
    }
}

impl fmt::Debug for CollectionSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CollectionSummary")
            .field("scheme", &self.scheme)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

/// What an order sends, for the user to confirm before it is submitted:
/// every field of the payment document (pain.001, pain.008) and of the
/// order that carries it. The document and the operation are made from
/// this summary, so they say what it says.
#[derive(Clone, PartialEq, Eq)]
pub struct OrderSummary {
    pub(crate) kind: OrderKind,
    pub(crate) message_id: String,
    pub(crate) account: AccountRef,
    pub(crate) ordering_name: String,
    pub(crate) payments: Vec<Payment>,
    /// The execution date a transfer's document requests (`ReqdExctnDt`).
    pub(crate) execution: Option<Date>,
    pub(crate) schedule: Option<StandingOrderSchedule>,
    pub(crate) held_order: Option<OrderId>,
    /// The date a change or deletion of a standing order applies from.
    pub(crate) effective: Option<Date>,
    pub(crate) suspension: Option<Suspension>,
    pub(crate) single_bookings: bool,
    pub(crate) without_payee_verification: bool,
    pub(crate) collection: Option<CollectionSummary>,
    pub(crate) debit_return: Option<DebitReturnSummary>,
    pub(crate) trusted_payee: Option<TrustedPayeeSummary>,
    pub(crate) exemption_order: Option<ExemptionOrderSummary>,
}

impl OrderSummary {
    /// The summary of an order of `kind` under `recipe` with `payments`,
    /// before what only some kinds send (date, schedule, …) is added.
    pub(crate) fn new(kind: OrderKind, recipe: &Recipe, ordering_name: String, payments: Vec<Payment>) -> Self {
        Self {
            kind,
            message_id: checks::message_id(recipe.id),
            account: recipe.account.clone(),
            ordering_name,
            payments,
            execution: None,
            schedule: None,
            held_order: None,
            effective: None,
            suspension: None,
            single_bookings: false,
            without_payee_verification: false,
            collection: None,
            debit_return: None,
            trusted_payee: None,
            exemption_order: None,
        }
    }

    /// The kind of order.
    pub fn kind(&self) -> OrderKind {
        self.kind
    }

    /// Whether the order is sent as instant payment (`LclInstrm` `INST`,
    /// `HKIPZ`, `HKIPM`).
    pub fn instant(&self) -> bool {
        matches!(self.kind, OrderKind::InstantTransfer | OrderKind::InstantBatchTransfer)
    }

    /// The identification of the payment document (`MsgId`, also its
    /// `PmtInfId`): banks recognise a document submitted twice by it. Empty
    /// for an order that writes no document (a deletion, a suspension).
    pub fn message_id(&self) -> &str {
        &self.message_id
    }

    /// The user's account the order is for: the debtor of a transfer, the
    /// creditor of a direct debit; its IBAN and its BIC (where it has one)
    /// are sent.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The user's name as it will be sent.
    pub fn ordering_name(&self) -> &str {
        &self.ordering_name
    }

    /// The payments, one per transaction, in the document's order; for a
    /// suspension or a deletion what the held order pays, as the bank
    /// listed it (empty where its document is not known or not readable);
    /// for the return of a direct debit what comes back, with the creditor
    /// as the other party (empty where the creditor's IBAN is not known).
    /// Empty for an order on the trusted payees or the exemption orders,
    /// which pays nothing.
    pub fn payments(&self) -> &[Payment] {
        &self.payments
    }

    /// The sum of the payments; `None` beyond the range of an amount.
    pub fn total(&self) -> Option<Amount> {
        let mut payments = self.payments.iter().map(Payment::amount);
        let first = payments.next()?;
        payments.try_fold(first, |total, amount| total.checked_add(&amount))
    }

    /// The execution date the document requests, or the collection date of
    /// a direct debit; for a standing order the first execution of its
    /// [`schedule`](Self::schedule) where that is a calendar date; for the
    /// deletion of a scheduled transfer the date the bank listed it for.
    /// `None` for as soon as possible (the document then says `1999-01-01`, as
    /// FinTS prescribes).
    pub fn execution_date(&self) -> Option<Date> {
        let collection = self.collection.as_ref().map(|collection| collection.date);
        let first = || self.schedule.as_ref().and_then(|schedule| schedule.first().to_date());
        self.execution.or(collection).or_else(first)
    }

    /// The schedule of a standing order or of its change: first and last
    /// execution, unit, rhythm and day.
    pub fn schedule(&self) -> Option<&StandingOrderSchedule> {
        self.schedule.as_ref()
    }

    /// The bank's id of the held order a change replaces, a suspension
    /// suspends or a deletion deletes, or of the direct debit a return
    /// returns, or of the trusted payee's entry or the exemption order an
    /// order changes, removes or deletes.
    pub fn held_order_id(&self) -> Option<&OrderId> {
        self.held_order.as_ref()
    }

    /// The execution date from which a change or deletion of a standing
    /// order applies ("terminierte Änderung", [Messages C.10.2.3.2,
    /// C.10.2.3.6]); `None`: a change from the next execution, a deletion
    /// at once.
    pub fn effective_date(&self) -> Option<Date> {
        self.effective
    }

    /// The suspension a suspension of a standing order asks for.
    pub fn suspension(&self) -> Option<&Suspension> {
        self.suspension.as_ref()
    }

    /// Whether a batch asks to be booked transaction by transaction.
    pub fn single_bookings(&self) -> bool {
        self.single_bookings
    }

    /// Whether a batch waives the Verification of Payee (`HKVOO`).
    pub fn without_payee_verification(&self) -> bool {
        self.without_payee_verification
    }

    /// What the direct debits share; `None` for transfers.
    pub fn collection(&self) -> Option<&CollectionSummary> {
        self.collection.as_ref()
    }

    /// The direct debit that is returned, the reason and the price; `None`
    /// for every other order.
    pub fn debit_return(&self) -> Option<&DebitReturnSummary> {
        self.debit_return.as_ref()
    }

    /// The entry of the trusted payees that is added, changed or removed;
    /// `None` for every other order.
    pub fn trusted_payee(&self) -> Option<&TrustedPayeeSummary> {
        self.trusted_payee.as_ref()
    }

    /// The exemption order that is submitted, changed or deleted; `None` for
    /// every other order.
    pub fn exemption_order(&self) -> Option<&ExemptionOrderSummary> {
        self.exemption_order.as_ref()
    }
}

impl fmt::Debug for OrderSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrderSummary")
            .field("kind", &self.kind)
            .field("payments", &self.payments)
            .field("execution", &self.execution)
            .field("effective", &self.effective)
            .field("single_bookings", &self.single_bookings)
            .field("without_payee_verification", &self.without_payee_verification)
            .field("collection", &self.collection)
            .field("debit_return", &self.debit_return)
            .field("trusted_payee", &self.trusted_payee)
            .field("exemption_order", &self.exemption_order)
            .finish_non_exhaustive()
    }
}
