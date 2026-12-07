//! The holdings of a depot: MT 535 [Datenformate C.4].

use super::details::{PositionDetails, SubBalanceDetails};
use super::{DepotAccount, ExchangeRate, Pagination, Price, Quantity, SecurityId, Timestamp};
use crate::types::Amount;

/// One statement of holdings: one MT 535 message [Datenformate C.4].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldingsStatement {
    pub(crate) pagination: Option<Pagination>,
    pub(crate) number: Option<String>,
    pub(crate) prepared: Option<Timestamp>,
    pub(crate) as_of: Option<Timestamp>,
    pub(crate) depot: DepotAccount,
    pub(crate) has_holdings: bool,
    pub(crate) positions: Vec<Position>,
    pub(crate) unreadable: Vec<crate::diag::Unreadable>,
    pub(crate) total_value: Option<Amount>,
}

impl HoldingsStatement {
    /// The positions of the message the reader could not read and left out
    /// (without a quantity, or a direction, that can be read), in document
    /// order.
    pub fn unreadable(&self) -> &[crate::diag::Unreadable] {
        &self.unreadable
    }

    /// Whether every one of the positions could be read. An incomplete
    /// statement must not be presented as the depot's positions.
    pub fn is_complete(&self) -> bool {
        self.unreadable.is_empty()
    }

    /// Page and continuation, field `A:28E:` (mandatory; absent only where
    /// the bank left it out, which is reported).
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

    /// The point in time the holdings refer to, field `A:98a::STAT//`
    /// (mandatory; absent only where the bank left it out or it is not a
    /// date, which is reported).
    pub fn as_of(&self) -> Option<Timestamp> {
        self.as_of
    }

    /// The depot, field `A:97A::SAFE//`.
    pub fn depot(&self) -> &DepotAccount {
        &self.depot
    }

    /// Whether the depot holds anything, field `A:17B::ACTI//` (`Y`, `N`).
    pub fn has_holdings(&self) -> bool {
        self.has_holdings
    }

    /// The positions, one per sequence B, in document order.
    pub fn positions(&self) -> &[Position] {
        &self.positions
    }

    /// The value of all holdings of the message, field `C:19A::HOLP//`:
    /// the sum of the market values and accrued interest of the positions
    /// in its currency. Absent for an unvalued depot.
    pub fn total_value(&self) -> Option<Amount> {
        self.total_value
    }
}

/// One position: sequence B of an MT 535, a security and how much of it
/// the depot holds [Datenformate C.4].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub(crate) security: SecurityId,
    pub(crate) price: Option<Price>,
    pub(crate) total: Quantity,
    pub(crate) sub_balances: Vec<SubBalance>,
    pub(crate) accrued_days: Option<i32>,
    pub(crate) market_values: Vec<Amount>,
    pub(crate) accrued_interest: Vec<Amount>,
    pub(crate) exchange_rate: Option<ExchangeRate>,
    pub(crate) details: Option<PositionDetails>,
}

impl Position {
    /// The security, field `B:35B:`.
    pub fn security(&self) -> &SecurityId {
        &self.security
    }

    /// The current price, fields `B:90a:`, `B:94B:`, `B:98a::PRIC//`.
    pub fn price(&self) -> Option<&Price> {
        self.price.as_ref()
    }

    /// The whole holding, field `B:93B::AGGR//`; the sum of the sub-balances.
    pub fn total(&self) -> Quantity {
        self.total
    }

    /// The parts of the holding, sequence B1 (at least one).
    pub fn sub_balances(&self) -> &[SubBalance] {
        &self.sub_balances
    }

    /// Days of accrued interest, field `B:99A::DAAC//` (bonds).
    pub fn accrued_days(&self) -> Option<i32> {
        self.accrued_days
    }

    /// The market value of the holding, fields `B:19A::HOLD//`: first in
    /// the currency of the statement's total, then, where different, in the
    /// depot currency (percent-quoted) or the price currency (pieces).
    pub fn market_values(&self) -> &[Amount] {
        &self.market_values
    }

    /// The accrued interest of the holding, fields `B:19A::ACRU//`, in the
    /// same currencies as [`Position::market_values`].
    pub fn accrued_interest(&self) -> &[Amount] {
        &self.accrued_interest
    }

    /// The exchange rate between the currencies of the values, field
    /// `B:92B::EXCH//`.
    pub fn exchange_rate(&self) -> Option<ExchangeRate> {
        self.exchange_rate
    }

    /// The structured details of field `B:70E::HOLD//`.
    pub fn details(&self) -> Option<&PositionDetails> {
        self.details.as_ref()
    }
}

/// What a sub-balance is, the qualifier of field `B1:93C:`
/// [Datenformate C.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SubBalanceKind {
    /// `BLOK`: blocked.
    Blocked,
    /// `BORR`: borrowed.
    Borrowed,
    /// `COLI`: collateral in.
    CollateralIn,
    /// `COLO`: collateral out.
    CollateralOut,
    /// `LOAN`: on loan.
    OnLoan,
    /// `NOMI`: in the name of a nominee.
    Nominee,
    /// `PECA`: pending corporate action.
    PendingCorporateAction,
    /// `PEND`: pending delivery.
    PendingDelivery,
    /// `PENR`: pending receipt.
    PendingReceipt,
    /// `REGO`: out for registration.
    OutForRegistration,
    /// `RSTR`: restricted.
    Restricted,
    /// `SPOS`: off-exchange position.
    OffExchange,
    /// `TAVI`: total available.
    TotalAvailable,
    /// `TRAN`: in transfer.
    InTransfer,
    /// A qualifier the reader has no name for (reported).
    Other,
}

/// One part of a position: sequence B1 [Datenformate C.4].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubBalance {
    pub(crate) kind: SubBalanceKind,
    pub(crate) available: bool,
    pub(crate) quantity: Quantity,
    pub(crate) safekeeping_country: Option<String>,
    pub(crate) details: Option<SubBalanceDetails>,
}

impl SubBalance {
    /// What the sub-balance is.
    pub fn kind(&self) -> SubBalanceKind {
        self.kind
    }

    /// Whether the securities can be sold: balance code `AVAI` (`true`) or
    /// `NAVL` (`false`).
    pub fn available(&self) -> bool {
        self.available
    }

    /// How much, negative for `N`.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    /// The country of safekeeping, field `B1:94C::SAFE//` (ISO 3166).
    pub fn safekeeping_country(&self) -> Option<&str> {
        self.safekeeping_country.as_deref()
    }

    /// The structured details of field `B1:70C::SUBB//`.
    pub fn details(&self) -> Option<&SubBalanceDetails> {
        self.details.as_ref()
    }
}
