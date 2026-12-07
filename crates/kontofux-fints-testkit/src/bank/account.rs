//! The user's accounts at the mock bank and what the bank knows about them:
//! balances, transactions and standing orders.

use kontofux_fints::types::{Amount, Bic, Currency, Date, Iban, SepaDescriptor};

use super::transaction::Transaction;

/// One account of the user: an entry of the user parameter data (`HIUPD`)
/// and of the SEPA account list (`HISPA`) [Formals E.3, Messages C.10.1].
///
/// The two lists name an account by its national number, and the mock bank
/// lists the user parameter data in the *reverse* order of the SEPA list,
/// so that a client that pairs them by position instead of by account
/// number gets every holder and permission wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockAccount {
    pub(crate) iban: Iban,
    pub(crate) bic: Option<Bic>,
    pub(crate) holder: String,
    pub(crate) product_name: Option<String>,
    pub(crate) currency: Currency,
    pub(crate) forbidden: Vec<Transaction>,
    pub(crate) sepa: bool,
}

impl MockAccount {
    /// A euro account of `holder` that permits every transaction.
    pub fn new(iban: Iban, holder: &str) -> Self {
        Self {
            iban,
            bic: None,
            holder: holder.to_owned(),
            product_name: None,
            currency: Currency::EUR,
            forbidden: Vec::new(),
            sepa: true,
        }
    }

    /// The account is in the user parameter data only, not in the SEPA
    /// account list: a securities account, a loan, a non-SEPA account. It
    /// is not among the user's SEPA accounts.
    #[must_use]
    pub fn not_sepa(mut self) -> Self {
        self.sepa = false;
        self
    }

    /// The account's BIC.
    #[must_use]
    pub fn bic(mut self, bic: Bic) -> Self {
        self.bic = Some(bic);
        self
    }

    /// The bank's name for the account product ("Kontoproduktbezeichnung").
    #[must_use]
    pub fn product_name(mut self, name: &str) -> Self {
        self.product_name = Some(name.to_owned());
        self
    }

    /// The account currency.
    #[must_use]
    pub fn currency(mut self, currency: Currency) -> Self {
        self.currency = currency;
        self
    }

    /// The user parameter data do not permit `transaction` for this account
    /// ("Erlaubte Geschäftsvorfälle") [Formals E.3].
    #[must_use]
    pub fn forbid(mut self, transaction: Transaction) -> Self {
        self.forbidden.push(transaction);
        self
    }

    /// The account's IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }
}

/// The balances of an account (`HISAL`) [Messages C.2.1.2].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockBalance {
    pub(crate) account: Iban,
    pub(crate) booked: Amount,
    pub(crate) date: Date,
    pub(crate) pending: Option<Amount>,
    pub(crate) credit_line: Option<Amount>,
    pub(crate) available: Option<Amount>,
}

impl MockBalance {
    /// The booked balance of `account` on `date`.
    pub fn new(account: Iban, booked: Amount, date: Date) -> Self {
        Self { account, booked, date, pending: None, credit_line: None, available: None }
    }

    /// The balance including transactions not booked yet.
    #[must_use]
    pub fn pending(mut self, pending: Amount) -> Self {
        self.pending = Some(pending);
        self
    }

    /// The credit line.
    #[must_use]
    pub fn credit_line(mut self, credit_line: Amount) -> Self {
        self.credit_line = Some(credit_line);
        self
    }

    /// The amount available for disposal.
    #[must_use]
    pub fn available(mut self, available: Amount) -> Self {
        self.available = Some(available);
        self
    }
}

/// The format a statement is delivered in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StatementFormat {
    /// MT940 booked, MT942 pending (`HIKAZ`) [Messages C.2.1.1.1].
    Mt940,
    /// camt.052 under this schema (`HICAZ`) [Messages C.2.3.1.1.1].
    Camt(SepaDescriptor),
}

/// The transactions of an account, as the bank cuts them into pages: each
/// page but the last ends with a touchdown point (return code 3040)
/// [Formals B.6.3].
///
/// MT940 pages carry fragments of one document (`HIKAZ`); camt pages carry
/// one or more complete camt.052 documents each (`HICAZ`, "Gebuchte
/// camt-Umsätze" 1..n [Messages C.2.3.1.1.1]). The bank answers `HKCAZ`
/// only if the request names the statement's schema among its "Unterstützte
/// camt-messages"; otherwise it declines with 9210.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockStatement {
    pub(crate) account: Iban,
    pub(crate) format: StatementFormat,
    pub(crate) pages: Vec<Vec<Vec<u8>>>,
    pub(crate) pending: Option<Vec<u8>>,
}

impl MockStatement {
    /// Booked transactions of `account` in MT940, one fragment per page.
    /// The fragments are joined in order: a cut may fall anywhere.
    pub fn mt940(account: Iban, pages: Vec<Vec<u8>>) -> Self {
        let pages = pages.into_iter().map(|fragment| vec![fragment]).collect();
        Self { account, format: StatementFormat::Mt940, pages, pending: None }
    }

    /// Booked transactions of `account` in camt.052 under `schema`, one
    /// complete document per page.
    pub fn camt(account: Iban, schema: SepaDescriptor, pages: Vec<Vec<u8>>) -> Self {
        Self::camt_documents(account, schema, pages.into_iter().map(|document| vec![document]).collect())
    }

    /// Booked transactions of `account` in camt.052 under `schema`: each
    /// page carries the complete documents given for it, in order.
    pub fn camt_documents(account: Iban, schema: SepaDescriptor, pages: Vec<Vec<Vec<u8>>>) -> Self {
        Self { account, format: StatementFormat::Camt(schema), pages, pending: None }
    }

    /// Transactions not booked yet, delivered with the first page.
    #[must_use]
    pub fn pending(mut self, document: Vec<u8>) -> Self {
        self.pending = Some(document);
        self
    }

    /// The number of pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The booked documents as a client must end up with them: for MT940
    /// the one document the fragments join to, for camt every document in
    /// order.
    pub fn booked_documents(&self) -> Vec<Vec<u8>> {
        match self.format {
            StatementFormat::Mt940 => vec![self.pages.concat().concat()],
            StatementFormat::Camt(_) => self.pages.concat(),
        }
    }
}
