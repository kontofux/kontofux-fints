//! The electronic statement ("Elektronischer Kontoauszug"): the bank's
//! statements of an account as documents, the overview of them, and the
//! acknowledgement of receipt a bank may require.
//!
//! | Operation | Segment | Output |
//! |---|---|---|
//! | [`ElectronicStatements`] | PDF: `HKEKP` [Messages C.2.5], or `HKEKA` format 3; MT940: `HKEKA` format 1 [Messages C.2.1.1.3]; camt.053: `HKECA` [Messages C.2.3.1.2.1] | one [`ElectronicStatement`] per statement, paged |
//! | [`StatementOverview`] | `HKKAU` [Messages C.2.1.1.4] | one [`StatementSummary`] per statement, paged |
//! | [`AcknowledgeStatements`] | `HKQTG` [Messages C.9.4] | `()` |
//!
//! The documents are opaque to this library: a PDF is handed out as bytes
//! ([`PayloadFormat::Pdf`]) with what the bank says about it (period,
//! number, account, names, file name). The one thing done to the bytes is
//! what the protocol demands: a PDF the bank sent base64 encoded (HIEKP 1
//! always, HIEKP 2 where the BPD say "base64 kodiert") is decoded.
//!
//! # Acknowledgement
//!
//! Where the bank's parameters say "Quittierung benötigt", every statement
//! fetched is acknowledged ([`ElectronicStatement::receipt`]), in the
//! message right after the answer that delivered it, in the same dialog
//! [Messages C.9.4]: execute [`AcknowledgeStatements`] next, before any
//! other request, also before the next page.

mod acknowledge;
mod overview;
mod reply;
mod request;

pub use self::acknowledge::AcknowledgeStatements;
pub use self::overview::{ReceiptStatus, StatementOverview, StatementSummary};

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, Bic, Date, DialogId, DocumentId, Iban, SepaDescriptor, Touchdown};

/// The document format of an electronic statement.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DocumentFormat {
    /// A printable document (PDF): `HKEKP` where the bank offers it,
    /// `HKEKA` with Kontoauszugsformat 3 otherwise.
    Pdf,
    /// SWIFT MT940: `HKEKA` with Kontoauszugsformat 1.
    Mt940,
    /// ISO 20022 camt.053 of one of the named schemas: `HKECA`.
    Camt(Vec<SepaDescriptor>),
}

/// Which statement to ask for: by default every statement not fetched yet.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Selection {
    New,
    Number { number: u32, year: Option<u16> },
    Document(DocumentId),
}

/// Fetches the electronic statements of an account.
///
/// Without a selection the bank delivers every statement not fetched yet
/// (HKEKA 5, HKEKP, HKECA; HKEKA 3 and 4 the current one) [Messages
/// C.2.1.1.3.5]; [`Self::number`] and [`Self::document_id`] ask for one
/// statement again, where the bank allows it ("Kontoauszugsnummer
/// erlaubt"; Dokumenten-ID from HKEKA 6 on). Refused before sending when
/// the bank does not offer the format or the selection.
///
/// The answer may be cut ([`Paged`](crate::op::Paged)). Acknowledge each page's statements
/// before asking for the next one ([`AcknowledgeStatements`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectronicStatements {
    account: AccountRef,
    format: DocumentFormat,
    selection: Selection,
    touchdown: Option<Touchdown>,
}

impl ElectronicStatements {
    /// The statements of `account` as PDF documents.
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
    /// use kontofux_fints::op::ElectronicStatements;
    ///
    /// let step = access.execute(&credentials, ElectronicStatements::pdf(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn pdf(account: impl Into<AccountRef>) -> Self {
        Self::new(account.into(), DocumentFormat::Pdf)
    }

    /// The statements of `account` as MT940.
    pub fn mt940(account: impl Into<AccountRef>) -> Self {
        Self::new(account.into(), DocumentFormat::Mt940)
    }

    /// The statements of `account` as camt.053 in one of `schemas` (the
    /// ones the application can read), chosen among those of the bank.
    pub fn camt(account: impl Into<AccountRef>, schemas: impl IntoIterator<Item = SepaDescriptor>) -> Self {
        Self::new(account.into(), DocumentFormat::Camt(schemas.into_iter().collect()))
    }

    fn new(account: AccountRef, format: DocumentFormat) -> Self {
        Self { account, format, selection: Selection::New, touchdown: None }
    }

    /// The statement with this number (of `year`, where the bank counts per
    /// year), fetched again: "Kontoauszugsnummer" [Messages C.2.1.1.3].
    #[must_use]
    pub fn number(mut self, number: u32, year: Option<u16>) -> Self {
        self.selection = Selection::Number { number, year };
        self
    }

    /// The statement with this document id, fetched again (HKEKA 6 only,
    /// never together with a number) [Messages C.2.1.1.3.6].
    #[must_use]
    pub fn document_id(mut self, id: &DocumentId) -> Self {
        self.selection = Selection::Document(id.clone());
        self
    }

    /// The account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The format asked for.
    pub fn format(&self) -> &DocumentFormat {
        &self.format
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for ElectronicStatements {}

impl Operation for ElectronicStatements {
    type Output = Vec<ElectronicStatement>;
    const KIND: OperationKind = OperationKind::ElectronicStatements;

    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        request::plan(self, cx)
    }

    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ElectronicStatement>, Error> {
        reply::statements(answer)
    }
}

