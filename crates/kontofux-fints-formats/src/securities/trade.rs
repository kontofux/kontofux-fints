//! What the confirmations of an order share: the trade of sequence C of
//! MT 513 (`ORDRDET`) and MT 515 (`CONFDET`), its partial fills, its
//! parties and the attributes of the security [Datenformate C.2, C.3].

use super::order::Side;
use super::{DepotAccount, PriceValue, Quantity, SecurityId, Timestamp};
use crate::types::{Currency, Date, Decimal};

/// When the trade took place, field `:98a::TRAD//` [Datenformate C.2,
/// C.3].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TradeDate {
    /// Option C (date and time, no partial fills) or A (date only, partial
    /// fills within one day).
    At(Timestamp),
    /// Option B `VARI`: partial fills on several days.
    VariousDays,
}

/// Where a trade took place, field `:94B::TRAD//` [Datenformate C.2,
/// C.3].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TradeVenue {
    /// `EXCH` and the exchange's MIC.
    Exchange(String),
    /// `OTCO` and the name of the system, `AUSSERBOERSLICH` (unknown, or a
    /// fixed-price trade) or `SUBSCRIPTION`.
    OverTheCounter(String),
}

/// What a deal price is, field `:22F::PRIC//` [Datenformate C.2, C.3].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DealPriceKind {
    /// `AVER`: the average of the partial fills.
    Average,
    /// `NET1`: a net price.
    Net,
    /// A code the reader has no name for (reported).
    Other,
}

/// A condition of the trade, field `:22F::TTCO//` [Datenformate C.2,
/// C.3]: with or without the coupon, dividend, bonus or rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TradeCondition {
    /// `CBNS`, cum bonus.
    CumBonus,
    /// `CCPN`, cum coupon.
    CumCoupon,
    /// `CDIV`, cum dividend.
    CumDividend,
    /// `CRTS`, cum rights.
    CumRights,
    /// `XBNS`, ex bonus.
    ExBonus,
    /// `XCPN`, ex coupon.
    ExCoupon,
    /// `XDIV`, ex dividend.
    ExDividend,
    /// `XRTS`, ex rights.
    ExRights,
    /// A code the reader has no name for (reported).
    Other,
}

/// One partial fill, sequence `PAFILL` [Datenformate C.2 B1, C.3 B].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartialFill {
    pub(crate) quantity: Quantity,
    pub(crate) price: PriceValue,
    pub(crate) price_kind: Option<DealPriceKind>,
    pub(crate) traded: Option<Timestamp>,
    pub(crate) venue: Option<TradeVenue>,
}

impl PartialFill {
    /// The quantity filled, `:36B::PAFI//`.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    /// The deal price of the fill, `:90a::DEAL//`.
    pub fn price(&self) -> PriceValue {
        self.price
    }

    /// What the price is, `:22F::PRIC//`.
    pub fn price_kind(&self) -> Option<DealPriceKind> {
        self.price_kind
    }

    /// When it was traded, `:98C::TRAD//`.
    pub fn traded(&self) -> Option<Timestamp> {
        self.traded
    }

    /// Where it was traded, `:94B::TRAD//`.
    pub fn venue(&self) -> Option<&TradeVenue> {
        self.venue.as_ref()
    }
}

/// The parties of a confirmation, sequence `CONFPRTY` [Datenformate C.2
/// C1, C.3 C1]. Personal: `Debug` shows the executing bank only.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfirmationParties {
    pub(crate) executing_bank: String,
    pub(crate) depot: Option<DepotAccount>,
    pub(crate) cash_account: Option<DepotAccount>,
    pub(crate) declaration: Vec<String>,
}

impl ConfirmationParties {
    /// The bank code of the executing bank, `:95R::INVE/DEBL/` (or, as the
    /// second example of [Datenformate C.3] writes it, `:95Q::INVE//`).
    pub fn executing_bank(&self) -> &str {
        &self.executing_bank
    }

    /// The customer's depot, `:97A::SAFE//`.
    pub fn depot(&self) -> Option<&DepotAccount> {
        self.depot.as_ref()
    }

    /// The customer's cash account, `:97A::CASH//`.
    pub fn cash_account(&self) -> Option<&DepotAccount> {
        self.cash_account.as_ref()
    }

    /// Further information on the execution, the lines of `:70E::DECL//`.
    pub fn declaration(&self) -> &[String] {
        &self.declaration
    }
}

impl std::fmt::Debug for ConfirmationParties {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmationParties").field("executing_bank", &self.executing_bank).finish_non_exhaustive()
    }
}

/// Which indicator of the security's attributes a `:22F:` of sequence
/// `FIA` carries [Datenformate C.2 C2, C.3 C2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IndicatorKind {
    /// `MICO`, the method of interest computation (`A001` = 30/360, …).
    InterestMethod,
    /// `FORM`, bearer (`BEAR`) or registered (`REGD`).
    Form,
    /// `PFRE`, the frequency of payment (`ANNU`, `SEMI`, `QUTR`, …).
    PaymentFrequency,
    /// `PREF`, ordinary (`ORDN`) or preferred (`PRFD`).
    Preference,
    /// `PAYS`, fully, partly or not paid (`FULL`, `PART`, `NILL`).
    PaymentStatus,
    /// `REST`, restrictions (`144A`, `NRST`, `RSTR`).
    Restriction,
}

