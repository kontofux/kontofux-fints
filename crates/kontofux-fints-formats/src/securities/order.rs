//! A securities order to write: the SWIFT MT 502 "(erweitert)", SRG 2002,
//! as `HKWPO` carries it [Messages C.4.1.2.3, Datenformate C.1.2]. The
//! writer is [`crate::mt502`].
//!
//! The types make the rules of [Datenformate C.1.2] that tie fields to
//! each other part of their shape: the prices of sequence B1 belong to the
//! kind of limit that needs them ([`OrderType`]); the expiry date
//! `B:98A::EXPI//` exists only with a time limit ([`Order::with_validity`]); the
//! largest visible part of an iceberg order (`B:36B::MAXF//`) only with the
//! special condition `ICEB` ([`SpecialCondition::Iceberg`]); the security
//! is named by ISIN or WKN, never both and never with a description
//! ([`Instrument`]).
//!
//! What `HKWPO` forbids is not offered: a copy (`A:23G:` `/COPY`), a
//! subscription (`A:22F:` `SUBS`, with its incentive `B2:70C::INCE//`)
//! [Messages C.4.1.2.3 "Wertpapierorder"], and the deal price `DEAL` of a
//! fixed-price order (`HKFPO`).

use super::{DepotAccount, Quantity};
use crate::types::{Amount, Date, Decimal, InvalidReason, InvalidValue};

/// The kind of [`InvalidValue`] for a refused ISIN or WKN.
const SECURITY_ID: &str = "securities identification";

/// Buy or sell, field `B:22H::BUSE//` [Datenformate C.1.2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// `BUYI`.
    Buy,
    /// `SELL`.
    Sell,
}

/// Where the order is to be traded, field `B:94B::TRAD/` [Datenformate
/// C.1.2]. The exchanges a bank accepts are in its parameter data
/// ("Zulässige Börsenplätze" of `HIWPOS`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Venue {
    /// `EXCH` and the exchange's MIC (`XETR`, `XFRA`): four letters or
    /// digits.
    Exchange(String),
    /// `OTCO`, off exchange, with the name of the system if any (`x ..30`).
    OverTheCounter(Option<String>),
    /// `FREE` with the sender code `ZEKR`: the executing bank chooses
    /// ("Best Execution"). With the exchange of its best-execution policy,
    /// where a master data query named it, "zusammen mit dem Qualifier
    /// „FREE“" [Messages C.4 "Best Execution", SRG 2002].
    BestExecution(Option<String>),
}

/// How the price is determined, field `B:22F::TRSE//` [Datenformate C.1.2].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TradingSession {
    /// `AUCT`: at the single price of the floor or the next auction (XETRA).
    Auction,
    /// `CONT`: continuous trading.
    Continuous,
    /// `DIHA`: direct trade.
    DirectTrade,
}

/// A price of sequence B1: a percentage (option A, `PRCT`, bonds) or an
/// amount per piece in a currency (option B, `ACTU`) [Datenformate C.1.2].
/// Written with a decimal comma, at most 15 characters; zero or negative is
/// refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OrderPrice {
    /// Percent of the face amount: `:90A::…//PRCT/99,75`.
    Percent(Decimal),
    /// An amount: `:90B::…//ACTU/EUR52,7`.
    Amount(Amount),
}

/// The kind of limit, field `B:22F::TOOR/`, with the prices of sequence B1
/// it requires [Datenformate C.1.2, "Belegung der Preise in Subfolge B1
/// für OCOO und TRST"]. Each price goes into a B1 block of its own, in the
/// order "Position 1, 2, 3" of the chapter: the limit price (`LIMI`), the
/// stop price (`STOP`), the second limit or trailing distance (`LIMI`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OrderType {
    /// `MAKT`: "billigst" (buy) or "bestens" (sell); no B1.
    Market,
    /// `LMTO` with the limit: one B1 `LIMI`.
    Limit(OrderPrice),
    /// `STOP` (stop buy, stop loss) with its trigger, which the chapter
    /// puts into the first B1 as `LIMI` (the stop price block is for
    /// `STLI`, `OCOO`, `TRST` only).
    Stop(OrderPrice),
    /// `STLI`: B1 `LIMI` with the limit, then B1 `STOP` with the trigger.
    StopLimit {
        /// The limit once triggered.
        limit: OrderPrice,
        /// The trigger.
        stop: OrderPrice,
    },
    /// `MTLO` with the sender code `ZEKR` (XETRA only): the part not
    /// executed at once is limited; one B1 `LIMI`.
    MarketToLimit(OrderPrice),
    /// `OCOO` with `ZEKR`, one cancels other: position 1 (`LIMI`, the
    /// limit of a stop-limit part; absent for stop-market), position 2
    /// (`STOP`, the trigger), position 3 (`LIMI`, the limit order).
    OneCancelsOther {
        /// Position 1, the limit of the stop part; `None` for stop market.
        stop_limit: Option<OrderPrice>,
        /// Position 2, the trigger of the stop part.
        stop: OrderPrice,
        /// Position 3, the limit of the limit part.
        limit: OrderPrice,
    },
    /// `TRST` with `ZEKR`, trailing stop: position 1 (`LIMI`, the limit
    /// offset of a stop-limit; absent for stop-market), position 2
    /// (`STOP`, the trigger), position 3 (`LIMI`, the trailing distance).
    TrailingStop {
        /// Position 1, the limit offset; `None` for stop market.
        limit_offset: Option<OrderPrice>,
        /// Position 2, the trigger.
        stop: OrderPrice,
        /// Position 3, the trailing distance.
        distance: OrderPrice,
    },
    /// A bank's own code (`a4`, with `ZEKR`) "sofern sich dieser nicht mit
    /// den oben genannten Codes abbilden lässt", with the limit in one B1
    /// `LIMI` where it has one.
    BankSpecific {
        /// The code, four upper-case letters.
        code: String,
        /// The limit, if the code has one.
        limit: Option<OrderPrice>,
    },
}

