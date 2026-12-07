//! Orders on orders the bank holds that write no document of their own:
//! deleting a scheduled transfer (`HKCSL`), suspending (`HKCDU`) and
//! deleting (`HKCDL`) a standing order. They go through prepare, review and
//! submit like every other order, with the application's reference, so
//! that the record names them.
//!
//! What the bank lists with the held order (its document, the schedule and
//! execution time of a standing order) is part of the prepared order: the
//! order sends it back where the bank asks for it [Messages C.10.2.2.4,
//! C.10.2.3.3, C.10.2.3.6], and the summary shows what the held order pays.

use std::ops::RangeInclusive;

use kontofux_fints::op::{
    DeleteScheduledTransfer, DeleteStandingOrder, PendingTransfer, StandingOrder, SuspendStandingOrder, Suspension,
};
use kontofux_fints::types::{AccountRef, Date, OrderRef};

use super::checks;
use super::credit::held_id;
use super::prepared::PreparedOrder;
use super::recipe::{AnyOrder, HeldOrder, Inputs, Recipe, Writing};
use super::summary::{OrderKind, OrderSummary};
use super::{Ready, holder_of};
use crate::error::Error;
use crate::listed;

/// From when a change or deletion of a standing order applies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Effective {
    /// A change from the next execution, a deletion at once.
    #[default]
    Now,
    /// From this execution date of the order on ("terminierte Änderung",
    /// "Löschung terminierbar" [Messages C.10.2.3.2, C.10.2.3.6]): only
    /// where the bank allows it, within its lead days for the order
    /// ([`Capabilities::standing_order_changes`](crate::Capabilities::standing_order_changes),
    /// [`Capabilities::standing_order_deletion`](crate::Capabilities::standing_order_deletion)).
    /// That the date is one the order is executed on is the bank's to
    /// check.
    From(Date),
}

impl Effective {
    /// The date, checked against the bank's `lead` days from `today`.
    pub(super) fn checked(self, today: Date, lead: Option<RangeInclusive<u16>>) -> Result<Option<Date>, Error> {
        match self {
            Self::Now => Ok(None),
            Self::From(date) => checks::execution_date(date, today, lead).map(|()| Some(date)),
        }
    }
}

