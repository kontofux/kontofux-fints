//! What few transactions and entries have. It is kept in one box each, so
//! that the many without any of it stay small.

use std::fmt;

use super::{
    AmountDetails, Card, Charge, DateTime, ExchangeRate, Interest, NamedAmount, Party, TransactionCode,
    TransactionDetails,
};
use crate::types::{Amount, Date};

/// What only some transactions have.
#[derive(Clone, PartialEq, Eq, Default)]
pub(crate) struct MoreDetails {
    /// Only where it says more than `original_amount` and
    /// `settlement_amount` of the transaction.
    pub amounts: Option<Box<AmountDetails>>,
    pub charge_records: Vec<Charge>,
    pub interest: Vec<Interest>,
    pub interest_total: Option<Amount>,
    pub dates: Option<Box<TransactionDates>>,
    pub card: Option<Box<Card>>,
    pub returned: Option<Box<ReturnDetails>>,
    pub own_party: Option<Box<Party>>,
    pub initiating_party: Option<Box<Party>>,
    pub local_instrument: Option<String>,
    pub additional_information: Option<String>,
    pub other_fields: Vec<OtherField>,
}

impl fmt::Debug for MoreDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoreDetails")
            .field("amounts", &self.amounts)
            .field("charge_records", &self.charge_records)
            .field("interest", &self.interest)
            .field("dates", &self.dates)
            .field("other_fields", &self.other_fields.len())
            .finish_non_exhaustive()
    }
}

impl TransactionDetails {
    /// The countervalue in the account's currency, before the account
    /// servicer's charges (`AmtDtls/CntrValAmt`). Positive.
    pub fn counter_value(&self) -> Option<Amount> {
        self.more_amounts()?.counter_value
    }

    /// The amount the bank had announced to the customer
    /// (`AmtDtls/AnncdPstngAmt`). Positive.
    pub fn announced_amount(&self) -> Option<Amount> {
        self.more_amounts()?.announced
    }

    /// Further amounts under names of the bank's own (`AmtDtls/PrtryAmt`).
    pub fn proprietary_amounts(&self) -> &[NamedAmount] {
        self.more_amounts().map_or(&[], |amounts| &amounts.proprietary)
    }

    /// The rates of the currency conversions (`AmtDtls/…/CcyXchg`), in the
    /// order of [`AmountKind`](super::AmountKind): first the one given with
    /// [`TransactionDetails::original_amount`]. camt only.
    pub fn exchange_rates(&self) -> &[ExchangeRate] {
        self.more_amounts().map_or(&[], |amounts| &amounts.exchange_rates)
    }

    /// The charges one by one (`Chrgs/Rcrd`; in version 02 each `Chrgs`);
    /// their total is [`TransactionDetails::charges`]. camt only.
    pub fn charge_records(&self) -> &[Charge] {
        self.more.as_ref().map_or(&[], |more| &more.charge_records)
    }

    /// The interest within the amount, with the tax on it, where the bank
    /// states a total (`Intrst/TtlIntrstAndTaxAmt`). Without a sign. camt
    /// version 08 only.
    pub fn interest_total(&self) -> Option<Amount> {
        self.more.as_ref()?.interest_total
    }

    /// The interest within the amount, record by record (`Intrst/Rcrd`; in
    /// version 02 each `Intrst`). camt only.
    pub fn interest(&self) -> &[Interest] {
        self.more.as_ref().map_or(&[], |more| &more.interest)
    }

    /// The dates of the payment itself, besides booking and value date
    /// (`RltdDts`). camt only.
    pub fn dates(&self) -> Option<&TransactionDates> {
        self.more.as_ref()?.dates.as_deref()
    }

    /// The card and the terminal of a card payment (`CardTx`). camt
    /// version 08 only.
    pub fn card(&self) -> Option<&Card> {
        self.more.as_ref()?.card.as_deref()
    }

    /// What the bank says about a return besides its reason
    /// ([`TransactionDetails::return_reason`]). camt only.
    pub fn return_details(&self) -> Option<&ReturnDetails> {
        self.more.as_ref()?.returned.as_deref()
    }

    /// The account's own side of the payment, where the bank says more
    /// about it than that: it names an ultimate party on it
    /// ([`Party::ultimate_name`]; camt `UltmtDbtr` or `UltmtCdtr`, MT940
    /// `ABWA+` or `ABWE+`), or the transaction names this side only. In
    /// camt it is given only where its IBAN, the holder's name or another
    /// IBAN on the counterparty's side shows that it is the account's own.
    /// Never the [`TransactionDetails::counterparty`].
    pub fn own_party(&self) -> Option<&Party> {
        self.more.as_ref()?.own_party.as_deref()
    }

    /// Who initiated the payment, where the bank names that party of its
    /// own (`RltdPties/InitgPty`). camt only.
    pub fn initiating_party(&self) -> Option<&Party> {
        self.more.as_ref()?.initiating_party.as_deref()
    }

    /// The rules the payment was made under (`LclInstrm`), as a code:
    /// `INST` for an instant transfer, `CORE` or `B2B` for a direct debit.
    /// camt only.
    pub fn local_instrument(&self) -> Option<&str> {
        self.more.as_ref()?.local_instrument.as_deref()
    }

