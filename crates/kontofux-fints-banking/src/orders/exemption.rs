//! The user's exemption orders ("Freistellungsaufträge" [Messages C.9.1]):
//! submitting (`HKFRA`), changing (`HKFRN`) and deleting (`HKFRL`) one
//! through prepare, review and submit like every other order.

use std::fmt;

use kontofux_fints::error::NotOffered;
use kontofux_fints::op::{
    ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder, ExemptionKind, ExemptionOrder,
    ExemptionOrderDetails, MaritalStatus, OrderReceipt,
};
use kontofux_fints::state::Account;
use kontofux_fints::types::{Currency, OrderRef, SegmentId};

use super::prepared::PreparedOrder;
use super::recipe::{AnyOrder, Inputs, Recipe, Writing};
use super::summary::{OrderKind, OrderSummary};
use super::{Ready, document};
use crate::error::{Error, Field, FieldError, FieldProblem};
use crate::plan::Request;

/// An order on the user's exemption orders, as the user confirms it.
#[derive(Clone, PartialEq, Eq)]
pub struct ExemptionOrderSummary {
    pub(crate) order: Option<ExemptionOrder>,
    pub(crate) details: Option<ExemptionOrderDetails>,
    pub(crate) partner_consent: bool,
}

impl ExemptionOrderSummary {
    /// The exemption order that is changed or deleted, with what the bank
    /// is told of it (not what was used or is left, nor the accounts);
    /// `None` for a new one.
    pub fn order(&self) -> Option<&ExemptionOrder> {
        self.order.as_ref()
    }

    /// What the user declares from then on; `None` for a deletion.
    pub fn details(&self) -> Option<&ExemptionOrderDetails> {
        self.details.as_ref()
    }

    /// Whether the bank is told that the user acts with the partner's
    /// agreement: always for a joint order, never for another.
    pub fn partner_consent(&self) -> bool {
        self.partner_consent
    }
}

impl fmt::Debug for ExemptionOrderSummary {
    /// Nothing of it: all of it is the user's tax data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExemptionOrderSummary").finish_non_exhaustive()
    }
}

/// What an order does to the exemption orders.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ExemptionChange {
    Create(ExemptionOrderDetails),
    Change(ExemptionOrder, ExemptionOrderDetails),
    /// With whether the partner agrees.
    Delete(ExemptionOrder, bool),
}