/// `prepare_delete_scheduled`.
pub(crate) fn delete_scheduled(
    ready: &Ready<'_>,
    pending: &PendingTransfer,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<DeleteScheduledTransfer>, Error> {
    ready.capacity()?;
    let order_id = held_id(pending.order_id(), "HKCSL")?;
    let held = HeldOrder { order_id, schedule: None, time: None, document: pending.document().cloned() };
    prepare(ready, pending.account(), Inputs::DeleteScheduled { held, reference })
}

/// `prepare_delete_standing_order`: at once, or from a date within the
/// bank's lead days for deletions.
pub(crate) fn delete_standing_order(
    ready: &Ready<'_>,
    standing: &StandingOrder,
    effective: Effective,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<DeleteStandingOrder>, Error> {
    ready.capacity()?;
    let deletion = ready.state.capabilities().standing_order_deletion();
    let effective = effective.checked(ready.today, deletion.map(|rules| rules.min_lead_days..=rules.max_lead_days))?;
    let held = standing_held(standing, "HKCDL")?;
    prepare(ready, standing.account(), Inputs::DeleteStanding { held, effective, reference })
}

/// `prepare_suspend_standing_order`.
pub(crate) fn suspend_standing_order(
    ready: &Ready<'_>,
    standing: &StandingOrder,
    suspension: Suspension,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<SuspendStandingOrder>, Error> {
    ready.capacity()?;
    let held = standing_held(standing, "HKCDU")?;
    prepare(ready, standing.account(), Inputs::SuspendStanding { held, suspension, reference })
}

/// The standing order as the order on it names it; one listed without an
/// order id cannot be named [Messages C.10.2.3.3, C.10.2.3.6].
fn standing_held(standing: &StandingOrder, segment: &'static str) -> Result<HeldOrder, Error> {
    Ok(HeldOrder {
        order_id: held_id(standing.order_id(), segment)?,
        schedule: Some(standing.schedule().clone()),
        time: standing.execution_time(),
        document: standing.document().cloned(),
    })
}

fn prepare<O: crate::plan::Request>(
    ready: &Ready<'_>,
    account: &AccountRef,
    inputs: Inputs,
) -> Result<PreparedOrder<O>, Error> {
    ready.prepare_for(account, &holder_of(ready.state, account), None, inputs)
}

/// The deletion of the held transfer.
pub(super) fn write_delete_scheduled(
    recipe: &Recipe,
    held: &HeldOrder,
    reference: &Option<OrderRef>,
) -> Result<Writing, Error> {
    let mut pending = PendingTransfer::from_order_id(recipe.account.clone(), held.order_id.clone());
    if let Some(document) = &held.document {
        pending = pending.with_document(document.clone());
    }
    let mut op = DeleteScheduledTransfer::new(&pending);
    if let Some(reference) = reference {
        op = op.with_reference(reference.clone());
    }
    let summary = summary(recipe, OrderKind::DeleteScheduledTransfer, held);
    Ok(Writing { order: AnyOrder::DeleteScheduled(op), summary, conversions: Vec::new() })
}

/// The deletion of the held standing order, at once or from `effective`.
pub(super) fn write_delete_standing(
    recipe: &Recipe,
    held: &HeldOrder,
    effective: Option<Date>,
    reference: &Option<OrderRef>,
) -> Result<Writing, Error> {
    let mut op = DeleteStandingOrder::new(&standing_order(recipe, held)?);
    if let Some(date) = effective {
        op = op.effective(date);
    }
    if let Some(reference) = reference {
        op = op.with_reference(reference.clone());
    }
    let mut summary = summary(recipe, OrderKind::DeleteStandingOrder, held);
    summary.effective = effective;
    Ok(Writing { order: AnyOrder::DeleteStanding(op), summary, conversions: Vec::new() })
}

/// The suspension of the held standing order.
pub(super) fn write_suspend_standing(
    recipe: &Recipe,
    held: &HeldOrder,
    suspension: &Suspension,
    reference: &Option<OrderRef>,
) -> Result<Writing, Error> {
    let mut op = SuspendStandingOrder::new(&standing_order(recipe, held)?, suspension.clone());
    if let Some(reference) = reference {
        op = op.with_reference(reference.clone());
    }
    let mut summary = summary(recipe, OrderKind::SuspendStandingOrder, held);
    summary.suspension = Some(suspension.clone());
    Ok(Writing { order: AnyOrder::SuspendStanding(op), summary, conversions: Vec::new() })
}

/// The held standing order as the protocol library names it.
fn standing_order(recipe: &Recipe, held: &HeldOrder) -> Result<StandingOrder, Error> {
    let schedule = held.schedule.clone().ok_or(Error::State(kontofux_fints::state::StateError::Corrupt))?;
    let mut order = StandingOrder::from_order_id(recipe.account.clone(), held.order_id.clone(), schedule);
    if let Some(document) = &held.document {
        order = order.with_document(document.clone());
    }
    if let Some(time) = held.time {
        order = order.with_execution_time(time);
    }
    Ok(order)
}

/// What the order on `held` shows: the held order, and what it pays where
/// its document is known and readable.
fn summary(recipe: &Recipe, kind: OrderKind, held: &HeldOrder) -> OrderSummary {
    let content = listed::read(held.document.as_ref()).ok();
    let ordering_name = content.as_ref().map_or_else(|| recipe.holder.clone(), |c| c.ordering_name.clone());
    let payments = content.as_ref().map(|content| vec![content.payment.clone()]).unwrap_or_default();
    let mut summary = OrderSummary::new(kind, recipe, ordering_name, payments);
    summary.message_id = String::new();
    summary.execution = content.and_then(|content| content.execution_date);
    summary.schedule = held.schedule.clone();
    summary.held_order = Some(held.order_id.clone());
    summary
}
