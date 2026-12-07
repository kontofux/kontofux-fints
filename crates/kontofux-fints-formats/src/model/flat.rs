//! The flat view of a statement: one item per transaction, derived from the
//! two levels of the model.

use super::details::{NO_REFERENCES, NO_REMITTANCE};
use super::{Entry, EntryStatus, Party, References, Remittance, Statement, TransactionDetails};
use crate::types::{Amount, Date};

/// One transaction of a statement in the flat view
/// ([`Statement::transactions`]): a transaction of an entry together with
/// the entry it was booked in, or an entry without details on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transaction<'a> {
    entry: &'a Entry,
    details: Option<&'a TransactionDetails>,
}

impl<'a> Transaction<'a> {
    /// The entry the transaction was booked in.
    pub fn entry(&self) -> &'a Entry {
        self.entry
    }

    /// The transaction's details; `None` for an entry without any.
    pub fn details(&self) -> Option<&'a TransactionDetails> {
        self.details
    }

    /// The amount booked for the transaction, in the account's currency:
    /// the entry's amount where the entry is not split into several
    /// transactions ("in the case of single entries `<Amt>` and
    /// `<NtryDtls><TxDtls><Amt>` have the same value", DFÜ agreement
    /// appendix 3, 7.1.7), the transaction's own
    /// [`TransactionDetails::amount`] for a transaction of a batch. `None`
    /// for a transaction of a batch that gives no amount of its own. Never
    /// the amount in another currency or before charges (see
    /// [`TransactionDetails::settlement_amount`]).
    pub fn amount(&self) -> Option<Amount> {
        if self.entry.transactions().len() <= 1 {
            return Some(self.entry.amount());
        }
        self.details.and_then(TransactionDetails::amount)
    }

    /// The entry's status.
    pub fn status(&self) -> EntryStatus {
        self.entry.status()
    }

    /// The entry's booking date.
    pub fn booking_date(&self) -> Option<Date> {
        self.entry.booking_date()
    }

    /// The entry's value date.
    pub fn value_date(&self) -> Option<Date> {
        self.entry.value_date()
    }

    /// Whether the entry is a reversal.
    pub fn is_reversal(&self) -> bool {
        self.entry.is_reversal()
    }

    /// The transaction's references; empty without details.
    pub fn references(&self) -> &'a References {
        self.details.map_or(&NO_REFERENCES, TransactionDetails::references)
    }

    /// The transaction's counterparty.
    pub fn counterparty(&self) -> Option<&'a Party> {
        self.details?.counterparty()
    }

    /// The transaction's remittance information; empty without details.
    pub fn remittance(&self) -> &'a Remittance {
        self.details.map_or(&NO_REMITTANCE, TransactionDetails::remittance)
    }
}

impl Statement {
    /// The flat view: every transaction of every entry, in document order,
    /// each with the entry it was booked in; an entry without details
    /// appears once, on its own. The entries themselves are
    /// [`Statement::entries`].
    pub fn transactions(&self) -> impl Iterator<Item = Transaction<'_>> {
        self.entries.iter().flat_map(|entry| {
            let only = entry.transactions().is_empty().then_some(Transaction { entry, details: None });
            let each = entry.transactions().iter().map(move |details| Transaction { entry, details: Some(details) });
            only.into_iter().chain(each)
        })
    }
}
