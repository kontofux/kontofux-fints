//! The amounts behind the amount booked: currency conversion and charges
//! (camt `AmtDtls` and `Chrgs`, DFÜ agreement appendix 3, 7.1.7.2 and
//! 7.1.8.3).

use std::fmt;

use super::DateTime;
use crate::types::{Amount, Currency, Decimal};

/// Which amount of a transaction something is about (camt `AmtDtls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AmountKind {
    /// The amount of the order (`InstdAmt`).
    Instructed,
    /// The amount in the settlement currency (`TxAmt`).
    Settlement,
    /// The countervalue in the account's currency (`CntrValAmt`).
    CounterValue,
    /// The amount announced to the customer (`AnncdPstngAmt`).
    Announced,
    /// An amount of a kind the bank names itself (`PrtryAmt`).
    Proprietary,
}

/// The rate of a currency conversion (camt `CcyXchg`).
#[derive(Clone, PartialEq, Eq)]
pub struct ExchangeRate {
    pub(crate) kind: AmountKind,
    pub(crate) source: Currency,
    pub(crate) target: Option<Currency>,
    pub(crate) unit: Option<Currency>,
    pub(crate) rate: Decimal,
    pub(crate) contract: Option<String>,
    pub(crate) quoted: Option<DateTime>,
}

impl ExchangeRate {
    /// Which amount the bank gives the rate with.
    pub fn amount_kind(&self) -> AmountKind {
        self.kind
    }

    /// The currency converted from (`SrcCcy`).
    pub fn source_currency(&self) -> Currency {
        self.source
    }

    /// The currency converted to (`TrgtCcy`).
    pub fn target_currency(&self) -> Option<Currency> {
        self.target
    }

    /// The currency of which one unit has the rate (`UnitCcy`): `EUR` for
    /// "1 EUR = 1.0850 USD". Without it the bank does not say which way
    /// the rate is to be read.
    pub fn unit_currency(&self) -> Option<Currency> {
        self.unit
    }

    /// The rate (`XchgRate`).
    pub fn rate(&self) -> Decimal {
        self.rate
    }

    /// The reference of the foreign exchange contract (`CtrctId`).
    pub fn contract_id(&self) -> Option<&str> {
        self.contract.as_deref()
    }

    /// When the rate was quoted (`QtnDt`).
    pub fn quoted_at(&self) -> Option<DateTime> {
        self.quoted
    }
}

impl fmt::Debug for ExchangeRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExchangeRate")
            .field("kind", &self.kind)
            .field("source", &self.source)
            .field("target", &self.target)
            .field("unit", &self.unit)
            .field("rate", &self.rate)
            .field("has_contract", &self.contract.is_some())
            .finish_non_exhaustive()
    }
}

/// An amount under a name the bank gives it (camt `PrtryAmt`).
#[derive(Clone, PartialEq, Eq)]
pub struct NamedAmount {
    pub(crate) name: String,
    pub(crate) amount: Amount,
}

impl NamedAmount {
    /// What the bank calls the amount (`Tp`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The amount. Positive.
    pub fn amount(&self) -> Amount {
        self.amount
    }
}

impl fmt::Debug for NamedAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NamedAmount").field("amount", &self.amount).finish_non_exhaustive()
    }
}

/// Every amount of one `AmtDtls`, with the exchange rates given with them.
/// Amounts are positive, as the format writes them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AmountDetails {
    pub(crate) instructed: Option<Amount>,
    pub(crate) settlement: Option<Amount>,
    pub(crate) counter_value: Option<Amount>,
    pub(crate) announced: Option<Amount>,
    pub(crate) proprietary: Vec<NamedAmount>,
    pub(crate) exchange_rates: Vec<ExchangeRate>,
}

impl AmountDetails {
    /// The amount in the currency of the order (`InstdAmt`).
    pub fn instructed(&self) -> Option<Amount> {
        self.instructed
    }

    /// The amount in the settlement currency (`TxAmt`).
    pub fn settlement(&self) -> Option<Amount> {
        self.settlement
    }

