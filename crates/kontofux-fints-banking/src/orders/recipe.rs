//! What a prepared order is written from: everything the
//! application gave and everything `prepare_*` took from the access, and
//! nothing else. Writing a recipe needs no access and gives the same
//! document, summary and conversions every time (the conversion table and
//! the writers are deterministic, the document's id is part of the recipe):
//! so a prepared order can be kept as its recipe
//! ([`PreparedOrder::to_bytes`](super::PreparedOrder::to_bytes)) and read
//! back, in another process, as exactly the order that was shown.

use std::any::Any;

use kontofux_fints::op::{
    AddTrustedPayee, BatchDirectDebit, BatchTransfer, ChangeExemptionOrder, ChangeTrustedPayee, CreateExemptionOrder,
    CreateStandingOrder, CreditTransfer, DeleteExemptionOrder, DeleteScheduledTransfer, DeleteStandingOrder,
    DirectDebit as DebitOrder, InternalTransfer, ModifyScheduledTransfer, ModifyStandingOrder, Payload,
    RemoveTrustedPayee, ReturnDirectDebit, ReturnReason, ReturnableDebit, ScheduledTransfer, StandingOrderSchedule,
    SuspendStandingOrder, Suspension,
};
use kontofux_fints::state::StateError;
use kontofux_fints::types::{AccountRef, Amount, Date, OrderId, OrderRef, SepaDescriptor, Time};

use super::checks::DocumentId;
use super::exemption::{self, ExemptionChange};
use super::prepared::{Binding, FieldConversion};
use super::summary::OrderSummary;
use super::transfer::{BatchOptions, Speed, Transfer};
use super::trusted::{self, TrustedOrder};
use super::{DebitCollection, DirectDebit, credit, debit, held, returned};
use crate::error::Error;

/// A prepared order before it is written. No `Debug`: it holds the user's
/// payment data.
pub(crate) struct Recipe {
    /// The access and parameter data the order was prepared under.
    pub(crate) binding: Binding,
    /// The identification of the document (`MsgId`, `CreDtTm`).
    pub(crate) id: DocumentId,
    /// The user's account: the debtor of a transfer, the creditor of a
    /// direct debit, the account of a held order.
    pub(crate) account: AccountRef,
    /// The holder's name the user parameter data give for the account.
    pub(crate) holder: String,
    /// The schema the document is written in, as the bank spells it;
    /// `None` for an order that writes no document (a deletion, a
    /// suspension).
    pub(crate) descriptor: Option<SepaDescriptor>,
    /// What the application gave.
    pub(crate) inputs: Inputs,
}

/// What the application gave for one kind of order.
pub(crate) enum Inputs {
    /// `prepare_transfer`.
    Transfer(Transfer, Speed),
    /// `prepare_internal_transfer`.
    Internal(Transfer),
    /// `prepare_scheduled_transfer`.
    Scheduled(Transfer, Date),
    /// `prepare_change_scheduled`: the held transfer by its id.
    ChangeScheduled { order_id: OrderId, transfer: Transfer, date: Date },
    /// `prepare_batch`.
    Batch(Vec<Transfer>, BatchOptions),
    /// `prepare_standing_order`.
    Standing(Transfer, StandingOrderSchedule),
    /// `prepare_change_standing_order`: the held order by its id and its
    /// schedule as known, the new payment and schedule.
    ChangeStanding {
        order_id: OrderId,
        held: StandingOrderSchedule,
        transfer: Transfer,
        schedule: StandingOrderSchedule,
        effective: Option<Date>,
    },
    /// `prepare_delete_scheduled`.
    DeleteScheduled { held: HeldOrder, reference: Option<OrderRef> },
    /// `prepare_delete_standing_order`: from a date, or at once.
    DeleteStanding { held: HeldOrder, effective: Option<Date>, reference: Option<OrderRef> },
    /// `prepare_suspend_standing_order`.
    SuspendStanding { held: HeldOrder, suspension: Suspension, reference: Option<OrderRef> },
    /// `prepare_debit`.
    Debit(DebitCollection, DirectDebit),
    /// `prepare_debits`.
    Debits(DebitCollection, Vec<DirectDebit>),
    /// `prepare_debit_return`, with the bank's price at that time.
    ReturnDebit {
        debit: Box<ReturnableDebit>,
        reason: Option<ReturnReason>,
        price: Option<Amount>,
        reference: Option<OrderRef>,
    },
    /// `prepare_add_trusted_payee`, `prepare_change_trusted_payee`,
    /// `prepare_remove_trusted_payee`.
    Trusted { order: Box<TrustedOrder>, reference: Option<OrderRef> },
    /// `prepare_exemption_order`, `prepare_change_exemption_order`,
    /// `prepare_delete_exemption_order`.
    Exemption { order: Box<ExemptionChange>, reference: Option<OrderRef> },
}

/// A held order as an order on it names it: the bank's id, and what the
/// bank listed with it (the schedule and execution time of a standing
/// order, the document), which the order sends back where the bank asks.
#[derive(Clone)]
pub(crate) struct HeldOrder {
    pub(crate) order_id: OrderId,
    pub(crate) schedule: Option<StandingOrderSchedule>,
    pub(crate) time: Option<Time>,
    pub(crate) document: Option<Payload>,
}

