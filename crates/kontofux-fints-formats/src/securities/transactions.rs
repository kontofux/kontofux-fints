//! The movements of a depot: MT 536 [Datenformate C.5].

use std::fmt;

use super::{DepotAccount, Pagination, Price, Quantity, SecurityId, Timestamp};
use crate::types::Amount;

/// One statement of transactions: one MT 536 message [Datenformate C.5].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionStatement {
    pub(crate) pagination: Option<Pagination>,
    pub(crate) number: Option<String>,
    pub(crate) prepared: Option<Timestamp>,
    pub(crate) period: Option<(Timestamp, Timestamp)>,
    pub(crate) depot: DepotAccount,
    pub(crate) has_transactions: bool,
    pub(crate) securities: Vec<SecurityMovements>,
    pub(crate) unreadable: Vec<crate::diag::Unreadable>,
}

impl TransactionStatement {
    /// The transactions of the message the reader could not read and left out
    /// (without a quantity, or a direction, that can be read), in document
    /// order.
    pub fn unreadable(&self) -> &[crate::diag::Unreadable] {
        &self.unreadable
    }

    /// Whether every one of the transactions could be read. An incomplete
    /// statement must not be presented as the depot's transactions.
    pub fn is_complete(&self) -> bool {
        self.unreadable.is_empty()
    }

    /// Page and continuation, field `A:28E:`.
    pub fn pagination(&self) -> Option<Pagination> {
        self.pagination
    }

    /// The number of the statement, field `A:13A::STAT//`.
    pub fn number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    /// When the statement was prepared, field `A:98a::PREP//`.
    pub fn prepared(&self) -> Option<Timestamp> {
        self.prepared
    }

    /// The period the statement covers, first and last point in time,
    /// field `A:69a::STAT//` (mandatory; absent only where the bank left it
    /// out or it cannot be read, which is reported).
    pub fn period(&self) -> Option<(Timestamp, Timestamp)> {
        self.period
    }

    /// The depot, field `A:97A::SAFE//`.
    pub fn depot(&self) -> &DepotAccount {
        &self.depot
    }

    /// Whether anything moved, field `A:17B::ACTI//` (`Y`, `N`).
    pub fn has_transactions(&self) -> bool {
        self.has_transactions
    }

    /// The securities that moved, one per sequence B, in document order.
    pub fn securities(&self) -> &[SecurityMovements] {
        &self.securities
    }

    /// Every transaction of the statement, in document order, with its
    /// security.
    pub fn transactions(&self) -> impl Iterator<Item = (&SecurityId, &SecurityTransaction)> {
        self.securities.iter().flat_map(|movements| {
            movements.transactions.iter().map(move |transaction| (&movements.security, transaction))
        })
    }
}

/// Which balance of a security a `B:93B:` field states [Datenformate C.5].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BalanceTiming {
    /// `FIOP`: the first opening balance.
    FirstOpening,
    /// `INOP`: an intermediate opening balance (a statement over pages).
    IntermediateOpening,
    /// `FICL`: the final closing balance.
    FinalClosing,
    /// `INCL`: an intermediate closing balance.
    IntermediateClosing,
}

/// A balance of a security before or after the period: field `B:93B:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityBalance {
    pub(crate) timing: BalanceTiming,
    pub(crate) quantity: Quantity,
}

impl SecurityBalance {
    /// Opening or closing, first or intermediate.
    pub fn timing(&self) -> BalanceTiming {
        self.timing
    }

    /// The quantity held, negative for `N`.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }
}

/// One security of an MT 536 with what moved: sequence B
/// [Datenformate C.5].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityMovements {
    pub(crate) security: SecurityId,
    pub(crate) price: Option<Price>,
    pub(crate) balances: Vec<SecurityBalance>,
    pub(crate) transactions: Vec<SecurityTransaction>,
}

impl SecurityMovements {
    /// The security, field `B:35B:`.
    pub fn security(&self) -> &SecurityId {
        &self.security
    }

    /// The settlement price, fields `B:90a:`, `B:94B:`, `B:98a::PRIC//`.
    pub fn price(&self) -> Option<&Price> {
        self.price.as_ref()
    }

