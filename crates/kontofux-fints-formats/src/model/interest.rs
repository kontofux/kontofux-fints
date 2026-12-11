//! Interest: within the amount booked, or the conditions of an account
//! (camt `Intrst`, DFÜ agreement appendix 3, 7.1.5 and 7.1.7.3).

use std::fmt;

use super::{Tax, TimeRange};
use crate::types::{Amount, Decimal};

/// One interest record: of a transaction or an entry the interest in its
/// amount, of a statement the conditions of the account.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Interest {
    pub(crate) amount: Option<Amount>,
    pub(crate) code: Option<String>,
    pub(crate) rates: Vec<InterestRate>,
    pub(crate) period: Option<TimeRange>,
    pub(crate) reason: Option<String>,
    pub(crate) tax: Option<Box<Tax>>,
}

impl Interest {
    /// The interest, positive for a credit, negative for a debit. Absent
    /// for the conditions of an account.
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }

    /// The kind of interest (`Tp`): the ISO code (`INDY` within a day,
    /// `OVRN` overnight) or the bank's own term.
    pub fn kind(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The rates.
    pub fn rates(&self) -> &[InterestRate] {
        &self.rates
    }

    /// What the interest is calculated for (`FrToDt`).
    pub fn period(&self) -> Option<TimeRange> {
        self.period
    }

    /// The reason (`Rsn`); `CompstnAmt` for the interest compensation of a
    /// returned direct debit (DFÜ agreement appendix 3, 7.1.7.3).
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The tax on the interest (not in version 02).
    pub fn tax(&self) -> Option<&Tax> {
        self.tax.as_deref()
    }
}

impl fmt::Debug for Interest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Interest")
            .field("amount", &self.amount)
            .field("rates", &self.rates)
            .field("has_reason", &self.reason.is_some())
            .finish_non_exhaustive()
    }
}

/// A rate of interest and the balances it applies to (camt `Rate`).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct InterestRate {
    pub(crate) percent: Option<Decimal>,
    pub(crate) text: Option<String>,
    pub(crate) from: Option<Amount>,
    pub(crate) to: Option<Amount>,
    pub(crate) credit: Option<bool>,
}

impl InterestRate {
    /// The rate in per cent (`Tp/Pctg`).
    pub fn percent(&self) -> Option<Decimal> {
        self.percent
    }

    /// The rate in words, where it is no number (`Tp/Othr`).
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The lower end of the balances the rate applies to (`VldtyRg`),
    /// without a sign: [`InterestRate::is_credit`] has it.
    pub fn from(&self) -> Option<Amount> {
        self.from
    }

    /// The upper end of the balances the rate applies to.
    pub fn to(&self) -> Option<Amount> {
        self.to
    }

    /// Whether the rate applies to credit balances (`true`) or to
    /// overdrafts (`false`); `None` where the bank does not say.
    pub fn is_credit(&self) -> Option<bool> {
        self.credit
    }
}

impl fmt::Debug for InterestRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InterestRate")
            .field("percent", &self.percent)
            .field("from", &self.from)
            .field("to", &self.to)
            .field("credit", &self.credit)
            .finish_non_exhaustive()
    }
}