/// A special condition, the second field `B:22F::TOOR/` (at most one)
/// [Datenformate C.1.2].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpecialCondition {
    /// `ALNO`, all or none.
    AllOrNone,
    /// `CARE`, carefully ("interessewahrend").
    Carefully,
    /// `ICEB` with `ZEKR` (XETRA only), iceberg, with its visible part:
    /// `B:36B::MAXF//`, which "darf nur bei Iceberg-Order … belegt werden".
    Iceberg {
        /// The largest part shown at once.
        peak: Quantity,
    },
    /// `XBST` with `ZEKR`, XETRA best.
    XetraBest,
    /// A bank's own code (`a4`, with `ZEKR`).
    BankSpecific(String),
}

/// The time limit, field `B:22F::TILI/` [Datenformate C.1.2].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Validity {
    /// `GDAY`, good for the day.
    Day,
    /// `GTMO`, good until the end of the month.
    Month,
    /// `GTCA`, good until executed or cancelled.
    UntilCancelled,
    /// `GTHD`, good through the date of `B:98A::EXPI//`, which must then
    /// be given.
    ThroughDate,
    /// `OPEN`, at the opening price or auction.
    Opening,
    /// `CLOS`, at the closing price or auction.
    Closing,
    /// `FIKI`, fill or kill (XETRA only).
    FillOrKill,
    /// `IOCA`, immediate or cancel.
    ImmediateOrCancel,
    /// A bank's own code (`a4`, with `ZEKR`).
    BankSpecific(String),
}

/// The security ordered, field `B:35B:`: "Bei der Ordereinreichung darf …
/// nur entweder ISIN oder WKN angegeben werden" and no description
/// [Datenformate C.1.2]. Written as `ISIN ` and the ISIN, or `/DE/` and the
/// WKN.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Instrument(InstrumentId);

/// Which identification an [`Instrument`] has; private, so that only the
/// checking constructors make one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum InstrumentId {
    Isin(String),
    Wkn(String),
}

impl Instrument {
    /// An ISIN: two letters, nine letters or digits, a digit. The check
    /// digit is not verified: the examples of [Datenformate C.1.2] (and the
    /// test data of banks) use ISINs whose check digit does not hold.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn isin(isin: &str) -> Result<Self, InvalidValue> {
        let bytes = isin.as_bytes();
        let valid = bytes.len() == 12
            && bytes.iter().take(2).all(u8::is_ascii_uppercase)
            && bytes.iter().skip(2).take(9).all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            && bytes.last().is_some_and(u8::is_ascii_digit);
        valid
            .then(|| Self(InstrumentId::Isin(isin.to_owned())))
            .ok_or(InvalidValue::new(SECURITY_ID, InvalidReason::Malformed))
    }

    /// A German securities identification number: six letters or digits.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn wkn(wkn: &str) -> Result<Self, InvalidValue> {
        let valid = wkn.len() == 6 && wkn.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
        valid
            .then(|| Self(InstrumentId::Wkn(wkn.to_owned())))
            .ok_or(InvalidValue::new(SECURITY_ID, InvalidReason::Malformed))
    }

    /// The ISIN, if the security is named by it.
    pub fn isin_code(&self) -> Option<&str> {
        match &self.0 {
            InstrumentId::Isin(isin) => Some(isin),
            InstrumentId::Wkn(_) => None,
        }
    }

    /// The WKN, if the security is named by it.
    pub fn wkn_code(&self) -> Option<&str> {
        match &self.0 {
            InstrumentId::Wkn(wkn) => Some(wkn),
            InstrumentId::Isin(_) => None,
        }
    }
}