/// The operation of a written recipe, of whichever kind it is.
pub(crate) enum AnyOrder {
    Credit(CreditTransfer),
    Internal(InternalTransfer),
    Scheduled(ScheduledTransfer),
    ChangeScheduled(ModifyScheduledTransfer),
    Batch(BatchTransfer),
    Standing(CreateStandingOrder),
    ChangeStanding(ModifyStandingOrder),
    Debit(DebitOrder),
    Debits(BatchDirectDebit),
    DeleteScheduled(DeleteScheduledTransfer),
    DeleteStanding(DeleteStandingOrder),
    SuspendStanding(SuspendStandingOrder),
    ReturnDebit(ReturnDirectDebit),
    AddTrusted(AddTrustedPayee),
    ChangeTrusted(ChangeTrustedPayee),
    RemoveTrusted(RemoveTrustedPayee),
    CreateExemption(CreateExemptionOrder),
    ChangeExemption(ChangeExemptionOrder),
    DeleteExemption(DeleteExemptionOrder),
}

impl AnyOrder {
    /// The operation as `O`, if it is one.
    pub(crate) fn into<O: 'static>(self) -> Option<O> {
        let order: Box<dyn Any> = match self {
            Self::Credit(order) => Box::new(order),
            Self::Internal(order) => Box::new(order),
            Self::Scheduled(order) => Box::new(order),
            Self::ChangeScheduled(order) => Box::new(order),
            Self::Batch(order) => Box::new(order),
            Self::Standing(order) => Box::new(order),
            Self::ChangeStanding(order) => Box::new(order),
            Self::Debit(order) => Box::new(order),
            Self::Debits(order) => Box::new(order),
            Self::DeleteScheduled(order) => Box::new(order),
            Self::DeleteStanding(order) => Box::new(order),
            Self::SuspendStanding(order) => Box::new(order),
            Self::ReturnDebit(order) => Box::new(order),
            Self::AddTrusted(order) => Box::new(order),
            Self::ChangeTrusted(order) => Box::new(order),
            Self::RemoveTrusted(order) => Box::new(order),
            Self::CreateExemption(order) => Box::new(order),
            Self::ChangeExemption(order) => Box::new(order),
            Self::DeleteExemption(order) => Box::new(order),
        };
        order.downcast().ok().map(|order| *order)
    }
}

/// A written recipe: the operation with its document, and what the user
/// confirms.
pub(crate) struct Writing {
    pub(crate) order: AnyOrder,
    pub(crate) summary: OrderSummary,
    pub(crate) conversions: Vec<FieldConversion>,
}

impl Recipe {
    /// Writes the order: every check of its fields, the conversions, the
    /// document.
    ///
    /// # Errors
    ///
    /// [`Error::Field`] for a field that breaks its rules,
    /// [`Error::NotOffered`] for a schema this library does not write,
    /// [`Error::Document`] for a document that cannot be written.
    pub(crate) fn write(&self) -> Result<Writing, Error> {
        match &self.inputs {
            Inputs::Transfer(transfer, speed) => credit::write_transfer(self, transfer, *speed),
            Inputs::Internal(transfer) => credit::write_internal(self, transfer),
            Inputs::Scheduled(transfer, date) => credit::write_scheduled(self, transfer, *date),
            Inputs::ChangeScheduled { order_id, transfer, date } => {
                credit::write_change_scheduled(self, order_id, transfer, *date)
            }
            Inputs::Batch(transfers, options) => credit::write_batch(self, transfers, options),
            Inputs::Standing(transfer, schedule) => credit::write_standing(self, transfer, schedule),
            Inputs::ChangeStanding { order_id, held, transfer, schedule, effective } => {
                credit::write_change_standing(self, order_id, (held, *effective), transfer, schedule)
            }
            Inputs::Debit(collection, debit) => debit::write(self, collection, std::slice::from_ref(debit), false),
            Inputs::Debits(collection, debits) => debit::write(self, collection, debits, true),
            Inputs::DeleteScheduled { held, reference } => held::write_delete_scheduled(self, held, reference),
            Inputs::DeleteStanding { held, effective, reference } => {
                held::write_delete_standing(self, held, *effective, reference)
            }
            Inputs::SuspendStanding { held, suspension, reference } => {
                held::write_suspend_standing(self, held, suspension, reference)
            }
            Inputs::ReturnDebit { debit, reason, price, reference } => {
                returned::write_return_debit(self, debit, (*reason, *price), reference)
            }
            Inputs::Trusted { order, reference } => trusted::write(self, order, reference),
            Inputs::Exemption { order, reference } => exemption::write(self, order, reference),
        }
    }

    /// The schema of the document the recipe writes.
    ///
    /// # Errors
    ///
    /// [`Error::State`] for a recipe of an order with a document but
    /// without its schema, which `prepare_*` never makes.
    pub(crate) fn schema(&self) -> Result<&SepaDescriptor, Error> {
        self.descriptor.as_ref().ok_or(Error::State(StateError::Corrupt))
    }
}
