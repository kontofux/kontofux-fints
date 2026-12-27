//! Returning a direct debit as its payer (`HKDSW`, "Lastschriftwiderspruch"
//! [Messages C.10.2.5.2]) through prepare, review and submit like every
//! other order.

use std::fmt;

use kontofux_fints::op::{ReturnDirectDebit, ReturnReason, ReturnableDebit};
use kontofux_fints::types::{Amount, OrderRef};

use super::prepared::PreparedOrder;
use super::recipe::{AnyOrder, Inputs, Recipe, Writing};
use super::summary::{OrderKind, OrderSummary, Payment};
use super::{Ready, document, holder_of};
use crate::error::{Error, Field, FieldError, FieldProblem};

/// The return of a direct debit, as the user confirms it.
#[derive(Clone, PartialEq, Eq)]
pub struct DebitReturnSummary {
    pub(crate) debit: ReturnableDebit,
    pub(crate) reason: Option<ReturnReason>,
    pub(crate) price: Option<Amount>,
}

impl DebitReturnSummary {
    /// The debit that is returned, with everything the bank is told of it.
    pub fn debit(&self) -> &ReturnableDebit {
        &self.debit
    }

    /// The reason given to the bank.
    pub fn reason(&self) -> Option<ReturnReason> {
        self.reason
    }

    /// What the bank charges for a return, where its parameter data say so
    /// ("Rückgabepreis"). `None` does not mean that it is free, and the
    /// creditor may charge a fee of its own.
    pub fn price(&self) -> Option<Amount> {
        self.price
    }
}

impl fmt::Debug for DebitReturnSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DebitReturnSummary").field("debit", &self.debit).field("reason", &self.reason).finish()
    }
}

/// `prepare_debit_return`.
pub(crate) fn return_debit(
    ready: &Ready<'_>,
    debit: &ReturnableDebit,
    reason: Option<ReturnReason>,
    reference: Option<OrderRef>,
) -> Result<PreparedOrder<ReturnDirectDebit>, Error> {
    ready.capacity()?;
    let returns = ready.state.capabilities().debit_returns();
    if let Some(returns) = &returns {
        identified(debit, returns.order_data_required)?;
    }
    let price = returns.and_then(|returns| returns.price);
    let inputs = Inputs::ReturnDebit { debit: Box::new(debit.clone()), reason, price, reference };
    ready.prepare_for(debit.account(), &holder_of(ready.state, debit.account()), None, inputs)
}

/// Refuses a debit without what the bank identifies it by ("Senden der
/// Auftragsdaten erforderlich" [Messages C.10.2.5.2]), naming what is
/// missing.
fn identified(debit: &ReturnableDebit, by_data: bool) -> Result<(), FieldError> {
    let creditor = debit.creditor_account();
    let known = match by_data {
        true => vec![
            (Field::CreditorName, debit.creditor_name().is_some_and(|name| !name.trim().is_empty())),
            (Field::CreditorIban, creditor.is_some_and(|account| account.iban().is_some())),
            (Field::CreditorBic, creditor.is_some_and(|account| account.bic().is_some())),
        ],
        false => vec![(Field::DebitId, debit.order_id().is_some())],
    };
    match known.into_iter().find(|(_, known)| !known) {
        Some((field, _)) => Err(FieldError::new(field, FieldProblem::Missing)),
        None => Ok(()),
    }
}

/// The return of `debit`. What it pays back is shown as its payment, with
/// the creditor as the other party.
pub(super) fn write_return_debit(
    recipe: &Recipe,
    debit: &ReturnableDebit,
    (reason, price): (Option<ReturnReason>, Option<Amount>),
    reference: &Option<OrderRef>,
) -> Result<Writing, Error> {
    document::own(&recipe.account)?;
    let mut op = ReturnDirectDebit::new(debit);
    if let Some(reason) = reason {
        op = op.because(reason);
    }
    if let Some(reference) = reference {
        op = op.with_reference(reference.clone());
    }
    let creditor = debit.creditor_account();
    let payment = creditor.and_then(|account| account.iban()).map(|iban| Payment {
        name: debit.creditor_name().unwrap_or_default().to_owned(),
        iban: iban.clone(),
        bic: creditor.and_then(|account| account.bic()).cloned(),
        amount: debit.amount(),
        purpose: debit.purpose().map(str::to_owned),
        end_to_end_id: debit.end_to_end_id().map(str::to_owned),
        mandate: None,
    });
    let payments = payment.into_iter().collect();
    let mut summary = OrderSummary::new(OrderKind::ReturnDirectDebit, recipe, recipe.holder.clone(), payments);
    summary.message_id = String::new();
    summary.held_order = debit.order_id().cloned();
    summary.debit_return = Some(DebitReturnSummary { debit: debit.clone(), reason, price });
    Ok(Writing { order: AnyOrder::ReturnDebit(op), summary, conversions: Vec::new() })
}
