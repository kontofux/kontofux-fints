//! The values a pain.008 document is written from.

use super::address::PostalAddress;
use super::mandate::{CreditorId, Mandate};
use crate::pain::{Account, Created, LocalInstrument, Redacted, Remittance};
use crate::types::{Date, Decimal};

/// Where a collection stands in its mandate's series ([DK 2.2.2.5]
/// `PmtTpInf/SeqTp`: "Only FRST, RCUR, FNAL, OOFF is permissible"). The
/// banks' lead times may depend on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SequenceType {
    /// The first collection of a series, `FRST`.
    First,
    /// A further collection of a series, `RCUR`; "The first of a recurrent
    /// series of collections can also be identified by RCUR".
    #[default]
    Recurring,
    /// The last collection of a series, `FNAL`.
    Final,
    /// A single collection under a one-off mandate, `OOFF`.
    OneOff,
}

impl SequenceType {
    /// The code in the document: `FRST`, `RCUR`, `FNAL` or `OOFF`.
    pub fn code(self) -> &'static str {
        match self {
            Self::First => "FRST",
            Self::Recurring => "RCUR",
            Self::Final => "FNAL",
            Self::OneOff => "OOFF",
        }
    }
}

/// One direct debit of a document: whom to collect from, how much, under
/// which mandate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectDebit {
    debtor: Account,
    amount: Decimal,
    mandate: Mandate,
    remittance: Remittance,
    end_to_end_id: Option<String>,
    purpose_code: Option<String>,
    ultimate_debtor: Option<Redacted>,
    debtor_address: Option<PostalAddress>,
}

impl DirectDebit {
    /// A collection of `amount` euro from `debtor` under `mandate`. Without
    /// a BIC the debtor's bank is the constant
    /// [`NOT_PROVIDED`](crate::pain008::NOT_PROVIDED) ([DK 2.2.2.6]).
    pub fn new(debtor: Account, amount: Decimal, mandate: Mandate) -> Self {
        Self {
            debtor,
            amount,
            mandate,
            remittance: Remittance::None,
            end_to_end_id: None,
            purpose_code: None,
            ultimate_debtor: None,
            debtor_address: None,
        }
    }

    /// Sets what the creditor tells the debtor.
    #[must_use]
    pub fn with_remittance(mut self, remittance: Remittance) -> Self {
        self.remittance = remittance;
        self
    }

    /// Sets the end-to-end identification, which travels unchanged to the
    /// debtor. Without one the document says
    /// [`NOT_PROVIDED`](crate::pain008::NOT_PROVIDED).
    #[must_use]
    pub fn with_end_to_end_id(mut self, id: impl Into<String>) -> Self {
        self.end_to_end_id = Some(id.into());
        self
    }

    /// Sets the purpose code (four letters of the ISO 20022 external code
    /// list, for example `RINP`).
    #[must_use]
    pub fn with_purpose_code(mut self, code: impl Into<String>) -> Self {
        self.purpose_code = Some(code.into());
        self
    }

    /// Names the ultimate debtor (`UltmtDbtr`, at most 70 characters): the
    /// debtor named in the mandate where it is not the account holder
    /// ([DK 2.2.2.6]).
    #[must_use]
    pub fn with_ultimate_debtor(mut self, name: impl Into<String>) -> Self {
        self.ultimate_debtor = Some(Redacted(name.into()));
        self
    }

    /// Gives the debtor's postal address, which a debtor outside the EU/EEA
    /// must have ([DK 2.2.2.6] `Dbtr/PstlAdr`).
    #[must_use]
    pub fn with_debtor_address(mut self, address: PostalAddress) -> Self {
        self.debtor_address = Some(address);
        self
    }

    /// The debtor.
    pub fn debtor(&self) -> &Account {
        &self.debtor
    }

    /// The amount in euro.
    pub fn amount(&self) -> Decimal {
        self.amount
    }