paged_by_touchdown!(ElectronicStatements);

/// One electronic statement as the bank delivered it (`HIEKA`, `HIEKP`,
/// `HIECA`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectronicStatement {
    document: Payload,
    period: Option<(Date, Option<Date>)>,
    created: Option<Date>,
    number: Option<u32>,
    year: Option<u16>,
    document_id: Option<DocumentId>,
    iban: Option<Iban>,
    bic: Option<Bic>,
    names: Vec<String>,
    file_name: Option<String>,
    closing_info: Option<String>,
    terms: Option<String>,
    advertisement: Option<String>,
    receipt: Option<StatementReceipt>,
}

impl ElectronicStatement {
    /// The document: a PDF (decoded where the bank sent it base64
    /// encoded), an MT940 or a camt.053 document, opaque bytes.
    pub fn document(&self) -> &Payload {
        &self.document
    }

    /// The format of the document.
    pub fn format(&self) -> &PayloadFormat {
        self.document.format()
    }

    /// The period the statement covers ("Berichtszeitraum"): start and, if
    /// the bank states it, end. For HIEKP 1, which has no period, the
    /// bank's silence is `None`.
    pub fn period(&self) -> Option<(Date, Option<Date>)> {
        self.period
    }

    /// When the bank created the statement.
    pub fn created(&self) -> Option<Date> {
        self.created
    }

    /// The statement's number ("Kontoauszugsnummer").
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// The year the number counts in ("Kontoauszugsjahr").
    pub fn year(&self) -> Option<u16> {
        self.year
    }

    /// The bank's document id (HIEKA 6).
    pub fn document_id(&self) -> Option<&DocumentId> {
        self.document_id.as_ref()
    }

    /// The IBAN of the account, if the bank names it.
    pub fn iban(&self) -> Option<&Iban> {
        self.iban.as_ref()
    }

    /// The BIC of the account, if the bank names it.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    /// The names on the statement ("Auszugsname 1", "Auszugsname 2",
    /// "Namenszusatz"), those the bank sent, in that order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The bank's file name for the document ("Dateiname", HIEKP 2), as
    /// the bank sent it. It is the bank's text: it may contain path
    /// separators, `..` or characters a file system refuses. To save the
    /// document under it, use [`Self::safe_file_name`].
    pub fn file_name(&self) -> Option<&str> {
        self.file_name.as_deref()
    }

    /// The bank's file name reduced to one harmless path component: every
    /// character that is not an ASCII letter, digit, `-`, `_` or `.`
    /// becomes `_`, leading dots are removed, at most 255 characters.
    /// `None` if nothing usable is left.
    pub fn safe_file_name(&self) -> Option<String> {
        let name = self.file_name.as_deref()?;
        let safe: String = name
            .chars()
            .map(|character| match character {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => character,
                _ => '_',
            })
            .take(255)
            .collect();
        let safe = safe.trim_start_matches('.');
        (!safe.is_empty() && safe.chars().any(|character| character != '_')).then(|| safe.to_owned())
    }

    /// "Informationen zum Rechnungsabschluss".
    pub fn closing_info(&self) -> Option<&str> {
        self.closing_info.as_deref()
    }

    /// "Informationen zu Kundenbedingungen".
    pub fn terms(&self) -> Option<&str> {
        self.terms.as_deref()
    }

    /// "Werbetext".
    pub fn advertisement(&self) -> Option<&str> {
        self.advertisement.as_deref()
    }

    /// What acknowledges the statement, where the bank requires it
    /// ("Quittierung benötigt" in its parameters, or a "Quittungscode"
    /// with the statement): give it to [`AcknowledgeStatements`] in the
    /// next message of the same dialog. `None`: no acknowledgement needed.
    pub fn receipt(&self) -> Option<&StatementReceipt> {
        self.receipt.as_ref()
    }
}

/// What acknowledges the receipt of one statement (`HKQTG`): the bank's
/// "Quittungscode", if it sent one, and the answer it belongs to.
///
/// Valid only in the message right after that answer, in the same dialog
/// [Messages C.9.4]; anything else is refused before sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementReceipt {
    code: Option<Vec<u8>>,
    dialog: DialogId,
    message: u16,
}

impl StatementReceipt {
    /// The bank's "Quittungscode", returned as received.
    pub fn code(&self) -> Option<&[u8]> {
        self.code.as_deref()
    }

    /// The dialog of the answer that delivered the statement.
    pub fn dialog(&self) -> &DialogId {
        &self.dialog
    }

    /// The number of the bank message that delivered the statement.
    pub fn message_number(&self) -> u16 {
        self.message
    }
}