/// `prepare_exemption_order`.
pub(crate) fn create_exemption_order(
    ready: &Ready<'_>,
    account: &Account,
    details: &ExemptionOrderDetails,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<CreateExemptionOrder>, Error> {
    prepare(ready, account, ExemptionChange::Create(details.clone()), reference)
}

/// `prepare_change_exemption_order`.
pub(crate) fn change_exemption_order(
    ready: &Ready<'_>,
    account: &Account,
    order: &ExemptionOrder,
    details: &ExemptionOrderDetails,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<ChangeExemptionOrder>, Error> {
    let order = changeable(order, SegmentId::from_static("HKFRN"))?;
    prepare(ready, account, ExemptionChange::Change(order, details.clone()), reference)
}

/// `prepare_delete_exemption_order`.
pub(crate) fn delete_exemption_order(
    ready: &Ready<'_>,
    account: &Account,
    order: &ExemptionOrder,
    partner_consent: bool,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<DeleteExemptionOrder>, Error> {
    let order = changeable(order, SegmentId::from_static("HKFRL"))?;
    let joint = order.marital_status().is_some_and(MaritalStatus::is_joint);
    prepare(ready, account, ExemptionChange::Delete(order, joint && partner_consent), reference)
}

fn prepare<O: Request<Value = OrderReceipt>>(
    ready: &Ready<'_>,
    account: &Account,
    order: ExemptionChange,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<O>, Error> {
    ready.capacity()?;
    let inputs = Inputs::Exemption { order: Box::new(order), reference };
    ready.prepare_for(account.reference(), account.holder(), None, inputs)
}

/// The order as an order on it names and shows it; `None` for one that no
/// order can name: a certificate, or one without the bank's id or an
/// amount, or that may be held at another institution
/// ([`ExemptionOrder::bank_is_unclear`]).
fn named(order: &ExemptionOrder) -> Option<ExemptionOrder> {
    let amount = order.amount().filter(|_| order.kind() == ExemptionKind::Order)?;
    if order.bank_is_unclear() {
        return None;
    }
    let mut named = ExemptionOrder::new(order.id()?.clone(), order.valid_from(), amount);
    if let Some(bank) = order.bank() {
        named = named.at_bank(bank.clone());
    }
    if let Some(date) = order.valid_to() {
        named = named.with_valid_to(date);
    }
    if let Some(status) = order.marital_status() {
        named = named.with_marital_status(status);
    }
    if let Some(date) = order.submitted() {
        named = named.with_submitted(date);
    }
    Some(named)
}

fn changeable(order: &ExemptionOrder, segment: SegmentId) -> Result<ExemptionOrder, Error> {
    let what = "a change or deletion of a certificate, or of an exemption order the bank lists without its id, amount or institution's bank code";
    named(order).ok_or(Error::NotOffered(NotOffered::NotAllowed { segment, what }))
}

/// Whether `shown`, the order an order changes or deletes, is `listed`: a
/// marital status the bank did not list is the user's to say.
pub(crate) fn is_listed_exemption(listed: &ExemptionOrder, shown: &ExemptionOrder) -> bool {
    let listed = named(listed).map(|listed| match (listed.marital_status(), shown.marital_status()) {
        (None, Some(status)) => listed.with_marital_status(status),
        _ => listed,
    });
    listed.as_ref() == Some(shown)
}

/// The order on the exemption orders. It pays nothing, so the summary has
/// no payments.
pub(super) fn write(recipe: &Recipe, order: &ExemptionChange, reference: &Option<OrderRef>) -> Result<Writing, Error> {
    document::own(&recipe.account)?;
    let account = &recipe.account;
    let referred = reference.clone();
    let (kind, op, shown) = match order {
        ExemptionChange::Create(details) => {
            check(details)?;
            let mut op = CreateExemptionOrder::new(account.clone(), details.clone());
            if let Some(reference) = referred {
                op = op.with_reference(reference);
            }
            (OrderKind::CreateExemptionOrder, AnyOrder::CreateExemption(op), summary(None, Some(details)))
        }
        ExemptionChange::Change(order, details) => {
            check(details)?;
            let mut op = ChangeExemptionOrder::new(account.clone(), order, details.clone());
            if let Some(reference) = referred {
                op = op.with_reference(reference);
            }
            (OrderKind::ChangeExemptionOrder, AnyOrder::ChangeExemption(op), summary(Some(order), Some(details)))
        }
        ExemptionChange::Delete(order, partner_consent) => {
            let status = order.marital_status();
            let status = status.ok_or(FieldError::new(Field::MaritalStatus, FieldProblem::Missing))?;
            agreed(status, *partner_consent)?;
            let mut op = DeleteExemptionOrder::new(account.clone(), order);
            if *partner_consent {
                op = op.with_partner_consent();
            }
            if let Some(reference) = referred {
                op = op.with_reference(reference);
            }
            let shown = ExemptionOrderSummary { partner_consent: *partner_consent, ..summary(Some(order), None) };
            (OrderKind::DeleteExemptionOrder, AnyOrder::DeleteExemption(op), shown)
        }
    };
    let mut summary = OrderSummary::new(kind, recipe, recipe.holder.clone(), Vec::new());
    summary.message_id = String::new();
    summary.held_order = shown.order().and_then(|order| order.id()).cloned();
    summary.exemption_order = Some(shown);
    Ok(Writing { order: op, summary, conversions: Vec::new() })
}

fn summary(order: Option<&ExemptionOrder>, details: Option<&ExemptionOrderDetails>) -> ExemptionOrderSummary {
    ExemptionOrderSummary {
        order: order.cloned(),
        details: details.cloned(),
        partner_consent: details.is_some_and(ExemptionOrderDetails::partner_consent),
    }
}

/// Refuses by field what no bank can accept; legal limits are the bank's to
/// judge.
fn check(details: &ExemptionOrderDetails) -> Result<(), FieldError> {
    let amount = details.amount();
    if amount.currency != Currency::EUR {
        return Err(FieldError::new(Field::Amount, FieldProblem::NotEuro));
    }
    if amount.value.is_negative() || amount.value.to_minor_units(2).is_none() {
        return Err(FieldError::new(Field::Amount, FieldProblem::NotAllowed));
    }
    if details.valid_to().is_some_and(|valid_to| valid_to < details.valid_from()) {
        return Err(FieldError::new(Field::ValidTo, FieldProblem::NotAllowed));
    }
    agreed(details.marital_status(), details.partner_consent())
}

/// A joint order needs the partner's agreement.
fn agreed(status: MaritalStatus, partner_consent: bool) -> Result<(), FieldError> {
    match status.is_joint() && !partner_consent {
        true => Err(FieldError::new(Field::PartnerConsent, FieldProblem::Missing)),
        false => Ok(()),
    }
}
