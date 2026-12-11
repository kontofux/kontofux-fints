//! Account statements as typed values: what MT940/MT942 and camt.052/053/054
//! say, in one model.
//!
//! The model carries the fields the formats define; it does not interpret
//! them. There is no categorisation, no deduplication and no notion of "the
//! same transaction in two statements": that is a ledger, and a ledger is
//! the application's.
//!
//! Every reader produces this model. Where the formats differ, the model
//! follows ISO 20022 (camt) and the MT reader maps onto it; the mapping is
//! documented with each reader. Fields a format cannot express are absent,
//! never invented.
//!
//! # Two levels
//!
//! A [`Statement`] has [`Entry`]s, and each entry has
//! [`TransactionDetails`], as camt has `Ntry` and `NtryDtls/TxDtls`. The
//! entry is what the bank booked as one line: its amount (for a batch the
//! sum), dates, status, reversal indicator, the bank's reference and the
//! [`Batch`] it books. The details are what each transaction is: its own
//! amount, references, counterparty and remittance. A single booking has one
//! set of details; a batch booking that the bank itemises has one per
//! transaction (DFÜ agreement appendix 3, chapters 7.4 and 7.5). Nothing of
//! the booking is lost by itemising it, and nothing of the transactions is
//! lost by booking them together. Where an application wants one line per
//! transaction, [`Statement::transactions`] is that flat view, derived from
//! the two levels.
//!
//! Statement data is personal data: `Debug` of the types in this module
//! prints structure and sizes, not names, purposes or account numbers.

mod amounts;
mod card;
pub(crate) mod check;
mod details;
mod entry;
mod flat;
mod interest;
mod moment;
mod more;
mod party;
mod structured;
mod summary;

pub use self::amounts::{AmountDetails, AmountKind, Charge, ChargeBearer, ExchangeRate, NamedAmount, Tax};
pub use self::card::Card;
#[cfg(feature = "xml")]
pub(crate) use self::card::mask;
#[cfg(feature = "xml")]
pub(crate) use self::details::MoreRemittance;
pub(crate) use self::details::{MoreReferences, cheque_number};
pub use self::details::{OtherReference, References, Remittance, TransactionCode, TransactionDetails};
pub use self::entry::{Batch, Entry, EntryStatus};
pub use self::flat::Transaction;
pub use self::interest::{Interest, InterestRate};
pub use self::moment::{DateTime, TimeRange};
pub(crate) use self::more::{MoreDetails, MoreEntry};
pub use self::more::{OtherField, ReturnDetails, TransactionDates};
#[cfg(feature = "xml")]
pub(crate) use self::party::MoreParty;
pub use self::party::{Address, Party};
pub use self::structured::{DocumentAmount, DocumentAmountKind, ReferredDocument, StructuredRemittance};
pub(crate) use self::summary::MoreStatement;
pub use self::summary::{CreditLine, Summary, Totals};

use crate::diag::Unreadable;
use crate::types::{Amount, Currency, Date};

/// `value` in a box of its own, or nothing where it is empty: how a value
/// keeps what few of its kind have.
pub(crate) fn boxed<T: Default + PartialEq>(value: T) -> Option<Box<T>> {
    (value != T::default()).then(|| Box::new(value))
}

/// The value of an identification that says there is none (`EndToEndId`
/// `NOTPROVIDED`; MT `EREF+NOTPROVIDED`, which [DK 8.2.4] says "will not
/// be entered"): read as absent.
pub(crate) const NOT_PROVIDED: &str = "NOTPROVIDED";

