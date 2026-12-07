//! The transactions of an account (`HKKAZ` [Messages C.2.1.1.1] or
//! `HKCAZ` [Messages C.2.3.1.1.1]), paged by touchdown points
//! [Formals B.6.3].
//!
//! The two formats arrive differently, and the types say so:
//!
//! - **MT940** (`HIKAZ`) is one document that the bank may cut anywhere,
//!   even inside a record. A page carries a [`Booked::Fragment`]; the
//!   fragments of all pages are joined before anything parses them.
//! - **camt.052** (`HICAZ`) pages carry one or more *complete* documents
//!   ("Gebuchte camt-Umsätze", `bin`, 1..n [Messages C.2.3.1.1.1]). A page
//!   carries [`Booked::Documents`]; joining their bytes would make one
//!   malformed document, so each is read on its own.
//!
//! [`StatementCollector`] keeps the pages of either kind under a size limit.

mod collect;
mod reply;
mod request;

pub(super) use self::request::common_formats;

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, Date, SepaDescriptor, Touchdown};

pub use self::collect::{StatementCollector, StatementDocuments};

/// The document format to ask for when a bank offers account transactions
/// in more than one ([`Capabilities::statement_formats`](crate::state::Capabilities::statement_formats)).
pub use crate::state::StatementFormat;

/// Asks for the transactions of an account in a period (`HKKAZ` or `HKCAZ`).
///
/// The response may be cut by the bank: use
/// [`pages`](crate::client::Access::pages) or follow
/// [`Reply::touchdown`](crate::feedback::Reply::touchdown) by hand.
///
/// **camt needs the application's word.** `HKCAZ` names the camt.052
/// versions the client can read ("Unterstützte camt-messages", mandatory
/// [Messages C.2.3.1.1.1]), and this library reads none: the application
/// names them with [`Statement::camt_schemas`]. Without them, or when none
/// of them is among the bank's, camt is not requested and the statement
/// comes as MT940 where the bank offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    account: AccountRef,
    from: Option<Date>,
    to: Option<Date>,
    format: Option<StatementFormat>,
    camt: Vec<SepaDescriptor>,
    touchdown: Option<Touchdown>,
}

impl Statement {
    /// The transactions of an account (`&Account` or [`AccountRef`]), for
    /// the longest period the bank offers unless narrowed.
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
    /// use kontofux_fints::op::Statement;
    ///
    /// let step = access.execute(&credentials, Statement::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), from: None, to: None, format: None, camt: Vec::new(), touchdown: None }
    }

    /// Only transactions from this date on.
    #[must_use]
    pub fn since(mut self, date: Date) -> Self {
        self.from = Some(date);
        self
    }

    /// Only transactions up to and including this date.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.to = Some(date);
        self
    }

    /// The format to use if the bank offers it (and, for camt, one of the
    /// versions the application named); otherwise the other one is used.
    /// Without a preference, camt is preferred where it can be used.
    #[must_use]
    pub fn prefer(mut self, format: StatementFormat) -> Self {
        self.format = Some(format);
        self
    }

    /// The camt.052 versions the application can read, best first. The
    /// engine sends those of them that the bank lists for `HKCAZ` (compared
    /// by message name and version, `camt.052.001.08`, whatever URN prefix
    /// either side spells), in the bank's spelling. The bank answers in one
    /// of them, named by each document's [`Payload::format`].
    #[must_use]
    pub fn camt_schemas(mut self, schemas: impl IntoIterator<Item = SepaDescriptor>) -> Self {
        self.camt = schemas.into_iter().collect();
        self
    }

    /// The account asked about.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The period asked for: first and last date, each optional.
    pub fn period(&self) -> (Option<Date>, Option<Date>) {
        (self.from, self.to)
    }

    /// The preferred format, if any.
    pub fn preferred_format(&self) -> Option<StatementFormat> {
        self.format
    }

    /// The camt.052 versions the application named.
    pub fn accepted_camt_schemas(&self) -> &[SepaDescriptor] {
        &self.camt
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for Statement {}

impl Operation for Statement {
    type Output = StatementPage;
    const KIND: OperationKind = OperationKind::Statement;

    /// `HKCAZ` naming the camt versions both sides know, or `HKKAZ` in the
    /// highest version the bank offers, as [`Statement::prefer`] and
    /// [`Statement::camt_schemas`] describe; with the touchdown point of
    /// the page before [Formals B.6.3]. Refused before sending if the bank
    /// offers neither format, the user parameter data permit neither, or
    /// the period ends before it starts.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        request::plan(self, cx)
    }

    /// The page of `HIKAZ` or `HICAZ`; an empty page without either only
    /// with return code 3010, [`ProtocolError::MissingSegment`](crate::error::ProtocolError::MissingSegment)
    /// otherwise.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<StatementPage, Error> {
        reply::page(answer)
    }
}

paged_by_touchdown!(Statement);

/// The booked transactions one page carries.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Booked {
    /// MT940: a fragment of the one document of the whole statement, cut
    /// wherever the bank cut it [Formals B.6.3]. Join the fragments of all
    /// pages in order before parsing ([`StatementCollector`], or
    /// [`Collector`](crate::payload::Collector)).
    Fragment(Payload),
    /// camt.052: one or more complete documents, in the bank's order, each
    /// to be read on its own [Messages C.2.3.1.1.1].
    Documents(Vec<Payload>),
}

impl Booked {
    /// What the page carries, as payloads: the fragment, or the documents.
    pub fn payloads(&self) -> &[Payload] {
        match self {
            Self::Fragment(fragment) => std::slice::from_ref(fragment),
            Self::Documents(documents) => documents,
        }
    }

    /// The format of what the page carries; `None` for an empty list of
    /// documents, which a bank does not send.
    pub fn format(&self) -> Option<&PayloadFormat> {
        self.payloads().first().map(Payload::format)
    }
}

/// One response to a [`Statement`] request.
///
/// Booked transactions as [`Booked`] says; transactions not booked yet as
/// one document (MT942, or camt.052 with entries of status `PDNG`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct StatementPage {
    /// Booked transactions, if the page carries any.
    pub booked: Option<Booked>,
    /// Transactions not booked yet (MT942 or camt.052).
    pub pending: Option<Payload>,
}

impl StatementPage {
    /// A page as the engine reads it from the bank's answer.
    pub fn new(booked: Option<Booked>, pending: Option<Payload>) -> Self {
        Self { booked, pending }
    }
}
