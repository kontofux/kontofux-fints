//! The values the pain writers share: accounts, remittance, the creation
//! time, the finished document, and names kept out of `Debug`.

use std::fmt;

use crate::iso20022::Schema;
use crate::types::{Bic, Date, Iban};

/// The end-to-end identification of a transfer that has none.
pub const NOT_PROVIDED: &str = crate::model::NOT_PROVIDED;

/// What the payer tells the payee.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Remittance {
    /// Free text ("Verwendungszweck"), at most 140 characters.
    Unstructured(String),
    /// A structured creditor reference, at most 35 characters, for example
    /// an ISO 11649 reference from an invoice (`RF18 5390 0754 7034`).
    CreditorReference(String),
    /// Nothing.
    None,
}

impl fmt::Debug for Remittance {
    /// The text names the payment: only its kind and length are printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unstructured(text) => write!(f, "Unstructured({} chars)", text.chars().count()),
            Self::CreditorReference(reference) => write!(f, "CreditorReference({} chars)", reference.chars().count()),
            Self::None => f.write_str("None"),
        }
    }
}

/// An account with its holder: the debtor of a document or the creditor of
/// a transfer.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    name: String,
    iban: Iban,
    bic: Option<Bic>,
}

impl Account {
    /// The account `iban` of `name`. The name is checked when the document
    /// is written.
    pub fn new(name: impl Into<String>, iban: Iban) -> Self {
        Self { name: name.into(), iban, bic: None }
    }

    /// Adds the BIC of the account's bank. Within the SEPA area it is
    /// optional; a bank may still ask for it.
    #[must_use]
    pub fn with_bic(mut self, bic: Bic) -> Self {
        self.bic = Some(bic);
        self
    }

    /// The holder's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }

    /// The BIC, if given.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account").field("iban", &self.iban).finish_non_exhaustive()
    }
}

/// When a document was created: the group header's `CreDtTm`, in local
/// time without a zone, as the scheme writes it. The writer has no clock;
/// the caller says what time it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Created {
    /// The day.
    pub date: Date,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
}

/// A finished document: the XML and the schema it follows.
///
/// Payment data: `Debug` prints schema and length only.
#[derive(Clone, PartialEq, Eq)]
pub struct Document {
    pub(crate) schema: Schema,
    pub(crate) xml: Vec<u8>,
    /// The group header's `CtrlSum`: the sum of the amounts, in cents.
    pub(crate) total_cents: i64,
    /// The group header's `NbOfTxs`: the number of transactions.
    pub(crate) transactions: usize,
    /// What the document initiates.
    pub(crate) kind: DocumentKind,
    /// A credit transfer document's requested execution date
    /// (`ReqdExctnDt`); `None`: as soon as possible, or a direct debit.
    pub(crate) execution_date: Option<Date>,
}

impl Document {
    /// The schema the document follows.
    pub fn schema(&self) -> Schema {
        self.schema
    }

    /// The document, UTF-8.
    pub fn xml(&self) -> &[u8] {
        &self.xml
    }

    /// The sum of the document's amounts in cents, as its `CtrlSum` states
    /// it (euros: every amount of a SEPA document is in EUR).
    pub fn control_sum_cents(&self) -> i64 {
        self.total_cents
    }

    /// The number of transactions, as its `NbOfTxs` states it.
    pub fn transactions(&self) -> usize {
        self.transactions
    }

    /// What the document initiates: credit transfers, or direct debits of
    /// one scheme.
    pub fn kind(&self) -> DocumentKind {
        self.kind
    }

    /// The requested execution date of a credit transfer document
    /// (`ReqdExctnDt`); `None` for one to be executed as soon as possible
    /// (written as `1999-01-01`) and for a direct debit document, whose
    /// collection date is another field.
    pub fn execution_date(&self) -> Option<Date> {
        self.execution_date
    }

    /// The document, without copying.
    pub fn into_xml(self) -> Vec<u8> {
        self.xml
    }
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document").field("schema", &self.schema.to_string()).field("len", &self.xml.len()).finish()
    }
}

/// The SEPA direct debit scheme of a document ([DK 2.2.2.5]
/// `PmtTpInf/LclInstrm/Cd`): "Only CORE … and B2B … is permissible", and
/// "It is not permissible to mix B2B and core SEPA direct debits in one
/// pain.008 message".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LocalInstrument {
    /// SEPA core direct debit ("SEPA-Basislastschrift"), `CORE`.
    #[default]
    Core,
    /// SEPA business-to-business direct debit ("SEPA-Firmenlastschrift"),
    /// `B2B`: the debtor must not be a consumer and must have confirmed the
    /// mandate to the debtor's bank.
    B2b,
}

impl LocalInstrument {
    /// The code in the document: `CORE` or `B2B`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Core => "CORE",
            Self::B2b => "B2B",
        }
    }
}

/// What a written document initiates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DocumentKind {
    /// Credit transfers (pain.001).
    CreditTransfer,
    /// Direct debits of one scheme (pain.008, `PmtTpInf/LclInstrm/Cd`).
    DirectDebit(LocalInstrument),
}

/// A name or text of a payment, kept out of `Debug` output: only its
/// length is printed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Redacted(pub String);

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} chars>", self.0.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_not_printed() {
        assert_eq!(format!("{:?}", Redacted("Erika Müller".to_owned())), "<12 chars>");
        let account = Account::new("Erika", Iban::parse("DE89370400440532013000").unwrap());
        assert!(!format!("{account:?}").contains("Erika"));
    }
}