/// What a balance says about the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BalanceKind {
    /// The booked balance at the start of the statement (camt `PRCD`,
    /// `OPBD`; MT940 `:60F:`).
    Opening,
    /// The booked balance at the end of the statement (camt `CLBD`; MT940
    /// `:62F:`).
    Closing,
    /// The balance at the start of a page of a statement the bank split
    /// over several pages (camt `OPBD` with the sub-type `INTM`, as
    /// appendix 3, 7.1.5 prescribes for a split statement; MT940 `:60M:`).
    InterimOpening,
    /// The balance at the end of a page of a split statement (camt `CLBD`
    /// with the sub-type `INTM`; MT940 `:62M:`).
    InterimClosing,
    /// An interim booked balance within the day (camt `ITBD`).
    Interim,
    /// What can be disposed of now (camt `CLAV`; MT940 `:64:`).
    Available,
    /// What will be available at a future value date (camt `FWAV`; MT940
    /// `:65:`).
    ForwardAvailable,
    /// The balance including entries that are expected but not booked
    /// (camt `XPCD`).
    Expected,
    /// A balance type the reader has no name for.
    Other,
}

/// One balance of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Balance {
    pub(crate) kind: BalanceKind,
    pub(crate) amount: Amount,
    pub(crate) date: Option<Date>,
    pub(crate) date_time: Option<DateTime>,
    pub(crate) credit_lines: Vec<CreditLine>,
}

impl Balance {
    /// What the balance says.
    pub fn kind(&self) -> BalanceKind {
        self.kind
    }

    /// The balance; negative if the account is overdrawn.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// The day the balance refers to. `None` only where the format says
    /// there is none: the opening balance of an account's first MT940
    /// statement, dated `000000` (DFÜ agreement appendix 3, 8.2.2).
    pub fn date(&self) -> Option<Date> {
        self.date
    }

    /// The date and time the balance refers to, where the bank gives the
    /// time (`Dt/DtTm`). camt only.
    pub fn date_time(&self) -> Option<DateTime> {
        self.date_time
    }

    /// The credit lines the bank states with the balance (`CdtLine`). camt
    /// only.
    pub fn credit_lines(&self) -> &[CreditLine] {
        &self.credit_lines
    }
}

/// One statement, report or notification: an account, its balances and its
/// entries, as one message of the format carries them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub(crate) id: Option<String>,
    pub(crate) sequence: Option<String>,
    pub(crate) account: Party,
    pub(crate) currency: Option<Currency>,
    pub(crate) balances: Vec<Balance>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) unreadable: Vec<Unreadable>,
    pub(crate) additional_information: Option<String>,
    pub(crate) more: MoreStatement,
}

impl Statement {
    /// A statement without content, for a reader to fill.
    #[cfg(any(feature = "xml", test))]
    pub(crate) fn empty() -> Self {
        Self {
            id: None,
            sequence: None,
            account: Party::default(),
            currency: None,
            balances: Vec::new(),
            entries: Vec::new(),
            unreadable: Vec::new(),
            additional_information: None,
            more: MoreStatement::default(),
        }
    }

