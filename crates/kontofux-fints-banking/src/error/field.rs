//! A field of an order that is not what it must be: named in banking terms
//! (whose name, which IBAN) and, in a batch, with the transaction it
//! belongs to.

use std::fmt;

use kontofux_fints_formats::InvalidValue;

/// A field of an order, by what it means to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Field {
    /// The name of the ordering party: the user, the account holder.
    OrderingName,
    /// The IBAN of the user's account the order is for.
    AccountIban,
    /// The name of the payee of a transfer, or of a trusted payee.
    PayeeName,
    /// The IBAN of the payee of a transfer.
    PayeeIban,
    /// The BIC of the payee's bank.
    PayeeBic,
    /// The entry of the trusted payees an order changes or removes.
    TrustedPayee,
    /// The user's own name for an entry of the trusted payees.
    EntryName,
    /// The name of the creditor of a direct debit: the user, or for a debit
    /// that is returned the one who collected it.
    CreditorName,
    /// The IBAN of the creditor of a direct debit that is returned.
    CreditorIban,
    /// The BIC of that creditor's bank.
    CreditorBic,
    /// The bank's id of a direct debit that is returned.
    DebitId,
    /// The creditor identifier ("Gläubiger-Identifikationsnummer").
    CreditorId,
    /// The name of the debtor of a direct debit.
    DebtorName,
    /// The IBAN of the debtor of a direct debit.
    DebtorIban,
    /// The BIC of the debtor's bank.
    DebtorBic,
    /// The mandate reference of a direct debit.
    MandateId,
    /// The purpose ("Verwendungszweck").
    Purpose,
    /// The end-to-end identification.
    EndToEndId,
    /// The amount.
    Amount,
    /// The exemption order an order changes or deletes.
    ExemptionOrder,
    /// The last day of an exemption order.
    ValidTo,
    /// The marital status an exemption order is given for.
    MaritalStatus,
    /// The partner's agreement to a joint exemption order.
    PartnerConsent,
    /// The transactions of a batch.
    Transactions,
}

impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::OrderingName => "the ordering party's name",
            Self::AccountIban => "the account's IBAN",
            Self::PayeeName => "the payee's name",
            Self::PayeeIban => "the payee's IBAN",
            Self::PayeeBic => "the payee's BIC",
            Self::TrustedPayee => "the entry of the trusted payees",
            Self::EntryName => "the name of the trusted payee's entry",
            Self::CreditorName => "the creditor's name",
            Self::CreditorIban => "the creditor's IBAN",
            Self::CreditorBic => "the creditor's BIC",
            Self::DebitId => "the bank's id of the direct debit",
            Self::CreditorId => "the creditor identifier",
            Self::DebtorName => "the debtor's name",
            Self::DebtorIban => "the debtor's IBAN",
            Self::DebtorBic => "the debtor's BIC",
            Self::MandateId => "the mandate reference",
            Self::Purpose => "the purpose",
            Self::EndToEndId => "the end-to-end identification",
            Self::Amount => "the amount",
            Self::ExemptionOrder => "the exemption order",
            Self::ValidTo => "the last day",
            Self::MaritalStatus => "the marital status",
            Self::PartnerConsent => "the partner's agreement",
            Self::Transactions => "the transactions",
        }
    }
}

/// What is wrong with a [`Field`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FieldProblem {
    /// A character the field may not hold (names: outside the DK character
    /// set; a purpose: without a replacement in the basic SEPA set), at its
    /// position in characters from zero.
    Character {
        /// The character.
        character: char,
        /// Its position, counted in characters from zero.
        position: usize,
    },
    /// Longer than the format allows, as it will be sent.
    TooLong {
        /// The most characters the field may have.
        max: usize,
    },
    /// Empty, where a value is required.
    Missing,
    /// Not a valid value (an IBAN with wrong check digits, a BIC of the
    /// wrong length, a creditor identifier that does not hold).
    Invalid(InvalidValue),
    /// The same value as another transaction of the batch, where each must
    /// have its own.
    Duplicate,
    /// More transactions than the bank accepts in one batch.
    TooMany {
        /// The most the bank accepts.
        max: u32,
    },
    /// An amount in another currency than the euro: SEPA payments are in
    /// euro.
    NotEuro,
    /// The bank does not list the account, or not with this BIC, among those
    /// a transfer of this kind may go to
    /// ([`recipient_accounts`](crate::blocking::Bank::recipient_accounts));
    /// or the last list read in the dialog does not have the entry an order
    /// changes or removes as the order shows it, or an order on it was sent
    /// since: read the list again.
    NotListed,
    /// The account or entry is not among those of [`FieldProblem::NotListed`] that
    /// could be read, but the bank's list had entries that could not: it
    /// may be one of them.
    ListIncomplete,
    /// Not allowed here (an ordering name of its own for one transfer of a
    /// batch: the batch has one; the user's own account as payee;
    /// a last day before the first; an exemption order over a negative
    /// amount or a fraction of a cent).
    NotAllowed,
}

/// A field of an order that is not what it must be. Nothing was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    field: Field,
    transaction: Option<usize>,
    problem: FieldProblem,
}

impl FieldError {
    pub(crate) fn new(field: Field, problem: FieldProblem) -> Self {
        Self { field, transaction: None, problem }
    }

    /// The same error for the transaction at `index` of a batch.
    pub(crate) fn in_transaction(mut self, index: usize) -> Self {
        self.transaction = Some(index);
        self
    }

    /// The field.
    pub fn field(&self) -> Field {
        self.field
    }

    /// In a batch: the position of the transaction, from zero.
    pub fn transaction(&self) -> Option<usize> {
        self.transaction
    }

    /// What is wrong.
    pub fn problem(&self) -> &FieldProblem {
        &self.problem
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.field.name())?;
        if let Some(index) = self.transaction {
            write!(f, " of transaction {}", index.saturating_add(1))?;
        }
        match &self.problem {
            FieldProblem::Character { character, position } => {
                write!(f, ": character {character:?} at position {position} is not allowed")
            }
            FieldProblem::TooLong { max } => write!(f, " is longer than {max} characters"),
            FieldProblem::Missing => f.write_str(" is missing"),
            FieldProblem::Invalid(invalid) => write!(f, ": {invalid}"),
            FieldProblem::Duplicate => f.write_str(" repeats another transaction's"),
            FieldProblem::TooMany { max } => write!(f, ": the bank accepts at most {max}"),
            FieldProblem::NotEuro => f.write_str(" is not in euro"),
            FieldProblem::NotListed => f.write_str(" is not among those the bank listed"),
            FieldProblem::ListIncomplete => f.write_str(" cannot be confirmed: the bank's list was read incompletely"),
            FieldProblem::NotAllowed => f.write_str(" is not allowed here"),
        }
    }
}

impl std::error::Error for FieldError {}
