//! The structured free-text fields of MT 535: `:70C:` of a sub-balance
//! and `:70E:` of a position [Datenformate C.4, "Strukturierte Belegung"].

use std::fmt;

use crate::types::{Currency, Date, Decimal};

/// How securities are held, line 2 of field `:70C:` [Datenformate C.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CustodyType {
    /// `1`: Girosammelverwahrung (collective safe custody).
    CollectiveSafeCustody,
    /// `2`: Streifbandverwahrung (individual safe custody).
    IndividualSafeCustody,
    /// `3`: Haussammelverwahrung (collective custody at the bank).
    BankCollectiveCustody,
    /// `4`: Wertpapierrechnung (securities account abroad).
    SecuritiesAccount,
    /// `9`: other.
    Other,
}

/// The structured field `B1:70C::SUBB//` [Datenformate C.4, "Strukturierte
/// Belegung des Feldes :70C:"]. Personal: `Debug` shows which parts exist.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct SubBalanceDetails {
    pub(crate) depot_key: Option<String>,
    pub(crate) custody: Option<CustodyType>,
    pub(crate) location: Option<String>,
    pub(crate) blocked_until: Option<Date>,
    pub(crate) notes: Vec<String>,
}

impl SubBalanceDetails {
    /// Line 1: the bank's key of the position ("Depotschlüssel"), which a
    /// sell order names in its MT 502.
    pub fn depot_key(&self) -> Option<&str> {
        self.depot_key.as_deref()
    }

    /// Line 2: how the securities are held.
    pub fn custody(&self) -> Option<CustodyType> {
        self.custody
    }

    /// Line 2: where they are held ("Lagerstelle").
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// Line 2: the date a block ends ("Sperre bis").
    pub fn blocked_until(&self) -> Option<Date> {
        self.blocked_until
    }

    /// Lines 3 and 4: the bank's notes on blocks and restrictions.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }
}

impl fmt::Debug for SubBalanceDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubBalanceDetails")
            .field("has_depot_key", &self.depot_key.is_some())
            .field("custody", &self.custody)
            .field("blocked_until", &self.blocked_until)
            .field("notes", &self.notes.len())
            .finish_non_exhaustive()
    }
}

/// The kind of a futures or options contract, line 3 of field `:70E:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ContractKind {
    /// `C`: call.
    Call,
    /// `P`: put.
    Put,
    /// `F`: future.
    Future,
}

/// Lines 3 and 4 of field `B:70E::HOLD//`, for futures and options only
/// [Datenformate C.4].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContractDetails {
    pub(crate) kind: Option<ContractKind>,
    pub(crate) expiry: Option<(u16, u8)>,
    pub(crate) version: Option<u8>,
    pub(crate) contract_size: Option<u32>,
    pub(crate) symbol: Option<String>,
    pub(crate) underlying_wkn: Option<String>,
    pub(crate) underlying_isin: Option<String>,
    pub(crate) strike: Option<Decimal>,
    pub(crate) strike_currency: Option<Currency>,
}

impl ContractDetails {
    /// Call, put or future.
    pub fn kind(&self) -> Option<ContractKind> {
        self.kind
    }

    /// Year and month of expiry (`JJJJMM`).
    pub fn expiry(&self) -> Option<(u16, u8)> {
        self.expiry
    }

    /// The version of the contract.
    pub fn version(&self) -> Option<u8> {
        self.version
    }

    /// Units per contract.
    pub fn contract_size(&self) -> Option<u32> {
        self.contract_size
    }

    /// The contract's symbol ("FDAX").
    pub fn symbol(&self) -> Option<&str> {
        self.symbol.as_deref()
    }

    /// The WKN of the underlying.
    pub fn underlying_wkn(&self) -> Option<&str> {
        self.underlying_wkn.as_deref()
    }

    /// The ISIN of the underlying, line 4.
    pub fn underlying_isin(&self) -> Option<&str> {
        self.underlying_isin.as_deref()
    }

    /// The strike price, line 4.
    pub fn strike(&self) -> Option<Decimal> {
        self.strike
    }

    /// The currency of the strike price.
    pub fn strike_currency(&self) -> Option<Currency> {
        self.strike_currency
    }
}

/// The structured field `B:70E::HOLD//` [Datenformate C.4, "Strukturierte
/// Belegung des Feldes :70E:"]: line 1 about the security, line 2 about
/// the holding, lines 3 and 4 about a contract.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PositionDetails {
    pub(crate) currency_or_kind: Option<String>,
    pub(crate) security_type: Option<String>,
    pub(crate) industry: Option<String>,
    pub(crate) issuer_country: Option<String>,
    pub(crate) purchase_date: Option<Date>,
    pub(crate) maturity: Option<Date>,
    pub(crate) cost_price: Option<Decimal>,
    pub(crate) cost_price_currency: Option<Currency>,
    pub(crate) interest_rate: Option<Decimal>,
    pub(crate) contract: Option<ContractDetails>,
}

impl PositionDetails {
    /// Line 1, "Depotwährung": `STK` for securities quoted in pieces,
    /// `KON` for contracts, or the currency of a percent-quoted security.
    pub fn currency_or_kind(&self) -> Option<&str> {
        self.currency_or_kind.as_deref()
    }

    /// Line 1, "Wertpapierart" (WM GD 195).
    pub fn security_type(&self) -> Option<&str> {
        self.security_type.as_deref()
    }

    /// Line 1, "Branchenschlüssel" (WM GD 200).
    pub fn industry(&self) -> Option<&str> {
        self.industry.as_deref()
    }

    /// Line 1, the issuer's country (ISO 3166).
    pub fn issuer_country(&self) -> Option<&str> {
        self.issuer_country.as_deref()
    }

    /// Line 1, "Kaufdatum".
    pub fn purchase_date(&self) -> Option<Date> {
        self.purchase_date
    }

    /// Line 1, "Fälligkeitsdatum" (bonds, warrants).
    pub fn maturity(&self) -> Option<Date> {
        self.maturity
    }

    /// Line 2, "Einstandspreis/-kurs": the purchase price, possibly an
    /// average; a percentage where [`PositionDetails::cost_price_currency`]
    /// is absent.
    pub fn cost_price(&self) -> Option<Decimal> {
        self.cost_price
    }

    /// Line 2, the currency of the purchase price.
    pub fn cost_price_currency(&self) -> Option<Currency> {
        self.cost_price_currency
    }

    /// Line 2, "Zinssatz" in percent (interest-bearing securities).
    pub fn interest_rate(&self) -> Option<Decimal> {
        self.interest_rate
    }

    /// Lines 3 and 4, for futures and options.
    pub fn contract(&self) -> Option<&ContractDetails> {
        self.contract.as_ref()
    }
}
