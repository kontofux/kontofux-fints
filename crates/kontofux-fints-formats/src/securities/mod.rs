//! Securities accounts (depots) as typed values: what the SWIFT messages
//! MT 535 (statement of holdings) and MT 536 (statement of transactions)
//! say, as FinTS carries them for "Depotaufstellung" and "Depotumsätze"
//! ([Messages C.4.3.1, C.4.3.2]).
//!
//! The messages are those of the SWIFT Standards Release Guide 1998 with
//! the German rules for home banking: FinTS 4.1 "Messages –
//! Finanzdatenformate" (2014-01-20), chapters C.4 (MT 535) and C.5
//! (MT 536), cited as `[Datenformate C.4]`, which FinTS 3.0 refers to as
//! "\[Datenformate\]". The readers are [`crate::mt535`] and [`crate::mt536`].
//!
//! # Model
//!
//! - [`HoldingsStatement`]: one MT 535 message, the holdings of one depot
//!   at a point in time: one [`Position`] per sequence B (per security, or
//!   several per security where the bank splits blocked and free holdings
//!   or depot keys), each with its [`SubBalance`]s (sequence B1).
//! - [`TransactionStatement`]: one MT 536 message, the movements of one
//!   depot in a period: per security ([`SecurityMovements`], sequence B)
//!   its balances before and after and its [`SecurityTransaction`]s
//!   (sequence B1b).
//! - [`Order`]: an order to write as MT 502 "(erweitert)", SRG 2002
//!   [Datenformate C.1.2], for `HKWPO` [Messages C.4.1.2.3]
//!   ([`crate::mt502`]).
//! - [`OrderCopy`]: the copy of an order the bank returns with the order
//!   status and the order history (MT 502 with `/COPY`, [`crate::mt502::read`]).
//! - [`ExecutionNotice`] (MT 513 [Datenformate C.2]) and [`Settlement`]
//!   (MT 515 [Datenformate C.3]): what the bank confirms of an order, each
//!   about one [`Trade`] with its [`PartialFill`]s ([`crate::mt513`],
//!   [`crate::mt515`]).
//!
//! What the messages share: the [`SecurityId`] of field `:35B:` (ISIN, WKN,
//! description), [`Quantity`] (units or face amount, `:93a:`, `:36B:`),
//! [`Price`] (`:90a:`, `:94B:`, `:98a:`), the [`DepotAccount`] of `:97A:`
//! and the [`Pagination`] of `:28E:`.
//!
//! The model carries what the messages define and does not interpret it:
//! no portfolio valuation, no gains and losses, no matching of transactions
//! to positions. Amounts are exact ([`Decimal`], [`Amount`]); a negative
//! value is one the message marks with `N`.
//!
//! Depot data is personal data: `Debug` of the types here does not print
//! depot account numbers or free texts.

mod confirmation;
mod copy;
mod details;
mod holdings;
mod order;
mod trade;
mod transactions;

use std::fmt;

pub use self::confirmation::{AmountKind, ExecutionNotice, OrderRecap, Settlement, SettlementAmounts};
pub use self::copy::{OrderCopy, OrderTransaction};
pub use self::details::{ContractDetails, ContractKind, CustodyType, PositionDetails, SubBalanceDetails};
pub use self::holdings::{HoldingsStatement, Position, SubBalance, SubBalanceKind};
pub use self::order::{
    Instrument, Order, OrderPrice, OrderType, Side, SpecialCondition, TradingSession, Validity, Venue,
};
pub use self::trade::{
    AttributeDateKind, ConfirmationParties, DealPriceKind, IndicatorKind, InstrumentAttributes, NumberKind,
    PartialFill, RateKind, Trade, TradeCondition, TradeDate, TradeVenue,
};
pub use self::transactions::{
    BalanceTiming, SecurityBalance, SecurityMovements, SecurityTransaction, SettlementDirection, TransactionIndicator,
    TransactionStatement,
};

