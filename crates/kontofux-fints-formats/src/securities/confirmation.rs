//! What the bank confirms of an order: the execution notice, MT 513
//! [Datenformate C.2], and the settlement, MT 515 [Datenformate C.3], as
//! `HIWPO`, `HIWSO` and the order history carry them ("Ausführungsanzeige",
//! "Wertpapierabrechnung" [Messages C.4.1.2.3, C.4.2.2.3]). The readers are
//! [`crate::mt513`] and [`crate::mt515`].

use super::trade::{PartialFill, Trade};
use super::{ExchangeRate, Quantity, Timestamp};
use crate::types::{Amount, Date};

/// Where an order stands after partial fills, sequence `RCAP`
/// [Datenformate C.2 B]: "bei der Restausführung sind im B-Teil immer alle
/// bisherigen Teilausführungen und im C-Teil die Einzelheiten zur
/// Gesamtorder aufzuführen".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderRecap {
    pub(crate) ordered: Quantity,
    pub(crate) previously_executed: Quantity,
    pub(crate) remaining: Quantity,
}

impl OrderRecap {
    /// The whole quantity ordered, `:36B::ORDR//`.
    pub fn ordered(&self) -> Quantity {
        self.ordered
    }

    /// What was executed before the fills of this notice, `:36B::PREX//`.
    pub fn previously_executed(&self) -> Quantity {
        self.previously_executed
    }

    /// What remains of the order, `:36B::REMA//`.
    pub fn remaining(&self) -> Quantity {
        self.remaining
    }
}

/// One execution notice ("Ausführungsanzeige"): one MT 513 message
/// [Datenformate C.2].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionNotice {
    pub(crate) prepared: Option<Timestamp>,
    pub(crate) fills: Vec<PartialFill>,
    pub(crate) recap: Option<OrderRecap>,
    pub(crate) trade: Trade,
}

impl ExecutionNotice {
    /// When the notice was prepared, `A:98C::PREP//`.
    pub fn prepared(&self) -> Option<Timestamp> {
        self.prepared
    }

    /// The partial fills of sequence B1, in document order; empty without
    /// partial fills.
    pub fn partial_fills(&self) -> &[PartialFill] {
        &self.fills
    }

    /// Ordered, previously executed and remaining quantity, sequence B.
    pub fn recap(&self) -> Option<OrderRecap> {
        self.recap
    }

    /// The trade, sequence C.
    pub fn trade(&self) -> &Trade {
        &self.trade
    }
}

/// What an amount of a settlement is, the qualifier of `D3:19A:`
/// [Datenformate C.3], with the "häufig verwendete Abrechnungspositionen"
/// of the chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AmountKind {
    /// `ACRU`, accrued interest ("Stückzinsen").
    AccruedInterest,
    /// `EXEC`, the executing broker's commission.
    ExecutingBroker,
    /// `CHAR`, charges ("Spesen").
    Charges,
    /// `LOCO`, the broker's fee ("Courtage").
    LocalBroker,
    /// `COUN`, national taxes (capital gains or interest tax).
    CountryTax,
    /// `DEAL`, the value of the trade ("Kurswert").
    Deal,
    /// `ISDI`, a discount ("Bonifikation").
    Discount,
    /// `LEVY`, a levy on the payment.
    Levy,
    /// `LOCL`, local tax (solidarity surcharge).
    LocalTax,
    /// `MACO`, clearing or registration fee.
    Clearing,
    /// `MARG`, margin.
    Margin,
    /// `ORGV`, the original face amount.
    OriginalFace,
    /// `POST`, postage.
    Postage,
    /// `REGF`, the XETRA fee.
    XetraFee,
    /// `SHIP`, shipping.
    Shipping,
    /// `SPCN`, commission ("Provision").
    Commission,
    /// `STAM`, stamp duty.
    Stamp,
    /// `STEX`, stock exchange tax.
    ExchangeTax,
    /// `TRAN`, transfer tax.
    TransferTax,
    /// `TRAX`, transaction tax.
    TransactionTax,
    /// `VATA`, value added tax.
    Vat,
    /// `WITH`, withholding tax.
    Withholding,
    /// `OTHR`, other (limit fees, fees for changes and cancellations).
    OtherCharges,
    /// `RESU`, the previous amount of its block converted (all but `OCMT`).
    Converted,
    /// `OCMT`, the settlement amount (`C:19A::SETT//`) converted from or to
    /// euro.
    SettlementConverted,
    /// A qualifier the reader has no name for (reported).
    Other,
}

/// One block of amounts of a settlement, sequence `AMT` [Datenformate C.3
/// D3]: its amounts in order (negative for `N`), with the value date and
/// the exchange rate that converts them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettlementAmounts {
    pub(crate) amounts: Vec<(AmountKind, Amount)>,
    pub(crate) value_date: Option<Date>,
    pub(crate) exchange_rate: Option<ExchangeRate>,
}

impl SettlementAmounts {
    /// The amounts, `:19A:`, in document order.
    pub fn amounts(&self) -> &[(AmountKind, Amount)] {
        &self.amounts
    }

    /// The first amount of `kind`, if any.
    pub fn amount(&self, kind: AmountKind) -> Option<Amount> {
        self.amounts.iter().find(|(found, _)| *found == kind).map(|(_, money)| *money)
    }

    /// The value date, `:98A::VALU//`.
    pub fn value_date(&self) -> Option<Date> {
        self.value_date
    }

    /// The exchange rate, `:92B::EXCH//`.
    pub fn exchange_rate(&self) -> Option<ExchangeRate> {
        self.exchange_rate
    }
}

/// One settlement ("Wertpapierabrechnung"): one MT 515 message
/// [Datenformate C.3].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    pub(crate) prepared: Option<Timestamp>,
    pub(crate) fills: Vec<PartialFill>,
    pub(crate) trade: Trade,
    pub(crate) settled: Timestamp,
    pub(crate) total: Amount,
    pub(crate) amounts: Vec<SettlementAmounts>,
}

impl Settlement {
    /// When the settlement was prepared, `A:98C::PREP//`.
    pub fn prepared(&self) -> Option<Timestamp> {
        self.prepared
    }

    /// The partial fills of sequence B, in document order.
    pub fn partial_fills(&self) -> &[PartialFill] {
        &self.fills
    }

    /// The trade, sequence C.
    pub fn trade(&self) -> &Trade {
        &self.trade
    }

    /// When it was settled, `C:98C::SETT//`.
    pub fn settled(&self) -> Timestamp {
        self.settled
    }

    /// The settlement amount with fees and charges, `C:19A::SETT//`:
    /// negative (`N`) where the customer pays, as for a purchase.
    pub fn total(&self) -> Amount {
        self.total
    }

    /// The blocks of amounts of sequence D, in document order.
    pub fn amounts(&self) -> &[SettlementAmounts] {
        &self.amounts
    }
}