    /// The mandate.
    pub fn mandate(&self) -> &Mandate {
        &self.mandate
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

    /// The ultimate debtor's name, if one was set.
    pub fn ultimate_debtor(&self) -> Option<&str> {
        self.ultimate_debtor.as_ref().map(|name| name.0.as_str())
    }

    /// The debtor's postal address, if one was given.
    pub fn debtor_address(&self) -> Option<&PostalAddress> {
        self.debtor_address.as_ref()
    }
}

/// Everything a pain.008 document says: one payment information block
/// (FinTS allows no more, [Messages C.10.2], [Messages C.10.3]), so all
/// debits of a document share the creditor, the scheme, the sequence type
/// and the collection date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Initiation {
    message_id: String,
    created: Created,
    creditor: Account,
    creditor_id: CreditorId,
    collection_date: Date,
    instrument: LocalInstrument,
    sequence: SequenceType,
    batch_booking: Option<bool>,
    category_purpose: Option<String>,
    ultimate_creditor: Option<Redacted>,
    debits: Vec<DirectDebit>,
}

impl Initiation {
    /// A document of `creditor` with the creditor identifier `creditor_id`,
    /// to be collected on `collection_date`, without debits yet: a SEPA
    /// core direct debit ([`LocalInstrument::Core`]) of a recurring series
    /// ([`SequenceType::Recurring`]) until said otherwise.
    ///
    /// `message_id` identifies the document to the bank (at most 35
    /// characters); it should be unique per submission.
    pub fn new(
        message_id: impl Into<String>,
        created: Created,
        creditor: Account,
        creditor_id: CreditorId,
        collection_date: Date,
    ) -> Self {
        Self {
            message_id: message_id.into(),
            created,
            creditor,
            creditor_id,
            collection_date,
            instrument: LocalInstrument::default(),
            sequence: SequenceType::default(),
            batch_booking: None,
            category_purpose: None,
            ultimate_creditor: None,
            debits: Vec::new(),
        }
    }

    /// Adds a debit.
    #[must_use]
    pub fn with_debit(mut self, debit: DirectDebit) -> Self {
        self.debits.push(debit);
        self
    }

    /// Sets the scheme of all debits.
    #[must_use]
    pub fn with_instrument(mut self, instrument: LocalInstrument) -> Self {
        self.instrument = instrument;
        self
    }

    /// Sets the sequence type of all debits.
    #[must_use]
    pub fn with_sequence(mut self, sequence: SequenceType) -> Self {
        self.sequence = sequence;
        self
    }

    /// Asks the bank to credit the debits as one sum (`true`) or one by one
    /// (`false`, only with an agreement with the bank, [DK 2.2.2.5]).
    #[must_use]
    pub fn with_batch_booking(mut self, batch: bool) -> Self {
        self.batch_booking = Some(batch);
        self
    }

    /// Sets the category purpose of all debits (four letters of the ISO
    /// 20022 external code list).
    #[must_use]
    pub fn with_category_purpose(mut self, code: impl Into<String>) -> Self {
        self.category_purpose = Some(code.into());
        self
    }

    /// Names the ultimate creditor (`PmtInf/UltmtCdtr`, at most 70
    /// characters), for all debits of the document.
    #[must_use]
    pub fn with_ultimate_creditor(mut self, name: impl Into<String>) -> Self {
        self.ultimate_creditor = Some(Redacted(name.into()));
        self
    }

    /// The message identification.
    pub fn message_id(&self) -> &str {
        &self.message_id
    }

    /// The creation time.
    pub fn created(&self) -> Created {
        self.created
    }

    /// The creditor.
    pub fn creditor(&self) -> &Account {
        &self.creditor
    }

    /// The creditor identifier.
    pub fn creditor_id(&self) -> &CreditorId {
        &self.creditor_id
    }

    /// The requested collection date (`ReqdColltnDt`).
    pub fn collection_date(&self) -> Date {
        self.collection_date
    }

    /// The scheme.
    pub fn instrument(&self) -> LocalInstrument {
        self.instrument
    }

    /// The sequence type.
    pub fn sequence(&self) -> SequenceType {
        self.sequence
    }

    /// The batch booking request, if one was made.
    pub fn batch_booking(&self) -> Option<bool> {
        self.batch_booking
    }

    /// The category purpose, if one was set.
    pub fn category_purpose(&self) -> Option<&str> {
        self.category_purpose.as_deref()
    }

    /// The ultimate creditor's name, if one was set.
    pub fn ultimate_creditor(&self) -> Option<&str> {
        self.ultimate_creditor.as_ref().map(|name| name.0.as_str())
    }

    /// The debits.
    pub fn debits(&self) -> &[DirectDebit] {
        &self.debits
    }
}
