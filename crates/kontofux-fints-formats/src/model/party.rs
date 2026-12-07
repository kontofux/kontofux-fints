//! The account of a statement and the other side of a transaction.

use std::fmt;

use crate::types::{Bic, Iban};

/// The account a statement belongs to, or the other side of a transaction.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Party {
    pub(crate) name: Option<String>,
    pub(crate) iban: Option<Iban>,
    pub(crate) bic: Option<Bic>,
    pub(crate) account_number: Option<String>,
    pub(crate) bank_code: Option<String>,
    pub(crate) ultimate_name: Option<String>,
}

impl Party {
    /// The name, as the bank transmitted it.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The IBAN, if the account is identified by a valid one.
    pub fn iban(&self) -> Option<&Iban> {
        self.iban.as_ref()
    }

    /// The BIC of the account's bank.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    /// The account number where no IBAN is given: MT940 field `:25:`, or
    /// `:86:` subfield `?31` of a domestic entry.
    pub fn account_number(&self) -> Option<&str> {
        self.account_number.as_deref()
    }

    /// The national bank code that belongs to [`Party::account_number`].
    pub fn bank_code(&self) -> Option<&str> {
        self.bank_code.as_deref()
    }

    /// The ultimate debtor or creditor ("abweichender Auftraggeber" or
    /// "Empfänger"), where the payment names one.
    pub fn ultimate_name(&self) -> Option<&str> {
        self.ultimate_name.as_deref()
    }
}

impl fmt::Debug for Party {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Party")
            .field("has_name", &self.name.is_some())
            .field("iban", &self.iban)
            .field("has_account_number", &self.account_number.is_some())
            .finish_non_exhaustive()
    }
}
