//! The direct debits the mock bank holds and how it treats them
//! [Messages C.10.2.5, C.10.2.6, C.10.3.2, C.10.3.3]: the pending single
//! debits (`HIDBS`, `HIBBS`) and batches (`HIDMB`, `HIBMB`) it lists, and
//! the parameters of its direct debit transactions.

use kontofux_fints::payload::SepaDocument;
use kontofux_fints::types::{Amount, Date, Iban};

use super::scenario::Scenario;

/// A pending single direct debit the bank holds, listed with its document.
///
/// By default a SEPA core direct debit the bank lists as changeable and
/// deletable ("Auftrag änderbar/löschbar" = J).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockDirectDebit {
    pub(crate) account: Iban,
    pub(crate) order_id: String,
    pub(crate) document: SepaDocument,
    pub(crate) b2b: bool,
    pub(crate) changeable: Option<bool>,
    pub(crate) deletable: Option<bool>,
}

impl MockDirectDebit {
    /// A pending CORE debit for the creditor's `account`, with the bank's id
    /// `order_id`.
    pub fn new(account: Iban, order_id: &str, document: SepaDocument) -> Self {
        Self {
            account,
            order_id: order_id.to_owned(),
            document,
            b2b: false,
            changeable: Some(true),
            deletable: Some(true),
        }
    }

    /// A B2B debit instead, listed by `HKBBS`.
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.b2b = true;
        self
    }

    /// What the bank says about changing the debit (`None`: nothing).
    #[must_use]
    pub fn changeable(mut self, changeable: Option<bool>) -> Self {
        self.changeable = changeable;
        self
    }

    /// What the bank says about cancelling the debit (`None`: nothing).
    #[must_use]
    pub fn deletable(mut self, deletable: Option<bool>) -> Self {
        self.deletable = deletable;
        self
    }

    /// The bank's id of the debit.
    pub fn order_id(&self) -> &str {
        &self.order_id
    }

    /// The creditor's account.
    pub fn account(&self) -> &Iban {
        &self.account
    }

    /// The debit's document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }
}

/// A pending batch of direct debits the bank holds, listed by its totals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockDebitBatch {
    pub(crate) account: Iban,
    pub(crate) order_id: String,
    pub(crate) submitted: Date,
    pub(crate) collection: Date,
    pub(crate) count: u32,
    pub(crate) total: Amount,
    pub(crate) b2b: bool,
}

impl MockDebitBatch {
    /// A pending CORE batch of `count` debits summing up to `total`, for
    /// the creditor's `account`, submitted on `submitted` and to be
    /// collected on `collection`.
    pub fn new(account: Iban, order_id: &str, submitted: Date, collection: Date, count: u32, total: Amount) -> Self {
        Self { account, order_id: order_id.to_owned(), submitted, collection, count, total, b2b: false }
    }

    /// A B2B batch instead, listed by `HKBMB`.
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.b2b = true;
        self
    }

    /// The bank's id of the batch.
    pub fn order_id(&self) -> &str {
        &self.order_id
    }
}

/// How the mock bank treats direct debits: what it holds and the
/// parameters it announces.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct MockDebits {
    /// The pending single debits of the scenario.
    pub(crate) pending: Vec<MockDirectDebit>,
    /// The pending batches of the scenario.
    pub(crate) batches: Vec<MockDebitBatch>,
    /// "Senden der Auftragsdaten erforderlich" of `HIDSLS`/`HIBSLS`.
    pub(crate) cancel_needs_order_data: bool,
    /// "Summenfeld benötigt" of `HIDMES`/`HIBMES`.
    pub(crate) control_sum_required: bool,
    /// How many pending debits one answer lists before a touchdown point;
    /// all at once if `None`.
    pub(crate) per_page: Option<usize>,
    /// The one segment version of the debit transactions the bank offers;
    /// the highest the standard defines if `None`.
    pub(crate) version: Option<u16>,
    /// Whether the bank lists its direct debit submissions in `HIVPPS`.
    pub(crate) payee_checked: bool,
    /// "Zeitraum möglich" of the listings' parameters.
    pub(crate) period_allowed: bool,
}

impl MockDebits {
    /// The segment version of the transactions that have two: the
    /// scenario's, or the highest (2).
    pub(crate) fn version(&self) -> u16 {
        self.version.unwrap_or(2)
    }
}

/// The pending direct debits and batches the bank holds while it runs:
/// the scenario's at first, then as submissions, changes and
/// cancellations leave them.
#[derive(Debug, Clone, Default)]
pub(crate) struct DebitBook {
    pub(crate) pending: Vec<MockDirectDebit>,
    pub(crate) batches: Vec<MockDebitBatch>,
}

impl DebitBook {
    /// What the scenario says the bank holds.
    pub(crate) fn of(scenario: &Scenario) -> Self {
        Self { pending: scenario.debits.pending.clone(), batches: scenario.debits.batches.clone() }
    }
}

impl Scenario {
    /// The bank holds `debit`, pending: it lists it, and changes or cancels
    /// it on request (default: none).
    #[must_use]
    pub fn pending_debit(mut self, debit: MockDirectDebit) -> Self {
        self.debits.pending.push(debit);
        self
    }

    /// The bank holds `batch`, pending (default: none).
    #[must_use]
    pub fn pending_debit_batch(mut self, batch: MockDebitBatch) -> Self {
        self.debits.batches.push(batch);
        self
    }

    /// Whether a cancellation of a single debit must carry its document
    /// ("Senden der Auftragsdaten erforderlich", [Messages C.10.2.5.4.7];
    /// default: no).
    #[must_use]
    pub fn debit_cancel_needs_order_data(mut self, needed: bool) -> Self {
        self.debits.cancel_needs_order_data = needed;
        self
    }

    /// Whether a batch must state its sum ("Summenfeld benötigt",
    /// [Messages C.10.3.2.2.1]; default: no).
    #[must_use]
    pub fn debit_control_sum_required(mut self, required: bool) -> Self {
        self.debits.control_sum_required = required;
        self
    }

    /// Lists at most `debits` pending single debits per answer, continuing
    /// with a touchdown point (default: all at once).
    #[must_use]
    pub fn pending_debits_per_page(mut self, debits: usize) -> Self {
        self.debits.per_page = Some(debits);
        self
    }

    /// Offers only `version` of the direct debit transactions that have
    /// two (submission and listing of single debits, submission of
    /// batches; default: version 2).
    #[must_use]
    pub fn debit_version(mut self, version: u16) -> Self {
        self.debits.version = Some(version);
        self
    }

    /// Whether the bank lists the submission of direct debits (`HKDSE`,
    /// `HKBSE`, `HKDME`, `HKBME`) in `HIVPPS` as orders that need a
    /// Verification of Payee, besides its credit transfers (default: no).
    /// Debit files are "grundsätzlich nicht VOP-pflichtig" [VOP E.8.3.3],
    /// but the parameter data decide [VOP D "VOP-pflichtiger
    /// Zahlungsverkehrsauftrag"]. Takes effect with
    /// [`Scenario::payee_check`].
    #[must_use]
    pub fn debit_payee_check(mut self, checked: bool) -> Self {
        self.debits.payee_checked = checked;
        self
    }

    /// Whether the listings of pending debits and batches may be limited to
    /// a period ("Zeitraum möglich" of `HIDBSS`, `HIBBSS`, `HIDMBS`,
    /// `HIBMBS`; default: no). With it, the bank lists only the batches
    /// collected within the period asked for.
    #[must_use]
    pub fn debit_list_period(mut self, allowed: bool) -> Self {
        self.debits.period_allowed = allowed;
        self
    }
}
