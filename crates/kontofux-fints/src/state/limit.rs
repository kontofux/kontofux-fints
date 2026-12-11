//! The limits the user parameter data state for an account or for one of its
//! business transactions (Formals E.3 "Kontolimit", "Erlaubte
//! Geschäftsvorfälle").

use crate::types::Amount;
use crate::v3::segment::group::Btg;
use crate::v3::segment::parameters::{AccountLimit as LimitGroup, AllowedTransaction, LimitKind};

/// What a limit applies to ("Limitart", Formals G).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccountLimitKind {
    /// A single order ("Einzelauftragslimit").
    Order,
    /// A day ("Tageslimit").
    Day,
    /// A week ("Wochenlimit").
    Week,
    /// A month ("Monatslimit").
    Month,
    /// A rolling number of days ("Zeitlimit", [`AccountLimit::days`]).
    Days,
    /// A kind the library has no name for.
    Other,
}

/// A limit for debits from an account, as the bank states it in the user
/// parameter data. Stating one is optional: a limit may apply although the
/// bank does not say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountLimit {
    kind: AccountLimitKind,
    amount: Option<Amount>,
    days: Option<u16>,
}

impl AccountLimit {
    /// What it applies to.
    pub fn kind(&self) -> AccountLimitKind {
        self.kind
    }

    /// The amount ("Limitbetrag"). Not given with
    /// [`AccountLimitKind::Days`].
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }

    /// The number of days of [`AccountLimitKind::Days`] ("Limit-Tage").
    pub fn days(&self) -> Option<u16> {
        self.days
    }

    /// The limit of an account.
    pub(super) fn of_account(group: &LimitGroup) -> Self {
        let days = group.days.as_ref().and_then(|days| u16::try_from(days.get()).ok());
        Self::new(group.kind, group.amount.as_ref(), days)
    }

    /// The limit of one business transaction, if it has one.
    pub(super) fn of_transaction(group: &AllowedTransaction) -> Option<Self> {
        let days = group.limit_days.as_ref().and_then(|days| u16::try_from(days.get()).ok());
        Some(Self::new(group.limit_kind?, group.limit_amount.as_ref(), days))
    }

    fn new(kind: LimitKind, amount: Option<&Btg>, days: Option<u16>) -> Self {
        let kind = match kind {
            LimitKind::Order => AccountLimitKind::Order,
            LimitKind::Day => AccountLimitKind::Day,
            LimitKind::Week => AccountLimitKind::Week,
            LimitKind::Month => AccountLimitKind::Month,
            LimitKind::Days => AccountLimitKind::Days,
            LimitKind::Other(_) => AccountLimitKind::Other,
        };
        Self { kind, amount: amount.map(|btg| Amount { value: btg.value, currency: btg.currency }), days }
    }
}