    /// The countervalue in the account's currency, before the account
    /// servicer's charges (`CntrValAmt`).
    pub fn counter_value(&self) -> Option<Amount> {
        self.counter_value
    }

    /// The amount announced to the customer (`AnncdPstngAmt`).
    pub fn announced(&self) -> Option<Amount> {
        self.announced
    }

    /// Amounts the bank names itself (`PrtryAmt`).
    pub fn proprietary(&self) -> &[NamedAmount] {
        &self.proprietary
    }

    /// The exchange rates, in the order of [`AmountKind`].
    pub fn exchange_rates(&self) -> &[ExchangeRate] {
        &self.exchange_rates
    }

    /// Whether there is more than the two amounts a transaction has fields
    /// of its own for.
    #[cfg(feature = "xml")]
    pub(crate) fn exceeds_the_common_two(&self) -> bool {
        self.counter_value.is_some()
            || self.announced.is_some()
            || !self.proprietary.is_empty()
            || !self.exchange_rates.is_empty()
    }
}

/// Who bears a charge (camt `Br`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChargeBearer {
    /// The creditor (`CRED`).
    Creditor,
    /// The debtor (`DEBT`).
    Debtor,
    /// Each side its own bank's (`SHAR`).
    Shared,
    /// As the rules of the scheme say (`SLEV`), in SEPA: shared.
    ServiceLevel,
    /// A code the reader has no name for.
    Other,
}

/// The tax on a charge or an interest (camt `TaxCharges2`).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Tax {
    pub(crate) kind: Option<String>,
    pub(crate) rate: Option<Decimal>,
    pub(crate) amount: Option<Amount>,
}

impl Tax {
    /// What tax it is (`Id`), for example `VAT`.
    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    /// The rate in per cent.
    pub fn rate(&self) -> Option<Decimal> {
        self.rate
    }

    /// The amount. Positive.
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }
}

impl fmt::Debug for Tax {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tax").field("rate", &self.rate).field("amount", &self.amount).finish_non_exhaustive()
    }
}

/// One charge (camt `Chrgs/Rcrd`; in version 02 each `Chrgs`).
#[derive(Clone, PartialEq, Eq)]
pub struct Charge {
    pub(crate) amount: Amount,
    pub(crate) credit: Option<bool>,
    pub(crate) included: Option<bool>,
    pub(crate) code: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) rate: Option<Decimal>,
    pub(crate) bearer: Option<ChargeBearer>,
    pub(crate) agent: Option<String>,
    pub(crate) tax: Option<Box<Tax>>,
}

impl Charge {
    /// The amount. Positive: [`Charge::is_credit`] says which way it goes.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// Whether the charge is credited (`CRDT`, a fee paid back) rather than
    /// debited (`DBIT`); `None` where the bank does not say.
    pub fn is_credit(&self) -> Option<bool> {
        self.credit
    }

    /// Whether the charge is part of the amount booked; `false` means that
    /// it is announced only (`ChrgInclInd`, not in version 02).
    pub fn is_included(&self) -> Option<bool> {
        self.included
    }

    /// The kind of charge as an ISO code (`Tp/Cd`): `COMM` commission,
    /// `BRKF` brokerage.
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The kind of charge in the bank's own terms (`Tp/Prtry/Id`).
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The rate of the charge in per cent.
    pub fn rate(&self) -> Option<Decimal> {
        self.rate
    }

    /// Who bears it.
    pub fn bearer(&self) -> Option<ChargeBearer> {
        self.bearer
    }

    /// The bank that takes the charge (`Agt`, in version 02 `Pty`): its
    /// name, or else its BIC.
    pub fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    /// The tax on the charge.
    pub fn tax(&self) -> Option<&Tax> {
        self.tax.as_deref()
    }
}

impl fmt::Debug for Charge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Charge")
            .field("amount", &self.amount)
            .field("credit", &self.credit)
            .field("included", &self.included)
            .field("bearer", &self.bearer)
            .field("tax", &self.tax)
            .finish_non_exhaustive()
    }
}