/// What a date of sequence `FIA` is, field `:98A:` [Datenformate C.2 C2,
/// C.3 C2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AttributeDateKind {
    /// `COUP`, the next coupon date.
    NextCoupon,
    /// `EXPI`, the expiry date.
    Expiry,
    /// `FRNR`, the reset date of a floating rate note.
    FloatingRateReset,
    /// `MATU`, the maturity.
    Maturity,
    /// `ISSU`, the issue date.
    Issue,
    /// `CALD`, the call date.
    Call,
    /// `CONV`, the conversion date.
    Conversion,
    /// `PUTT`, the put date.
    Put,
    /// `DDTE`, the date from which a fixed-income security bears interest.
    InterestFrom,
    /// A qualifier the reader has no name for (reported).
    Other,
}

/// What a rate of sequence `FIA` is, field `:92A:` [Datenformate C.2 C2,
/// C.3 C2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RateKind {
    /// `PRFC`, the previous factor.
    PreviousFactor,
    /// `CUFC`, the current factor.
    CurrentFactor,
    /// `NWFC`, the next factor.
    NextFactor,
    /// `INTR`, the interest rate.
    Interest,
    /// `NXRT`, the next interest rate.
    NextInterest,
    /// A qualifier the reader has no name for (reported).
    Other,
}

/// What a number of sequence `FIA` is, field `:13B:` [Datenformate C.2 C2,
/// C.3 C2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NumberKind {
    /// `COUP`, the coupon number.
    Coupon,
    /// `POOL`, the pool number.
    Pool,
    /// `LOTS`, the lot number.
    Lot,
    /// `VERN`, the version of an option contract or tranche.
    Version,
    /// A qualifier the reader has no name for (reported).
    Other,
}

/// The attributes of the security, sequence `FIA` [Datenformate C.2 C2,
/// C.3 C2]. The indicator codes are kept as written (four characters).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstrumentAttributes {
    pub(crate) indicators: Vec<(IndicatorKind, String)>,
    pub(crate) denomination: Option<Currency>,
    pub(crate) dates: Vec<(AttributeDateKind, Date)>,
    pub(crate) rates: Vec<(RateKind, Decimal)>,
    pub(crate) numbers: Vec<(NumberKind, String)>,
    pub(crate) narrative: Vec<String>,
}

impl InstrumentAttributes {
    /// The `:22F:` indicators, in document order.
    pub fn indicators(&self) -> &[(IndicatorKind, String)] {
        &self.indicators
    }

    /// The code of the indicator of `kind`, if present.
    pub fn indicator(&self, kind: IndicatorKind) -> Option<&str> {
        self.indicators.iter().find(|(found, _)| *found == kind).map(|(_, code)| code.as_str())
    }

    /// The currency of the face amount, `:11A::DENO//`.
    pub fn denomination(&self) -> Option<Currency> {
        self.denomination
    }

    /// The dates, `:98A:`, in document order.
    pub fn dates(&self) -> &[(AttributeDateKind, Date)] {
        &self.dates
    }

    /// The factors and interest rates, `:92A:` (negative for `N`).
    pub fn rates(&self) -> &[(RateKind, Decimal)] {
        &self.rates
    }

    /// The numbers, `:13B:`.
    pub fn numbers(&self) -> &[(NumberKind, String)] {
        &self.numbers
    }

    /// The lines of `:70E::FIAN//` (custody type, depot key, …).
    pub fn narrative(&self) -> &[String] {
        &self.narrative
    }
}

/// The trade a confirmation is about: sequence C of MT 513 (`ORDRDET`) and
/// MT 515 (`CONFDET`) [Datenformate C.2, C.3].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trade {
    pub(crate) traded: TradeDate,
    pub(crate) price: PriceValue,
    pub(crate) accrued_days: Option<i32>,
    pub(crate) venue: Option<TradeVenue>,
    pub(crate) side: Side,
    pub(crate) price_kind: Option<DealPriceKind>,
    pub(crate) condition: Option<TradeCondition>,
    pub(crate) parties: ConfirmationParties,
    pub(crate) quantity: Quantity,
    pub(crate) security: SecurityId,
    pub(crate) attributes: Option<InstrumentAttributes>,
    pub(crate) certificates: Vec<String>,
}

impl Trade {
    /// When, `:98a::TRAD//`.
    pub fn traded(&self) -> TradeDate {
        self.traded
    }

    /// The deal price, `:90a::DEAL//`; with partial fills their average.
    pub fn price(&self) -> PriceValue {
        self.price
    }

    /// The days of accrued interest, `:99A::DAAC//` (negative for `N`).
    pub fn accrued_days(&self) -> Option<i32> {
        self.accrued_days
    }

    /// Where, `:94B::TRAD//`; absent where partial fills took place at
    /// several venues.
    pub fn venue(&self) -> Option<&TradeVenue> {
        self.venue.as_ref()
    }

    /// Bought or sold, `:22H::BUSE//`.
    pub fn side(&self) -> Side {
        self.side
    }

    /// What the deal price is, `:22F::PRIC//`.
    pub fn price_kind(&self) -> Option<DealPriceKind> {
        self.price_kind
    }

    /// With or without coupon, dividend, …, `:22F::TTCO//`.
    pub fn condition(&self) -> Option<TradeCondition> {
        self.condition
    }

    /// The executing bank and the customer's accounts.
    pub fn parties(&self) -> &ConfirmationParties {
        &self.parties
    }

    /// The quantity confirmed, `:36B::ADVI//` (MT 513) or `:36B::CONF//`
    /// (MT 515): with partial fills, their sum.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    /// The security, `:35B:`.
    pub fn security(&self) -> &SecurityId {
        &self.security
    }

    /// The attributes of the security, sequence `FIA`.
    pub fn attributes(&self) -> Option<&InstrumentAttributes> {
        self.attributes.as_ref()
    }

    /// The certificate numbers, `:13B::CERT//`.
    pub fn certificates(&self) -> &[String] {
        &self.certificates
    }
}
