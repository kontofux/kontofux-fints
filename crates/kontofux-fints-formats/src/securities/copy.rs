//! The copy of an order the bank returns: an MT 502 "(erweitert)" with
//! `:23G:NEWM/COPY`, as the order status (`HIWSO`) and the order history
//! carry it ("Orderanzeigeinformation": "A:23G: Es ist „/COPY“
//! anzugeben" [Messages C.4.2.2.3]). The reader is [`crate::mt502::read`].
//!
//! A copy may say more than an order the customer submits: both ISIN and
//! WKN with the description, a subscription (`SUBS`) with its incentive, a
//! deal price (`DEAL`), the original quantity (`ORDU`) [Datenformate
//! C.1.2]. It says what the bank recorded; the reader does not check it
//! against an [`Order`](super::Order).

use std::fmt;

use super::order::{OrderPrice, OrderType, Side, SpecialCondition, TradingSession, Validity, Venue};
use super::{DepotAccount, Quantity, SecurityId};
use crate::types::Date;

/// The transaction type, field `A:22F::TRTR/` [Datenformate C.1.2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OrderTransaction {
    /// `TRAD`: a purchase or sale.
    Trade,
    /// `SUBS`: the subscription of a new issue.
    Subscription,
}

/// One copy of an order: an MT 502 with `/COPY` [Datenformate C.1.2].
///
/// Values the message lacks or that cannot be read are absent (the reader
/// reports them). Personal: `Debug` shows neither accounts, contact nor
/// keys.
#[derive(Clone, PartialEq, Eq)]
pub struct OrderCopy {
    pub(crate) transaction: Option<OrderTransaction>,
    pub(crate) side: Side,
    pub(crate) venue: Option<Venue>,
    pub(crate) session: Option<TradingSession>,
    pub(crate) order_type: Option<OrderType>,
    pub(crate) deal_price: Option<OrderPrice>,
    pub(crate) special: Option<SpecialCondition>,
    pub(crate) validity: Option<Validity>,
    pub(crate) expiry: Option<Date>,
    pub(crate) account_bank: Option<String>,
    pub(crate) depot: DepotAccount,
    pub(crate) cash_account: Option<DepotAccount>,
    pub(crate) contact: Option<String>,
    pub(crate) depot_key: Option<String>,
    pub(crate) incentive: Option<String>,
    pub(crate) quantity: Quantity,
    pub(crate) original_quantity: Option<Quantity>,
    pub(crate) security: SecurityId,
}

impl OrderCopy {
    /// Purchase or sale, or subscription, `A:22F::TRTR/`.
    pub fn transaction(&self) -> Option<OrderTransaction> {
        self.transaction
    }

    /// Buy or sell, `B:22H::BUSE//`.
    pub fn side(&self) -> Side {
        self.side
    }

    /// Where the order is traded, `B:94B::TRAD/`.
    pub fn venue(&self) -> Option<&Venue> {
        self.venue.as_ref()
    }

    /// How the price is determined, `B:22F::TRSE//`.
    pub fn session(&self) -> Option<TradingSession> {
        self.session
    }

    /// The kind of limit with its prices: the first `B:22F::TOOR/` and the
    /// limit and stop prices of sequence B1. Absent where the prices do not
    /// fit the kind of limit (reported).
    pub fn order_type(&self) -> Option<&OrderType> {
        self.order_type.as_ref()
    }

    /// The deal price, a B1 `DEAL` ("Abschlusskurs (z.B. bei
    /// Festpreisgeschäft)").
    pub fn deal_price(&self) -> Option<OrderPrice> {
        self.deal_price
    }

    /// The special condition, the second `B:22F::TOOR/`; an iceberg with
    /// its peak `B:36B::MAXF//`.
    pub fn special(&self) -> Option<&SpecialCondition> {
        self.special.as_ref()
    }

    /// The time limit, `B:22F::TILI/`.
    pub fn validity(&self) -> Option<&Validity> {
        self.validity.as_ref()
    }

    /// The expiry date, `B:98A::EXPI//`.
    pub fn expiry(&self) -> Option<Date> {
        self.expiry
    }

    /// The bank code of the account-keeping bank, `B2:95R::INVE/DEBL/`.
    pub fn account_bank(&self) -> Option<&str> {
        self.account_bank.as_deref()
    }

    /// The depot, `B2:97A::SAFE//`.
    pub fn depot(&self) -> &DepotAccount {
        &self.depot
    }

    /// The cash account, `B2:97A::CASH//`.
    pub fn cash_account(&self) -> Option<&DepotAccount> {
        self.cash_account.as_ref()
    }

    /// The telephone number for questions, `B2:70C::PACO//`.
    pub fn contact(&self) -> Option<&str> {
        self.contact.as_deref()
    }

    /// The depot key of the position sold, `B2:70C::SKDE//`.
    pub fn depot_key(&self) -> Option<&str> {
        self.depot_key.as_deref()
    }

    /// The incentive of a subscription, `B2:70C::INCE//`.
    pub fn incentive(&self) -> Option<&str> {
        self.incentive.as_deref()
    }

    /// The quantity ordered, `B:36B::ORDR//`.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    /// The original quantity of the order, `B:36B::ORDU//`.
    pub fn original_quantity(&self) -> Option<Quantity> {
        self.original_quantity
    }

    /// The security, `B:35B:`: ISIN, WKN or both, with its description.
    pub fn security(&self) -> &SecurityId {
        &self.security
    }
}

impl fmt::Debug for OrderCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrderCopy")
            .field("transaction", &self.transaction)
            .field("side", &self.side)
            .field("security", &self.security)
            .field("quantity", &self.quantity)
            .field("venue", &self.venue)
            .field("session", &self.session)
            .field("order_type", &self.order_type)
            .field("special", &self.special)
            .field("validity", &self.validity)
            .field("expiry", &self.expiry)
            .finish_non_exhaustive()
    }
}