use crate::types::{Amount, Currency, Date, Decimal};

/// A time of day, as the `:98C:` options carry it (`hhmmss`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimeOfDay {
    hour: u8,
    minute: u8,
    second: u8,
}

impl TimeOfDay {
    /// A time of day; `None` if a part is out of range (hour 0 to 23,
    /// minute and second 0 to 59).
    pub fn new(hour: u8, minute: u8, second: u8) -> Option<Self> {
        (hour < 24 && minute < 60 && second < 60).then_some(Self { hour, minute, second })
    }

    /// The hour, 0 to 23.
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// The minute, 0 to 59.
    pub fn minute(self) -> u8 {
        self.minute
    }

    /// The second, 0 to 59.
    pub fn second(self) -> u8 {
        self.second
    }
}

/// A date with an optional time: field `:98a:` in option A (date) or C
/// (date and time) [Datenformate C.4, C.5].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp {
    pub(crate) date: Date,
    pub(crate) time: Option<TimeOfDay>,
}

impl Timestamp {
    /// A date with an optional time of day.
    pub fn new(date: Date, time: Option<TimeOfDay>) -> Self {
        Self { date, time }
    }

    /// The date.
    pub fn date(&self) -> Date {
        self.date
    }

    /// The time of day, for option C.
    pub fn time(&self) -> Option<TimeOfDay> {
        self.time
    }
}

/// Whether more pages of a statement follow: the indicator of field
/// `:28E:` [Datenformate C.4, C.5].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Continuation {
    /// `ONLY`: the statement has this one page.
    Only,
    /// `MORE`: further pages follow.
    More,
    /// `LAST`: the last page of several.
    Last,
}

/// Field `:28E:`: the page number and whether more pages follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pagination {
    pub(crate) page: u32,
    pub(crate) continuation: Continuation,
}

impl Pagination {
    /// The page number, from 1.
    pub fn page(&self) -> u32 {
        self.page
    }

    /// Whether more pages follow.
    pub fn continuation(&self) -> Continuation {
        self.continuation
    }
}

/// The depot of field `:97A::SAFE//`: "BLZ gefolgt von „/“ und der
/// Kontonummer" [Datenformate C.4]. The cash account of `:97A::CASH//` in
/// an order and its confirmations has the same form [Datenformate C.1.2,
/// C.2, C.3]. Personal: `Debug` shows the bank code only.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct DepotAccount {
    pub(crate) bank_code: Option<String>,
    pub(crate) number: String,
}

impl DepotAccount {
    /// The account `number` at the bank with the German bank code
    /// `bank_code` (BLZ), as an order names its depot and cash account. The
    /// writer checks the characters and the length (`x ..35` for both and
    /// the `/` together) [Datenformate C.1.2].
    pub fn new(bank_code: &str, number: &str) -> Self {
        Self { bank_code: Some(bank_code.to_owned()), number: number.to_owned() }
    }

    /// The bank code before the `/`; `None` where the field has no `/`.
    pub fn bank_code(&self) -> Option<&str> {
        self.bank_code.as_deref()
    }

    /// The depot number after the `/`, or the whole field without one.
    pub fn number(&self) -> &str {
        &self.number
    }
}

impl fmt::Debug for DepotAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DepotAccount").field("bank_code", &self.bank_code).finish_non_exhaustive()
    }
}

/// The identification of a security, field `:35B:`: the ISIN after the
/// constant `ISIN `, a German WKN as `/DE/` and six characters, and the
/// description in the remaining lines [Datenformate C.4].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecurityId {
    pub(crate) isin: Option<String>,
    pub(crate) wkn: Option<String>,
    pub(crate) description: Vec<String>,
}

impl SecurityId {
    /// The ISIN, twelve characters.
    pub fn isin(&self) -> Option<&str> {
        self.isin.as_deref()
    }

