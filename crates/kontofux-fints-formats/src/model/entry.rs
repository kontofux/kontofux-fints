//! One booking of a statement: the upper level of the two-level model.

use super::details::NO_REMITTANCE;
use super::{
    AmountDetails, Card, Charge, DateTime, Interest, MoreEntry, Party, Remittance, TransactionCode, TransactionDetails,
};
use crate::types::{Amount, Date};

/// Whether an entry is on the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntryStatus {
    /// Booked (camt `BOOK`; every entry of an MT940).
    Booked,
    /// Announced but not booked (camt `PDNG`; the entries of an MT942).
    Pending,
    /// For information only (camt `INFO`).
    Information,
    /// On the bank's books, to be credited or debited at a future date
    /// (camt `FUTR`, an ISO code for camt.052 and camt.054 that the DFÜ
    /// agreement does not use, appendix 3, 7.2.6). Not booked yet, and not
    /// announced as pending either.
    Future,
}

/// What a statement says about the batch an entry books as one sum (camt
/// `NtryDtls/Btch`, DFÜ agreement appendix 3, 7.4 case C).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Batch {
    pub(crate) message_id: Option<String>,
    pub(crate) payment_information_id: Option<String>,
    pub(crate) number_of_transactions: Option<u32>,
    pub(crate) total: Option<Amount>,
}

impl Batch {
    /// The message identification of the document the batch was submitted
    /// in (`Btch/MsgId`, the `MsgId` of a pain message).
    pub fn message_id(&self) -> Option<&str> {
        self.message_id.as_deref()
    }

    /// The payment information identification of the submitted batch
    /// (`Btch/PmtInfId`).
    pub fn payment_information_id(&self) -> Option<&str> {
        self.payment_information_id.as_deref()
    }

    /// How many transactions the batch has (`Btch/NbOfTxs`), whether or not
    /// the statement itemises them.
    pub fn number_of_transactions(&self) -> Option<u32> {
        self.number_of_transactions
    }

    /// The total of the batch (`Btch/TtlAmt` with `Btch/CdtDbtInd`),
    /// signed like [`Entry::amount`].
    pub fn total(&self) -> Option<Amount> {
        self.total
    }
}

/// One booking of a statement: what the bank put on the account as one
/// line, with its amount, dates and reference, and the transactions it
/// consists of.
///
/// The model has two levels, as camt has (DFÜ agreement appendix 3, 7.4
/// and 7.5): what belongs to the booking (amount, dates, status, reversal,
/// the bank's reference, the batch) is on the entry; what belongs to each
/// transaction (references, counterparty, remittance, return reason) is in
/// its [`TransactionDetails`]. A single booking has one transaction; a
/// batch booking ("Sammler") has one per transaction the bank itemises, or
/// one without an amount if it does not. An MT940 entry always has exactly
/// one. [`Statement::transactions`](super::Statement::transactions) is the
/// flat view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub(crate) status: EntryStatus,
    pub(crate) booking_date: Option<Date>,
    pub(crate) value_date: Option<Date>,
    pub(crate) amount: Amount,
    pub(crate) reversal: bool,
    pub(crate) reference: Option<String>,
    pub(crate) bank_reference: Option<String>,
    pub(crate) code: TransactionCode,
    pub(crate) batch: Option<Batch>,
    pub(crate) statement_date: Option<Date>,
    pub(crate) transactions: Vec<TransactionDetails>,
    pub(crate) more: Option<Box<MoreEntry>>,
}

impl Entry {
    /// Whether the entry is booked, pending or for information.
    pub fn status(&self) -> EntryStatus {
        self.status
    }

    /// The day the bank booked the entry (`BookgDt`; the entry date of
    /// `:61:`, which has no year: completed with the year that brings it
    /// closest to the value date, so that an entry booked on 31 December
    /// with a value date of 2 January stays in the old year).
    pub fn booking_date(&self) -> Option<Date> {
        self.booking_date
    }

    /// The booking date, or, for an MT940 entry whose `:61:` has none (the
    /// entry date is optional there), the posting date of the statement's
    /// closing balance `:62a:` (DFÜ agreement appendix 3, 8.2.2: "Posting
    /// date of balance"). German banks deliver one statement per booking
    /// day, so that is the entry's booking day; for a statement that spans
    /// several days it is its last one. `None` where neither is known.
    pub fn booking_date_or_statement(&self) -> Option<Date> {
        self.booking_date.or(self.statement_date)
    }