    /// The identification of the message (`Stmt/Id`, `Rpt/Id`; MT940
    /// `:20:`).
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }
    /// The statement and page number as the bank counts them (`ElctrncSeqNb`
    /// or `LglSeqNb`; MT940 `:28C:`).
    pub fn sequence(&self) -> Option<&str> {
        self.sequence.as_deref()
    }

    /// The account.
    pub fn account(&self) -> &Party {
        &self.account
    }

    /// The currency of the account, where the statement names it.
    pub fn currency(&self) -> Option<Currency> {
        self.currency
    }

    /// Every balance of the statement, in document order.
    pub fn balances(&self) -> &[Balance] {
        &self.balances
    }

    /// The first balance of `kind`.
    pub fn balance(&self, kind: BalanceKind) -> Option<&Balance> {
        self.balances.iter().find(|balance| balance.kind == kind)
    }

    /// The entries, in document order. Entries that could not be read are
    /// not among them: see [`Statement::is_complete`].
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entries of the document the reader could not read and left out
    /// (an MT940 `:61:` whose amount is not a number or whose parts are not
    /// where the field has them; a camt `Ntry` without a readable amount
    /// and credit/debit indicator), in document order. Each names where it
    /// is; [`Location::entry`](crate::Location::entry) is the position in
    /// [`Statement::entries`] where it is missing.
    pub fn unreadable(&self) -> &[Unreadable] {
        &self.unreadable
    }

    /// Whether every entry of the statement could be read. An incomplete
    /// statement must not be presented as the account's bookings: its
    /// entries do not add up to its balances. A caller that cannot show
    /// the gap treats it as an error.
    pub fn is_complete(&self) -> bool {
        self.unreadable.is_empty()
    }

    /// What the bank says about the statement as a whole, not about an
    /// entry (camt `AddtlStmtInf`, `AddtlRptInf`; the `:86:` field after
    /// the closing balance of MT940, DFÜ agreement appendix 3, 8.2.2), its
    /// lines joined by a line feed.
    pub fn additional_information(&self) -> Option<&str> {
        self.additional_information.as_deref()
    }

    /// When the bank created the statement (camt `CreDtTm` of the statement,
    /// or else of the message; MT942 `:13D:`).
    pub fn created_at(&self) -> Option<DateTime> {
        self.more.created_at
    }

    /// The time the statement covers (`FrToDt`). camt only.
    pub fn period(&self) -> Option<TimeRange> {
        self.more.period
    }

    /// The totals the bank states for the entries (camt `TxsSummry`; MT942
    /// `:90D:` and `:90C:`).
    pub fn summary(&self) -> Option<&Summary> {
        self.more.summary.as_ref()
    }

    /// The interest conditions of the account (`Intrst`). camt only.
    pub fn interest(&self) -> &[Interest] {
        &self.more.interest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Decimal, Iban};

    fn money(cents: i64) -> Amount {
        Amount { value: Decimal::new(cents, 2).unwrap(), currency: Currency::EUR }
    }

    #[test]
    fn people_and_references_are_not_printed() {
        let party = Party {
            name: Some("Erika Mustermann".to_owned()),
            iban: Some(Iban::parse("DE89370400440532013000").unwrap()),
            ..Party::default()
        };
        let debug = format!("{party:?}");
        assert!(debug.contains("has_name: true") && !debug.contains("Erika") && !debug.contains("0532"), "{debug}");

        let references = References { end_to_end_id: Some("RE-2026-42".to_owned()), ..References::default() };
        assert!(!format!("{references:?}").contains("RE-2026"));
        let remittance = Remittance { unstructured: vec!["Miete November".to_owned()], ..Remittance::default() };
        assert!(!format!("{remittance:?}").contains("Miete"));
    }

    #[test]
    fn a_statement_finds_its_balances_by_kind() {
        let balance = |kind, cents| Balance {
            kind,
            amount: money(cents),
            date: Date::new(2026, 11, 18).ok(),
            date_time: None,
            credit_lines: Vec::new(),
        };
        let statement = Statement {
            currency: Some(Currency::EUR),
            balances: vec![balance(BalanceKind::Opening, 10_000), balance(BalanceKind::Closing, 8_750)],
            ..Statement::empty()
        };
        assert_eq!(statement.balance(BalanceKind::Closing).unwrap().amount(), money(8_750));
        assert!(statement.balance(BalanceKind::Available).is_none());
        assert_eq!(statement.balances().len(), 2);
    }

    #[test]
    fn transaction_codes_expose_each_scheme() {
        let code = TransactionCode {
            domain: Some("PMNT".to_owned()),
            family: Some("RCDT".to_owned()),
            sub_family: Some("ESCT".to_owned()),
            proprietary: Some("NTRF+166".to_owned()),
            swift: Some("NTRF".to_owned()),
            gvc: Some(166),
            ..TransactionCode::default()
        };
        assert_eq!(code.iso(), Some(("PMNT", "RCDT", "ESCT")));
        assert_eq!((code.swift(), code.gvc()), (Some("NTRF"), Some(166)));
        assert!(TransactionCode::default().iso().is_none());
    }

    fn details(cents: Option<i64>, end_to_end_id: &str) -> TransactionDetails {
        TransactionDetails {
            amount: cents.map(money),
            references: References { end_to_end_id: Some(end_to_end_id.to_owned()), ..References::default() },
            ..TransactionDetails::default()
        }
    }

    fn entry(cents: i64, transactions: Vec<TransactionDetails>) -> Entry {
        Entry {
            status: EntryStatus::Booked,
            booking_date: Date::new(2026, 11, 18).ok(),
            value_date: Date::new(2026, 11, 18).ok(),
            amount: money(cents),
            reversal: false,
            reference: None,
            bank_reference: Some("BANKREF-1".to_owned()),
            code: TransactionCode::default(),
            batch: None,
            statement_date: None,
            transactions,
            more: None,
        }
    }

    fn statement(entries: Vec<Entry>) -> Statement {
        Statement { currency: Some(Currency::EUR), entries, ..Statement::empty() }
    }

    #[test]
    fn the_flat_view_has_one_item_per_transaction_with_its_entry() {
        let batch = entry(-30_000, vec![details(Some(-12_000), "SAL-1"), details(Some(-18_000), "SAL-2")]);
        let single = entry(15_534, vec![details(None, "RE-42")]);
        let bare = entry(-250, Vec::new());
        let statement = statement(vec![batch, single, bare]);

        let flat: Vec<Transaction<'_>> = statement.transactions().collect();
        let amounts: Vec<Option<Amount>> = flat.iter().map(Transaction::amount).collect();
        assert_eq!(amounts, [Some(money(-12_000)), Some(money(-18_000)), Some(money(15_534)), Some(money(-250))]);
        let ids: Vec<Option<&str>> = flat.iter().map(|item| item.references().end_to_end_id()).collect();
        assert_eq!(ids, [Some("SAL-1"), Some("SAL-2"), Some("RE-42"), None]);
        assert!(std::ptr::eq(flat[1].entry(), &statement.entries()[0]));
        assert_eq!(flat[1].entry().bank_reference(), Some("BANKREF-1"));
        assert!(flat[3].details().is_none() && flat[3].remittance().unstructured().is_empty());
    }

    #[test]
    fn the_flat_amount_of_a_single_transaction_is_the_amount_booked() {
        // Whatever the details say (camt version 02 has only the
        // settlement amount `TxAmt`), one transaction is the entry.
        let single = entry(-9_231, vec![details(Some(-10_000), "RE-42")]);
        let statement = statement(vec![single]);
        let flat: Vec<Transaction<'_>> = statement.transactions().collect();
        assert_eq!(flat[0].amount(), Some(money(-9_231)));
    }

    #[test]
    fn a_statement_with_an_unreadable_entry_is_incomplete() {
        let mut statement = statement(Vec::new());
        assert!(statement.is_complete());
        let location = crate::diag::Location::new(Some(7), ":61:");
        statement.unreadable.push(Unreadable::new(crate::DiagnosticKind::InvalidAmount, location));
        assert!(!statement.is_complete());
        assert_eq!(statement.unreadable()[0].location.line, Some(7));
    }

    #[test]
    fn a_batch_transaction_without_an_amount_has_none_in_the_flat_view() {
        let batch = entry(-30_000, vec![details(None, "SAL-1"), details(None, "SAL-2")]);
        let statement = statement(vec![batch]);
        assert!(statement.transactions().all(|item| item.amount().is_none()));
    }

    #[test]
    fn single_transaction_shortcuts_of_an_entry_are_empty_for_a_batch() {
        let mut single = details(None, "RE-42");
        single.remittance.unstructured = vec!["Rechnung 42".to_owned()];
        single.counterparty = Some(Party { name: Some("Erika Mustermann".to_owned()), ..Party::default() });
        let entry_of_one = entry(1_250, vec![single]);
        assert_eq!(entry_of_one.remittance().unstructured(), ["Rechnung 42"]);
        assert_eq!(entry_of_one.counterparty().and_then(Party::name), Some("Erika Mustermann"));

        let batch = entry(-30_000, vec![details(None, "SAL-1"), details(None, "SAL-2")]);
        assert!(batch.details().is_none() && batch.counterparty().is_none());
        assert!(batch.remittance().unstructured().is_empty());
    }
}