    /// The German securities identification number (WKN) of the `/DE/`
    /// line.
    pub fn wkn(&self) -> Option<&str> {
        self.wkn.as_deref()
    }

    /// The description lines, in order, as the bank wrote them (up to four
    /// lines of 35 characters, fewer where the ISIN and the WKN take lines).
    pub fn description_lines(&self) -> &[String] {
        &self.description
    }

    /// The description lines joined by a blank.
    pub fn description(&self) -> String {
        self.description.join(" ")
    }
}

/// How a quantity of a security is expressed [Datenformate C.4, `:93B:`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum QuantityKind {
    /// `UNIT`: a number of pieces (shares, fund units).
    Units,
    /// `FAMT`: a face amount (bonds), in the currency of the position
    /// details ([`PositionDetails::currency_or_kind`]).
    FaceAmount,
}

/// A quantity of a security, with its sign: negative where the message
/// marks it with `N` (a pending delivery, a short position).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    pub(crate) kind: QuantityKind,
    pub(crate) value: Decimal,
}

impl Quantity {
    /// A quantity of `kind`.
    pub fn new(kind: QuantityKind, value: Decimal) -> Self {
        Self { kind, value }
    }

    /// Pieces or face amount.
    pub fn kind(&self) -> QuantityKind {
        self.kind
    }

    /// The number, negative for `N`.
    pub fn value(&self) -> Decimal {
        self.value
    }
}

/// What kind of price a `:90a:` field states [Datenformate C.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PriceKind {
    /// `MRKT`: a market price, for example the current exchange price.
    Market,
    /// `INDC`: an indicative price, computed or determined by the bank.
    Indicative,
    /// A qualifier the reader has no name for (reported as
    /// [`DiagnosticKind::UnknownCode`](crate::DiagnosticKind::UnknownCode)).
    Other,
}

/// The value of a price: a percentage (option A, `PRCT`, bonds) or an
/// amount in a currency (option B, `ACTU`, pieces) [Datenformate C.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PriceValue {
    /// Percent of the face amount.
    Percent(Decimal),
    /// An amount per piece.
    Amount(Amount),
}

/// Where a price comes from: field `:94B::PRIC//` [Datenformate C.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PriceSourceKind {
    /// `LMAR`: a local exchange.
    LocalMarket,
    /// `THEO`: a theoretical value based on the market yield.
    Theoretical,
    /// `VEND`: the vendor.
    Vendor,
    /// A code the reader has no name for.
    Other,
}

/// A price of a security: `:90a:` with its source (`:94B:`) and the date
/// it was quoted (`:98a::PRIC//`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    pub(crate) kind: PriceKind,
    pub(crate) value: PriceValue,
    pub(crate) source: Option<PriceSourceKind>,
    pub(crate) market: Option<String>,
    pub(crate) quoted: Option<Timestamp>,
}

impl Price {
    /// Market or indicative.
    pub fn kind(&self) -> PriceKind {
        self.kind
    }

    /// The price.
    pub fn value(&self) -> PriceValue {
        self.value
    }

    /// Where the price comes from, if the message says.
    pub fn source(&self) -> Option<PriceSourceKind> {
        self.source
    }

    /// The exchange, as its MIC ("XFRA"), where the source names one.
    pub fn market(&self) -> Option<&str> {
        self.market.as_deref()
    }

    /// When the price was quoted.
    pub fn quoted(&self) -> Option<Timestamp> {
        self.quoted
    }
}

/// An exchange rate between two currencies, field `:92B::EXCH//`
/// [Datenformate C.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExchangeRate {
    pub(crate) from: Currency,
    pub(crate) to: Currency,
    pub(crate) rate: Decimal,
}

impl ExchangeRate {
    /// The first currency of the field.
    pub fn from(&self) -> Currency {
        self.from
    }

    /// The second currency of the field.
    pub fn to(&self) -> Currency {
        self.to
    }

    /// The rate.
    pub fn rate(&self) -> Decimal {
        self.rate
    }
}