    /// The balances before and after, fields `B:93B:`, in document order.
    pub fn balances(&self) -> &[SecurityBalance] {
        &self.balances
    }

    /// The first balance with `timing`.
    pub fn balance(&self, timing: BalanceTiming) -> Option<&SecurityBalance> {
        self.balances.iter().find(|balance| balance.timing == timing)
    }

    /// The transactions, one per sequence B1 with details (B1b), in
    /// document order.
    pub fn transactions(&self) -> &[SecurityTransaction] {
        &self.transactions
    }
}

/// What a transaction is about, field `B1b:22F::TRAN//` [Datenformate C.5].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TransactionIndicator {
    /// `BOLE`: borrowing or lending.
    BorrowingLending,
    /// `COLL`: collateral.
    Collateral,
    /// `CORP`: a corporate action, for example a transfer.
    CorporateAction,
    /// `SETT`: settlement and clearing, usually a purchase or a sale.
    Settlement,
    /// A code the reader has no name for (reported).
    Other,
}

/// Whether securities came in or went out, field `B1b:22H::REDE//`
/// [Datenformate C.5].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SettlementDirection {
    /// `RECE`: received, a credit to the depot.
    Receipt,
    /// `DELI`: delivered, a debit to the depot.
    Delivery,
}

/// One transaction: sequence B1 with its details B1b [Datenformate C.5].
///
/// Sequence B1b is optional in the message; a B1 without it says nothing
/// beyond its constant link and is not kept (reported as
/// [`DiagnosticKind::MissingField`](crate::DiagnosticKind::MissingField)).
/// Personal: `Debug` does not show the narrative.
#[derive(Clone, PartialEq, Eq)]
pub struct SecurityTransaction {
    pub(crate) quantity: Quantity,
    pub(crate) accrued_days: Option<i32>,
    pub(crate) amount: Option<Amount>,
    pub(crate) accrued_interest: Option<Amount>,
    pub(crate) indicator: TransactionIndicator,
    pub(crate) direction: SettlementDirection,
    pub(crate) trade_date: Option<Timestamp>,
    pub(crate) settlement_date: Option<Timestamp>,
    pub(crate) reversal: bool,
    pub(crate) narrative: Vec<String>,
}

impl SecurityTransaction {
    /// The quantity booked, field `B1b:36B::PSTA//`. Always as written: the
    /// direction says whether it came in or went out.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    /// Days of accrued interest, field `B1b:99A::DAAC//`.
    pub fn accrued_days(&self) -> Option<i32> {
        self.accrued_days
    }

    /// The amount booked (market value), field `B1b:19A::PSTA//`, negative
    /// for `N`.
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }

    /// The accrued interest, field `B1b:19A::ACRU//`, negative for `N`.
    pub fn accrued_interest(&self) -> Option<Amount> {
        self.accrued_interest
    }

    /// What the transaction is about.
    pub fn indicator(&self) -> TransactionIndicator {
        self.indicator
    }

    /// Receipt or delivery.
    pub fn direction(&self) -> SettlementDirection {
        self.direction
    }

    /// The trade date ("Schlusstag"), field `B1b:98a::ESET//` (mandatory;
    /// absent only where it cannot be read, which is reported).
    pub fn trade_date(&self) -> Option<Timestamp> {
        self.trade_date
    }

    /// The value date, field `B1b:98a::SETT//`.
    pub fn settlement_date(&self) -> Option<Timestamp> {
        self.settlement_date
    }

    /// Whether the transaction reverses an earlier one ("Stornokennzeichen",
    /// field `B1b:25D::MOVE//REVE`).
    pub fn is_reversal(&self) -> bool {
        self.reversal
    }

    /// The free text of field `B1b:70E::TRDE//`, line by line (up to ten).
    pub fn narrative(&self) -> &[String] {
        &self.narrative
    }
}

impl fmt::Debug for SecurityTransaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecurityTransaction")
            .field("quantity", &self.quantity)
            .field("amount", &self.amount)
            .field("indicator", &self.indicator)
            .field("direction", &self.direction)
            .field("trade_date", &self.trade_date)
            .field("reversal", &self.reversal)
            .field("narrative", &self.narrative.len())
            .finish_non_exhaustive()
    }
}
