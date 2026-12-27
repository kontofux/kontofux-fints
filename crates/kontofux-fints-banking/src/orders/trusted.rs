//! Changing the user's trusted payees ("PSD2 Whitelist" [Messages C.11.4]):
//! adding (`HKPWE`), changing (`HKPWA`) and removing (`HKPWL`) an entry
//! through prepare, review and submit like every other order.
//!
//! An entry lowers the authentication of later payments, so the user
//! confirms the payee and its account as with a transfer.

use std::fmt;

use kontofux_fints::op::{
    AddTrustedPayee, ChangeTrustedPayee, OrderReceipt, RemoveTrustedPayee, TrustedPayee, TrustedPayeeDetails,
};
use kontofux_fints::state::Account;
use kontofux_fints::types::{AccountRef, OrderRef};

use super::checks::Checked;
use super::prepared::PreparedOrder;
use super::recipe::{AnyOrder, Inputs, Recipe, Writing};
use super::summary::{OrderKind, OrderSummary};
use super::{Ready, document};
use crate::error::{Error, Field};
use crate::plan::Request;

/// A change of the user's trusted payees, as the user confirms it.
#[derive(Clone, PartialEq, Eq)]
pub struct TrustedPayeeSummary {
    pub(crate) entry: Option<TrustedPayee>,
    pub(crate) details: Option<TrustedPayeeDetails>,
}

impl TrustedPayeeSummary {
    /// The entry that is changed or removed, as the bank listed it; `None`
    /// for a new one.
    pub fn entry(&self) -> Option<&TrustedPayee> {
        self.entry.as_ref()
    }

    /// The payee that is trusted from then on: payments to its account may
    /// need no TAN. `None` for a removal.
    pub fn details(&self) -> Option<&TrustedPayeeDetails> {
        self.details.as_ref()
    }
}

impl fmt::Debug for TrustedPayeeSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrustedPayeeSummary").field("entry", &self.entry).field("details", &self.details).finish()
    }
}

/// What an order does to the trusted payees.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum TrustedOrder {
    Add(TrustedPayeeDetails),
    Change(TrustedPayee, TrustedPayeeDetails),
    Remove(TrustedPayee),
}

/// `prepare_add_trusted_payee`.
pub(crate) fn add_trusted_payee(
    ready: &Ready<'_>,
    account: &Account,
    details: &TrustedPayeeDetails,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<AddTrustedPayee>, Error> {
    ready.capacity()?;
    prepare(ready, account, TrustedOrder::Add(named(details)), reference)
}

/// `prepare_change_trusted_payee`.
pub(crate) fn change_trusted_payee(
    ready: &Ready<'_>,
    account: &Account,
    entry: &TrustedPayee,
    details: &TrustedPayeeDetails,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<ChangeTrustedPayee>, Error> {
    ready.capacity()?;
    prepare(ready, account, TrustedOrder::Change(listed_payee(entry), named(details)), reference)
}

/// `prepare_remove_trusted_payee`.
pub(crate) fn remove_trusted_payee(
    ready: &Ready<'_>,
    account: &Account,
    entry: &TrustedPayee,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<RemoveTrustedPayee>, Error> {
    ready.capacity()?;
    prepare(ready, account, TrustedOrder::Remove(listed_payee(entry)), reference)
}

fn prepare<O: Request<Value = OrderReceipt>>(
    ready: &Ready<'_>,
    account: &Account,
    order: TrustedOrder,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<O>, Error> {
    let inputs = Inputs::Trusted { order: Box::new(order), reference };
    ready.prepare_for(account.reference(), account.holder(), None, inputs)
}

/// The details with the entry's name spelled out, as it will be sent.
fn named(details: &TrustedPayeeDetails) -> TrustedPayeeDetails {
    let entry_name = details.entry_name().to_owned();
    details.clone().called(entry_name)
}

/// The entry as an order on it names and shows it: of its account IBAN and
/// BIC.
fn listed_payee(entry: &TrustedPayee) -> TrustedPayee {
    let mut kept = TrustedPayee::from_id(entry.id().clone());
    if let Some(entry_name) = entry.entry_name() {
        kept = kept.with_entry_name(entry_name);
    }
    if let Some(name) = entry.name() {
        kept = kept.with_name(name);
    }
    if let Some((iban, account)) = entry.account().and_then(|account| Some((account.iban()?, account))) {
        kept = kept.with_account(AccountRef::sepa(iban.clone(), account.bic().cloned()));
    }
    kept
}

/// Whether `shown`, the entry an order changes or removes, is `listed`.
pub(crate) fn is_listed_payee(listed: &TrustedPayee, shown: &TrustedPayee) -> bool {
    listed_payee(listed) == *shown
}

/// The order on the trusted payees. It pays nothing, so the summary has no
/// payments.
pub(super) fn write(recipe: &Recipe, order: &TrustedOrder, reference: &Option<OrderRef>) -> Result<Writing, Error> {
    document::own(&recipe.account)?;
    let account = &recipe.account;
    let referred = reference.clone();
    let (kind, op, entry, details) = match order {
        TrustedOrder::Add(details) => {
            check(None, details)?;
            let mut op = AddTrustedPayee::new(account.clone(), details.clone());
            if let Some(reference) = referred {
                op = op.with_reference(reference);
            }
            (OrderKind::AddTrustedPayee, AnyOrder::AddTrusted(op), None, Some(details))
        }
        TrustedOrder::Change(entry, details) => {
            check(Some(entry), details)?;
            let mut op = ChangeTrustedPayee::new(account.clone(), entry, details.clone());
            if let Some(reference) = referred {
                op = op.with_reference(reference);
            }
            (OrderKind::ChangeTrustedPayee, AnyOrder::ChangeTrusted(op), Some(entry), Some(details))
        }
        TrustedOrder::Remove(entry) => {
            let mut op = RemoveTrustedPayee::new(account.clone(), entry);
            if let Some(reference) = referred {
                op = op.with_reference(reference);
            }
            (OrderKind::RemoveTrustedPayee, AnyOrder::RemoveTrusted(op), Some(entry), None)
        }
    };
    let mut summary = OrderSummary::new(kind, recipe, recipe.holder.clone(), Vec::new());
    summary.message_id = String::new();
    summary.held_order = entry.map(|entry| entry.id().clone());
    summary.trusted_payee = Some(TrustedPayeeSummary { entry: entry.cloned(), details: details.cloned() });
    Ok(Writing { order: op, summary, conversions: Vec::new() })
}

/// Refuses names the order cannot carry, by field and never cut: the
/// payee's name as in a transfer to it (the DK set), unless the bank lists
/// it so already, and the user's own name for the entry as the protocol
/// allows it.
fn check(entry: Option<&TrustedPayee>, details: &TrustedPayeeDetails) -> Result<(), Error> {
    let checked = Checked::default();
    if entry.is_none_or(|entry| entry.name() != Some(details.name())) {
        checked.name(Field::PayeeName, details.name())?;
    }
    checked.text(Field::EntryName, details.entry_name())?;
    Ok(())
}