    /// What else the bank says in words about the transaction (camt
    /// `AddtlTxInf`; of MT940 the text of `:61:` subfield 9 besides
    /// `/OCMT/` and `/CHGS/`).
    pub fn additional_information(&self) -> Option<&str> {
        self.more.as_ref()?.additional_information.as_deref()
    }

    /// The parts of an MT940 field `:86:` that have no other place in the
    /// model, as the bank sent them: unknown subfields, and values that
    /// cannot be read or contradict one that was used. Beyond a hundred in
    /// one entry the rest is left out and reported. Empty for camt.
    pub fn other_fields(&self) -> &[OtherField] {
        self.more.as_ref().map_or(&[], |more| &more.other_fields)
    }

    fn more_amounts(&self) -> Option<&AmountDetails> {
        self.more.as_ref()?.amounts.as_deref()
    }
}

/// What only some entries have.
#[derive(Clone, PartialEq, Eq, Default)]
pub(crate) struct MoreEntry {
    pub booked_at: Option<DateTime>,
    pub amounts: Option<Box<AmountDetails>>,
    pub charges: Option<Amount>,
    pub charge_records: Vec<Charge>,
    pub interest: Vec<Interest>,
    pub interest_total: Option<Amount>,
    pub card: Option<Box<Card>>,
    pub details_message_id: Option<String>,
}

impl fmt::Debug for MoreEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoreEntry")
            .field("booked_at", &self.booked_at)
            .field("amounts", &self.amounts)
            .field("charges", &self.charges)
            .field("charge_records", &self.charge_records)
            .field("interest", &self.interest)
            .finish_non_exhaustive()
    }
}

/// The dates of a payment (camt `RltdDts`, DFÜ agreement appendix 3,
/// 7.1.7.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransactionDates {
    pub(crate) transaction: Option<DateTime>,
    pub(crate) accepted: Option<DateTime>,
    pub(crate) interbank_settlement: Option<Date>,
    pub(crate) trade: Option<Date>,
    pub(crate) contractual_settlement: Option<Date>,
    pub(crate) start: Option<Date>,
    pub(crate) end: Option<Date>,
}

impl TransactionDates {
    /// When the payment was made (`TxDtTm`): of a card payment the time at
    /// the terminal.
    pub fn transaction(&self) -> Option<DateTime> {
        self.transaction
    }

    /// When the bank accepted the order (`AccptncDtTm`): of an instant
    /// transfer its time stamp.
    pub fn accepted(&self) -> Option<DateTime> {
        self.accepted
    }

    /// The settlement between the banks (`IntrBkSttlmDt`).
    pub fn interbank_settlement(&self) -> Option<Date> {
        self.interbank_settlement
    }

    /// The trading day of a security (`TradDt`).
    pub fn trade(&self) -> Option<Date> {
        self.trade
    }

    /// The agreed settlement day of a security (`TradActvtyCtrctlSttlmDt`).
    pub fn contractual_settlement(&self) -> Option<Date> {
        self.contractual_settlement
    }

    /// The start date of the underlying transaction (`StartDt`).
    pub fn start(&self) -> Option<Date> {
        self.start
    }

    /// The end date of the underlying transaction (`EndDt`).
    pub fn end(&self) -> Option<Date> {
        self.end
    }
}

/// What the bank says about a return besides its reason (camt `RtrInf`,
/// DFÜ agreement appendix 3, 7.1.7.12).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ReturnDetails {
    pub(crate) information: Vec<String>,
    pub(crate) original_code: Option<TransactionCode>,
    pub(crate) originator: Option<String>,
}

impl ReturnDetails {
    /// The bank's words for the return (`AddtlInf`), for example
    /// `REJECT Account closed`.
    pub fn information(&self) -> &[String] {
        &self.information
    }

    /// The transaction codes of the payment that was returned
    /// (`OrgnlBkTxCd`).
    pub fn original_code(&self) -> Option<&TransactionCode> {
        self.original_code.as_ref()
    }

    /// The name of who returned the payment (`Orgtr`).
    pub fn originator(&self) -> Option<&str> {
        self.originator.as_deref()
    }
}

impl fmt::Debug for ReturnDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReturnDetails")
            .field("information", &self.information.len())
            .field("original_code", &self.original_code)
            .finish_non_exhaustive()
    }
}

/// A part of a field the reader keeps as the bank sent it, for want of a
/// better place. Personal data: it may hold anything, and `Debug` shows its
/// name only.
#[derive(Clone, PartialEq, Eq)]
pub struct OtherField {
    pub(crate) name: String,
    pub(crate) value: String,
}

impl OtherField {
    /// Which part it is: `?99` for a subfield of `:86:`, `OAMT+` for a
    /// keyword in it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its content, without surrounding white space. Personal data.
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Debug for OtherField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtherField").field("name", &self.name).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::boxed;

    #[test]
    fn a_transaction_without_any_of_it_holds_no_box() {
        assert!(boxed(MoreDetails::default()).is_none() && boxed(MoreEntry::default()).is_none());
        let more = MoreDetails { additional_information: Some("Beleg".to_owned()), ..MoreDetails::default() };
        let details = TransactionDetails { more: boxed(more), ..TransactionDetails::default() };
        assert_eq!(details.additional_information(), Some("Beleg"));
        assert!(!format!("{details:?}").contains("Beleg"));
        // What few have costs the others one pointer.
        assert_eq!(size_of::<Option<Box<MoreDetails>>>(), size_of::<usize>());
    }
}
