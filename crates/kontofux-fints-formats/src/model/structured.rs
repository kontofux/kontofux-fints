//! The structured remittance information (camt `RmtInf/Strd`, DFÜ agreement
//! appendix 3, 7.1.7.6): what a payment settles, as fields.

use std::fmt;

use crate::types::{Amount, Date};

/// One block of structured remittance information (`Strd`): documents such
/// as invoices, their amounts, and the reference the creditor wants back.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct StructuredRemittance {
    pub(crate) reference: Option<String>,
    pub(crate) reference_type: Option<String>,
    pub(crate) documents: Vec<ReferredDocument>,
    pub(crate) amounts: Vec<DocumentAmount>,
    pub(crate) invoicer: Option<String>,
    pub(crate) invoicee: Option<String>,
    pub(crate) additional: Vec<String>,
}

impl StructuredRemittance {
    /// The creditor's reference (`CdtrRefInf/Ref`).
    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    /// The kind of that reference (`CdtrRefInf/Tp`): the ISO code (`SCOR`
    /// for a structured creditor reference) or the bank's own term.
    pub fn reference_type(&self) -> Option<&str> {
        self.reference_type.as_deref()
    }

    /// The documents the payment is about (`RfrdDocInf`).
    pub fn documents(&self) -> &[ReferredDocument] {
        &self.documents
    }

    /// The amounts of those documents (`RfrdDocAmt`).
    pub fn amounts(&self) -> &[DocumentAmount] {
        &self.amounts
    }

    /// The name of who issued the invoice, where that is not the creditor
    /// (`Invcr`).
    pub fn invoicer(&self) -> Option<&str> {
        self.invoicer.as_deref()
    }

    /// The name of who the invoice is addressed to, where that is not the
    /// debtor (`Invcee`).
    pub fn invoicee(&self) -> Option<&str> {
        self.invoicee.as_deref()
    }

    /// Further information in words (`AddtlRmtInf`).
    pub fn additional_information(&self) -> &[String] {
        &self.additional
    }
}

impl fmt::Debug for StructuredRemittance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StructuredRemittance")
            .field("has_reference", &self.reference.is_some())
            .field("documents", &self.documents.len())
            .field("amounts", &self.amounts)
            .finish_non_exhaustive()
    }
}

/// A document a payment refers to (`RfrdDocInf`).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ReferredDocument {
    pub(crate) kind: Option<String>,
    pub(crate) number: Option<String>,
    pub(crate) date: Option<Date>,
}

impl ReferredDocument {
    /// The kind of document (`Tp`): the ISO code (`CINV` commercial
    /// invoice, `CREN` credit note) or the sender's own term.
    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    /// The number of the document (`Nb`).
    pub fn number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    /// The date of the document (`RltdDt`).
    pub fn date(&self) -> Option<Date> {
        self.date
    }
}

impl fmt::Debug for ReferredDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReferredDocument").field("has_number", &self.number.is_some()).finish_non_exhaustive()
    }
}

/// What an amount of a [`StructuredRemittance`] is (camt `RfrdDocAmt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DocumentAmountKind {
    /// What the documents demand (`DuePyblAmt`).
    Due,
    /// A discount taken off (`DscntApldAmt`).
    Discount,
    /// A credit note taken off (`CdtNoteAmt`).
    CreditNote,
    /// The tax in it (`TaxAmt`).
    Tax,
    /// Another adjustment (`AdjstmntAmtAndRsn`).
    Adjustment,
    /// What is paid (`RmtdAmt`).
    Remitted,
}

/// One amount of the documents a payment refers to.
#[derive(Clone, PartialEq, Eq)]
pub struct DocumentAmount {
    pub(crate) kind: DocumentAmountKind,
    pub(crate) amount: Amount,
    pub(crate) credit: Option<bool>,
    pub(crate) reason: Option<String>,
}

impl DocumentAmount {
    /// What the amount is.
    pub fn kind(&self) -> DocumentAmountKind {
        self.kind
    }

    /// The amount. Positive.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// Of an adjustment, whether it is a credit; `None` where the format
    /// has or gives no indicator.
    pub fn is_credit(&self) -> Option<bool> {
        self.credit
    }

    /// The reason of an adjustment, or the kind of a discount or a tax, as
    /// the code or the words of the sender.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

impl fmt::Debug for DocumentAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentAmount").field("kind", &self.kind).field("amount", &self.amount).finish_non_exhaustive()
    }
}
