//! Übersicht Kontoauszüge (`HKKAU`) [Messages C.2.1.1.4].

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::address::{kti, ktv, national};
use crate::sealed;
use crate::types::{AccountRef, Date, DocumentId, Time, Touchdown};
use crate::v3::segment::Segment;
use crate::v3::segment::business::electronic::ReceiptState;
use crate::v3::segment::business::electronic::overview::{HikauV1, HikauV2, HikauV3, Hkkau, HkkauV1, HkkauV2, HkkauV3};
use crate::v3::segment::element::{An, Num};

/// Lists the statements the bank created for an account: which were
/// fetched and acknowledged, and which can be fetched (again) with
/// [`ElectronicStatements::number`](super::ElectronicStatements::number) or
/// [`ElectronicStatements::document_id`](super::ElectronicStatements::document_id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementOverview {
    account: AccountRef,
    touchdown: Option<Touchdown>,
}

impl StatementOverview {
    /// The statements of `account`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// use kontofux_fints::op::StatementOverview;
    ///
    /// let step = access.execute(&credentials, StatementOverview::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), touchdown: None }
    }

    /// The account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for StatementOverview {}

impl Operation for StatementOverview {
    type Output = Vec<StatementSummary>;
    const KIND: OperationKind = OperationKind::StatementOverview;

    /// `HKKAU` 1 (`ktv`), 2 or 3 (`kti`) [Messages C.2.1.1.4], without
    /// "Maximale Anzahl Einträge".
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkkau>()?;
        cx.permitted(&self.account, HkkauV3::ID)?;
        let touchdown = self.touchdown.clone();
        let plan = Plan::new(HkkauV3::ID);
        Ok(match version {
            1 => plan.segment(HkkauV1 { account: ktv(&national(&self.account, cx))?, max_entries: None, touchdown }),
            2 => plan.segment(HkkauV2 { account: kti(&self.account, cx)?, max_entries: None, touchdown }),
            _ => plan.segment(HkkauV3 { account: kti(&self.account, cx)?, max_entries: None, touchdown }),
        })
    }

    /// One summary per `HIKAU`, in the bank's order; none for an answer
    /// without statements.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<StatementSummary>, Error> {
        let mut summaries = Vec::new();
        for hikau in answer.responses::<HikauV1>()? {
            let entry = Entry { number: Some(hikau.number), year: hikau.year, document_id: None };
            summaries.push(entry.summary(
                hikau.receipt,
                hikau.fetchable,
                hikau.created,
                hikau.created_at,
                hikau.creation,
            ));
        }
        for hikau in answer.responses::<HikauV2>()? {
            let entry = Entry { number: Some(hikau.number), year: hikau.year, document_id: None };
            summaries.push(entry.summary(
                hikau.receipt,
                hikau.fetchable,
                hikau.created,
                hikau.created_at,
                hikau.creation,
            ));
        }
        for hikau in answer.responses::<HikauV3>()? {
            let entry = Entry { number: hikau.number, year: hikau.year, document_id: hikau.document_id };
            summaries.push(entry.summary(
                hikau.receipt,
                hikau.fetchable,
                hikau.created,
                hikau.created_at,
                hikau.creation,
            ));
        }
        Ok(summaries)
    }
}

paged_by_touchdown!(StatementOverview);

/// What names a statement of `HIKAU`.
struct Entry {
    number: Option<Num<5>>,
    year: Option<Num<4>>,
    document_id: Option<An<256>>,
}

impl Entry {
    fn summary(
        self,
        receipt: ReceiptState,
        fetchable: bool,
        created: Option<Date>,
        created_at: Option<Time>,
        creation: Option<An<30>>,
    ) -> StatementSummary {
        StatementSummary {
            number: self.number.and_then(|number| u32::try_from(number.get()).ok()),
            year: self.year.and_then(|year| u16::try_from(year.get()).ok()),
            document_id: self.document_id.map(|id| DocumentId::from_wire(id.as_str().to_owned())),
            receipt: match receipt {
                ReceiptState::NotNeeded => ReceiptStatus::NotNeeded,
                ReceiptState::Acknowledged => ReceiptStatus::Acknowledged,
                // An unknown state may need the receipt: acknowledging
                // once too often is harmless, never acknowledging is not.
                ReceiptState::Open | ReceiptState::Other(_) => ReceiptStatus::Open,
            },
            fetchable,
            created,
            created_at,
            creation: creation.map(|creation| creation.as_str().to_owned()),
        }
    }
}

/// Whether a statement was acknowledged ("Quittierung", Messages D).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReceiptStatus {
    /// No acknowledgement needed.
    NotNeeded,
    /// Fetched and acknowledged.
    Acknowledged,
    /// Fetched, the acknowledgement is outstanding.
    Open,
}

/// One statement of the overview (`HIKAU`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementSummary {
    number: Option<u32>,
    year: Option<u16>,
    document_id: Option<DocumentId>,
    receipt: ReceiptStatus,
    fetchable: bool,
    created: Option<Date>,
    created_at: Option<Time>,
    creation: Option<String>,
}

impl StatementSummary {
    /// The statement's number; from HIKAU 3 on, a statement may have a
    /// document id instead.
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// The year the number counts in.
    pub fn year(&self) -> Option<u16> {
        self.year
    }

    /// The bank's document id (HIKAU 3).
    pub fn document_id(&self) -> Option<&DocumentId> {
        self.document_id.as_ref()
    }

    /// Whether the statement was acknowledged.
    pub fn receipt(&self) -> ReceiptStatus {
        self.receipt
    }

    /// Whether the statement can be fetched ("Abholung möglich").
    pub fn is_fetchable(&self) -> bool {
        self.fetchable
    }

    /// When the bank created the statement.
    pub fn created(&self) -> Option<(Date, Option<Time>)> {
        self.created.map(|date| (date, self.created_at))
    }

    /// How the statement was created ("Erstellart", e.g. a statement
    /// printer or the internet), in the bank's words.
    pub fn creation(&self) -> Option<&str> {
        self.creation.as_deref()
    }
}