/// A securities order: one MT 502 "(erweitert)" [Datenformate C.1.2].
///
/// Built with [`Order::new`] from what every order has, then the optional
/// parts. Texts are checked by the writer, which names the field it
/// refuses ([`crate::WriteError`]). Personal: `Debug` shows neither
/// accounts nor contact.
#[derive(Clone, PartialEq, Eq)]
pub struct Order {
    pub(crate) side: Side,
    pub(crate) depot: DepotAccount,
    pub(crate) instrument: Instrument,
    pub(crate) quantity: Quantity,
    pub(crate) venue: Venue,
    pub(crate) session: TradingSession,
    pub(crate) order_type: OrderType,
    pub(crate) special: Option<SpecialCondition>,
    pub(crate) validity: Option<(Validity, Option<Date>)>,
    pub(crate) cash_account: Option<DepotAccount>,
    pub(crate) contact: Option<String>,
    pub(crate) depot_key: Option<String>,
}

impl Order {
    /// An order to buy or sell `quantity` (`B:36B::ORDR//`, pieces or face
    /// amount) of `instrument` for `depot` (`B2:97A::SAFE//`; its bank code
    /// is also the account-keeping bank of `B2:95R::INVE/DEBL/`).
    pub fn new(
        side: Side,
        depot: DepotAccount,
        instrument: Instrument,
        quantity: Quantity,
        venue: Venue,
        session: TradingSession,
        order_type: OrderType,
    ) -> Self {
        Self {
            side,
            depot,
            instrument,
            quantity,
            venue,
            session,
            order_type,
            special: None,
            validity: None,
            cash_account: None,
            contact: None,
            depot_key: None,
        }
    }

    /// The special condition (`B:22F::TOOR/`, the second one).
    #[must_use]
    pub fn with_special(mut self, condition: SpecialCondition) -> Self {
        self.special = Some(condition);
        self
    }

    /// The time limit (`B:22F::TILI/`) and the expiry date
    /// (`B:98A::EXPI//`): the date is required with
    /// [`Validity::ThroughDate`] and may be given with any other time limit
    /// "um den Kundenwunsch eindeutig darzustellen" [Datenformate C.1.2].
    #[must_use]
    pub fn with_validity(mut self, validity: Validity, expiry: Option<Date>) -> Self {
        self.validity = Some((validity, expiry));
        self
    }

    /// The cash account (`B2:97A::CASH//`); the segment's
    /// "Verrechnungskonto" must be the same account [Messages C.4.1.2.3].
    #[must_use]
    pub fn with_cash_account(mut self, account: DepotAccount) -> Self {
        self.cash_account = Some(account);
        self
    }

    /// A telephone number for questions (`B2:70C::PACO//`, `x ..35`),
    /// mandatory where the bank's parameters say so ("Telefonnummer
    /// verpflichtend").
    #[must_use]
    pub fn with_contact(mut self, phone: &str) -> Self {
        self.contact = Some(phone.to_owned());
        self
    }

    /// The depot key of the position to sell (`B2:70C::SKDE//`, `x ..35`),
    /// as the holdings name it ([`crate::securities::SubBalanceDetails::depot_key`]);
    /// a sale only, refused for a purchase.
    #[must_use]
    pub fn with_depot_key(mut self, key: &str) -> Self {
        self.depot_key = Some(key.to_owned());
        self
    }

    /// Buy or sell.
    pub fn side(&self) -> Side {
        self.side
    }

    /// The depot.
    pub fn depot(&self) -> &DepotAccount {
        &self.depot
    }

    /// The security.
    pub fn instrument(&self) -> &Instrument {
        &self.instrument
    }

    /// The quantity ordered.
    pub fn quantity(&self) -> Quantity {
        self.quantity
    }

    /// Where to trade.
    pub fn venue(&self) -> &Venue {
        &self.venue
    }

    /// How the price is determined.
    pub fn session(&self) -> TradingSession {
        self.session
    }

    /// The kind of limit with its prices.
    pub fn order_type(&self) -> &OrderType {
        &self.order_type
    }

    /// The special condition, if any.
    pub fn special(&self) -> Option<&SpecialCondition> {
        self.special.as_ref()
    }

    /// The time limit and expiry date, if any.
    pub fn validity(&self) -> Option<(&Validity, Option<Date>)> {
        self.validity.as_ref().map(|(validity, expiry)| (validity, *expiry))
    }

    /// The cash account, if given.
    pub fn cash_account(&self) -> Option<&DepotAccount> {
        self.cash_account.as_ref()
    }

    /// The telephone number, if given.
    pub fn contact(&self) -> Option<&str> {
        self.contact.as_deref()
    }

    /// The depot key, if given.
    pub fn depot_key(&self) -> Option<&str> {
        self.depot_key.as_deref()
    }
}

impl std::fmt::Debug for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Order")
            .field("side", &self.side)
            .field("instrument", &self.instrument)
            .field("quantity", &self.quantity)
            .field("venue", &self.venue)
            .field("session", &self.session)
            .field("order_type", &self.order_type)
            .field("special", &self.special)
            .field("validity", &self.validity)
            .finish_non_exhaustive()
    }
}
