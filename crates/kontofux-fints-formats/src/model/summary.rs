//! What a statement says in figures besides its balances and entries: the
//! credit lines of a balance and the totals of the entries.

use std::fmt;

use super::DateTime;
use crate::types::{Amount, Date, Decimal};

/// A credit line of the account, as a balance gives it (camt `CdtLine`,
/// DFÜ agreement appendix 3, 7.1.5).
#[derive(Clone, PartialEq, Eq)]
pub struct CreditLine {
    pub(crate) included: bool,
    pub(crate) kind: Option<String>,
    pub(crate) amount: Option<Amount>,
    pub(crate) date: Option<Date>,
}

impl CreditLine {
    /// Whether the balance includes the credit line (`Incl`).
    pub fn is_included(&self) -> bool {
        self.included
    }

    /// The kind of credit line (`Tp`), as a code or in the bank's own
    /// terms; not in version 02.
    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    /// The amount of the credit line.
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }

    /// The day the credit line refers to; not in version 02.
    pub fn date(&self) -> Option<Date> {
        self.date
    }
}

impl fmt::Debug for CreditLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreditLine")
            .field("included", &self.included)
            .field("amount", &self.amount)
            .finish_non_exhaustive()
    }
}

/// How many entries of a kind a statement has, and their sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    pub(crate) count: Option<u64>,
    pub(crate) sum: Option<Decimal>,
}

impl Totals {
    /// The number of entries.
    pub fn count(&self) -> Option<u64> {
        self.count
    }

    /// The sum of their amounts, without a sign, in the currency of the
    /// statement.
    pub fn sum(&self) -> Option<Decimal> {
        self.sum
    }
}

/// The totals a statement states for its entries (camt `TxsSummry`; MT942
/// `:90D:` and `:90C:`). They are the bank's figures: of a statement over
/// several pages they may be those of all pages, and only those of an MT942
/// are checked against the entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    pub(crate) all: Option<Totals>,
    pub(crate) credits: Option<Totals>,
    pub(crate) debits: Option<Totals>,
    pub(crate) net: Option<Decimal>,
}

impl Summary {
    /// The totals of all entries (`TtlNtries`). Not in MT942.
    pub fn all(&self) -> Option<Totals> {
        self.all
    }

    /// The totals of the credit entries (`TtlCdtNtries`; `:90C:`).
    pub fn credits(&self) -> Option<Totals> {
        self.credits
    }

    /// The totals of the debit entries (`TtlDbtNtries`; `:90D:`).
    pub fn debits(&self) -> Option<Totals> {
        self.debits
    }

    /// The credits less the debits, where the bank states it
    /// (`TtlNtries/TtlNetNtry`): negative for a net debit.
    pub fn net(&self) -> Option<Decimal> {
        self.net
    }
}

/// The parts of a statement few banks fill.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct MoreStatement {
    pub created_at: Option<DateTime>,
    pub period: Option<super::TimeRange>,
    pub summary: Option<Summary>,
    pub interest: Vec<super::Interest>,
}
