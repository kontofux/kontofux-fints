//! The values a pain.001 document is written from.

use crate::pain::{Account, Created, Redacted, Remittance};
use crate::types::{Date, Decimal};

/// One transfer of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditTransfer {
    creditor: Account,
    amount: Decimal,
    remittance: Remittance,
    end_to_end_id: Option<String>,
    purpose_code: Option<String>,
    ultimate_creditor: Option<Redacted>,
}

impl CreditTransfer {
    /// A transfer of `amount` euro to `creditor`.
    pub fn new(creditor: Account, amount: Decimal) -> Self {
        Self {
            creditor,
            amount,
            remittance: Remittance::None,
            end_to_end_id: None,
            purpose_code: None,
            ultimate_creditor: None,
        }
    }

    /// Sets what the payer tells the payee.
    #[must_use]
    pub fn with_remittance(mut self, remittance: Remittance) -> Self {
        self.remittance = remittance;
        self
    }

    /// Sets the end-to-end identification, which travels unchanged to the
    /// payee and comes back in the payer's statement. Without one the
    /// document says [`NOT_PROVIDED`](crate::pain001::NOT_PROVIDED).
    #[must_use]
    pub fn with_end_to_end_id(mut self, id: impl Into<String>) -> Self {
        self.end_to_end_id = Some(id.into());
        self
    }

    /// Sets the purpose code (four letters of the ISO 20022 external code
    /// list, for example `SALA`).
    #[must_use]
    pub fn with_purpose_code(mut self, code: impl Into<String>) -> Self {
        self.purpose_code = Some(code.into());
        self
    }

    /// Names the ultimate creditor ("abweichender Empfänger", `UltmtCdtr`):
    /// the party the payment is meant for where it is not the account
    /// holder, at most 70 characters. Checked like the creditor's name when
    /// the document is written.
    #[must_use]
    pub fn with_ultimate_creditor(mut self, name: impl Into<String>) -> Self {
        self.ultimate_creditor = Some(Redacted(name.into()));
        self
    }

    /// The ultimate creditor's name, if one was set.
    pub fn ultimate_creditor(&self) -> Option<&str> {
        self.ultimate_creditor.as_ref().map(|name| name.0.as_str())
    }

    /// The creditor.
    pub fn creditor(&self) -> &Account {
        &self.creditor
    }

    /// The amount in euro.
    pub fn amount(&self) -> Decimal {
        self.amount
    }

    /// The remittance information.
    pub fn remittance(&self) -> &Remittance {
        &self.remittance
    }

    /// The end-to-end identification, if one was set.
    pub fn end_to_end_id(&self) -> Option<&str> {
        self.end_to_end_id.as_deref()
    }

    /// The purpose code, if one was set.
    pub fn purpose_code(&self) -> Option<&str> {
        self.purpose_code.as_deref()
    }
}

/// Everything a pain.001 document says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Initiation {
    message_id: String,
    created: Created,
    debtor: Account,
    execution_date: Option<Date>,
    batch_booking: Option<bool>,
    instant: bool,
    category_purpose: Option<String>,
    ultimate_debtor: Option<Redacted>,
    transfers: Vec<CreditTransfer>,
}

impl Initiation {
    /// A document from `debtor`, without transfers yet.
    ///
    /// `message_id` identifies the document to the bank (at most 35
    /// characters). It should be unique per submission: banks use it to
    /// detect a document that is submitted twice.
    pub fn new(message_id: impl Into<String>, created: Created, debtor: Account) -> Self {
        Self {
            message_id: message_id.into(),
            created,
            debtor,
            execution_date: None,
            batch_booking: None,
            instant: false,
            category_purpose: None,
            ultimate_debtor: None,
            transfers: Vec::new(),
        }
    }

    /// Adds a transfer.
    #[must_use]
    pub fn with_transfer(mut self, transfer: CreditTransfer) -> Self {
        self.transfers.push(transfer);
        self
    }

    /// Asks for execution on `date` instead of as soon as possible. A
    /// scheduled transfer needs the matching business transaction of the
    /// bank as well.
    #[must_use]
    pub fn with_execution_date(mut self, date: Date) -> Self {
        self.execution_date = Some(date);
        self
    }

    /// Asks the bank to book several transfers as one sum (`true`) or one
    /// by one (`false`). Without it the bank's agreement with the customer
    /// decides.
    #[must_use]
    pub fn with_batch_booking(mut self, batch: bool) -> Self {
        self.batch_booking = Some(batch);
        self
    }

    /// Makes the transfers instant (SEPA Instant Credit Transfer): the
    /// document carries the local instrument `INST`. Submit it with the
    /// bank's business transaction for instant payments.
    #[must_use]
    pub fn with_instant(mut self) -> Self {
        self.instant = true;
        self
    }

    /// Whether the transfers are instant.
    pub fn is_instant(&self) -> bool {
        self.instant
    }

    /// Sets the category purpose of all transfers of the document (four
    /// letters of the ISO 20022 external code list, `CtgyPurp`), for
    /// example `SALA` for a batch of salaries. Unlike the purpose code of a
    /// single transfer it instructs the banks, which may book or show such
    /// a batch differently.
    #[must_use]
    pub fn with_category_purpose(mut self, code: impl Into<String>) -> Self {
        self.category_purpose = Some(code.into());
        self
    }

    /// Names the ultimate debtor ("abweichender Auftraggeber", `UltmtDbtr`
    /// of the payment information): the party on whose behalf the debtor
    /// pays, for every transfer of the document, at most 70 characters.
    /// Checked like the debtor's name when the document is written.
    #[must_use]
    pub fn with_ultimate_debtor(mut self, name: impl Into<String>) -> Self {
        self.ultimate_debtor = Some(Redacted(name.into()));
        self
    }

    /// The ultimate debtor's name, if one was set.
    pub fn ultimate_debtor(&self) -> Option<&str> {
        self.ultimate_debtor.as_ref().map(|name| name.0.as_str())
    }

    /// The category purpose, if one was set.
    pub fn category_purpose(&self) -> Option<&str> {
        self.category_purpose.as_deref()
    }

    /// The message identification.
    pub fn message_id(&self) -> &str {
        &self.message_id
    }

    /// The creation time.
    pub fn created(&self) -> Created {
        self.created
    }

    /// The debtor.
    pub fn debtor(&self) -> &Account {
        &self.debtor
    }

    /// The requested execution date, if one was set.
    pub fn execution_date(&self) -> Option<Date> {
        self.execution_date
    }

    /// The batch booking request, if one was made.
    pub fn batch_booking(&self) -> Option<bool> {
        self.batch_booking
    }

    /// The transfers.
    pub fn transfers(&self) -> &[CreditTransfer] {
        &self.transfers
    }
}