    /// The value date (`ValDt`; the first subfield of `:61:`).
    pub fn value_date(&self) -> Option<Date> {
        self.value_date
    }

    /// The amount booked: positive for a credit, negative for a debit; for
    /// a batch booking the sum. A reversal keeps the sign of what it does to
    /// the balance (camt: "even if `RvslInd` is true, `DBIT` is a debit
    /// entry"; MT940: `RC` is a debit, `RD` a credit).
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// Whether the entry reverses an earlier one (`RvslInd`; `RC`/`RD` in
    /// `:61:`).
    pub fn is_reversal(&self) -> bool {
        self.reversal
    }

    /// The entry's own reference (`NtryRef`). camt only.
    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    /// The bank's reference of the booking (`Ntry/AcctSvcrRef`; MT940
    /// `:61:` subfield 8, after `//`).
    pub fn bank_reference(&self) -> Option<&str> {
        self.bank_reference.as_deref()
    }

    /// The transaction codes of the booking (`Ntry/BkTxCd`,
    /// `AddtlNtryInf`; MT940 `:86:` subfield `?00`). The codes of each
    /// transaction are [`TransactionDetails::code`].
    pub fn code(&self) -> &TransactionCode {
        &self.code
    }

    /// What the statement says about the batch, if the entry books one.
    pub fn batch(&self) -> Option<&Batch> {
        self.batch.as_ref()
    }

    /// The date and time the bank booked the entry, where it gives the time
    /// (`BookgDt/DtTm`). camt only.
    pub fn booked_at(&self) -> Option<DateTime> {
        self.more.as_ref()?.booked_at
    }

    /// The amounts behind the amount booked, where the bank gives them for
    /// the entry as a whole (`Ntry/AmtDtls`); German banks give them with
    /// the transactions ([`TransactionDetails::original_amount`] and the
    /// getters next to it). camt only.
    pub fn amount_details(&self) -> Option<&AmountDetails> {
        self.more.as_ref()?.amounts.as_deref()
    }

    /// The total of the charges for the entry as a whole, such as those for
    /// a batch (`Ntry/Chrgs`, DFÜ agreement appendix 3, 7.1.6). Those of a
    /// transaction are [`TransactionDetails::charges`]. Positive. camt only.
    pub fn charges(&self) -> Option<Amount> {
        self.more.as_ref()?.charges
    }

    /// The charges for the entry as a whole, one by one. camt only.
    pub fn charge_records(&self) -> &[Charge] {
        self.more.as_ref().map_or(&[], |more| &more.charge_records)
    }

    /// The total of the interest for the entry as a whole, with the tax on
    /// it (`Ntry/Intrst/TtlIntrstAndTaxAmt`). Without a sign. camt version
    /// 08 only.
    pub fn interest_total(&self) -> Option<Amount> {
        self.more.as_ref()?.interest_total
    }

    /// The interest within the amount, where the bank gives it for the
    /// entry as a whole (`Ntry/Intrst`). camt only.
    pub fn interest(&self) -> &[Interest] {
        self.more.as_ref().map_or(&[], |more| &more.interest)
    }

    /// The card and the terminal, where the bank gives them for the entry
    /// as a whole (`Ntry/CardTx`). camt version 08 only.
    pub fn card(&self) -> Option<&Card> {
        self.more.as_ref()?.card.as_deref()
    }

    /// The identification of the message that itemises the entry, a
    /// camt.054 (`AddtlInfInd/MsgId`, DFÜ agreement appendix 3, 7.1.6).
    pub fn details_message_id(&self) -> Option<&str> {
        self.more.as_ref()?.details_message_id.as_deref()
    }

    /// The transactions of the entry, in document order.
    pub fn transactions(&self) -> &[TransactionDetails] {
        &self.transactions
    }

    /// The details of an entry that consists of exactly one transaction;
    /// `None` for an entry without details or with several.
    pub fn details(&self) -> Option<&TransactionDetails> {
        match self.transactions.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }

    /// The counterparty of a single transaction ([`Entry::details`]);
    /// `None` for a batch.
    pub fn counterparty(&self) -> Option<&Party> {
        self.details()?.counterparty()
    }

    /// The remittance information of a single transaction
    /// ([`Entry::details`]); empty for a batch.
    pub fn remittance(&self) -> &Remittance {
        self.details().map_or(&NO_REMITTANCE, TransactionDetails::remittance)
    }
}
