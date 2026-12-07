//! Account references.

use std::fmt;

use super::{BankCode, Bic, Iban, InvalidValue, check_an};

/// An account as the protocol addresses it ("Kontoverbindung international",
/// format `kti`): by IBAN and BIC, by national account number and bank code,
/// or both.
///
/// Personal data: `Debug` is redacted.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct AccountRef {
    iban: Option<Iban>,
    bic: Option<Bic>,
    number: Option<String>,
    subaccount: Option<String>,
    bank: Option<BankCode>,
}

impl AccountRef {
    /// A SEPA account: IBAN and, where the bank requires it, BIC.
    pub fn sepa(iban: Iban, bic: Option<Bic>) -> Self {
        Self { iban: Some(iban), bic, number: None, subaccount: None, bank: None }
    }

    /// An account known by its national form only, as the user parameter
    /// data may describe one without an IBAN (Formals E.3).
    pub(crate) fn national(number: &str, subaccount: Option<&str>, bank: BankCode) -> Result<Self, InvalidValue> {
        Self { iban: None, bic: None, number: None, subaccount: None, bank: None }
            .with_national(number, subaccount, bank)
    }

    /// Adds the national form: account number (`id`, at most 30 characters),
    /// optional subaccount feature and bank code.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn with_national(
        mut self,
        number: &str,
        subaccount: Option<&str>,
        bank: BankCode,
    ) -> Result<Self, InvalidValue> {
        check_an("account number", number, 30)?;
        if let Some(subaccount) = subaccount {
            check_an("subaccount", subaccount, 30)?;
        }
        self.number = Some(number.to_owned());
        self.subaccount = subaccount.map(str::to_owned);
        self.bank = Some(bank);
        Ok(self)
    }

    /// The IBAN, if the account is addressed by one.
    pub fn iban(&self) -> Option<&Iban> {
        self.iban.as_ref()
    }

    /// The BIC, if known.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    /// The national account number, if known.
    pub fn number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    /// The subaccount feature ("Unterkontomerkmal"), if any.
    pub fn subaccount(&self) -> Option<&str> {
        self.subaccount.as_deref()
    }

    /// The bank that keeps the account, if given in national form.
    pub fn bank(&self) -> Option<&BankCode> {
        self.bank.as_ref()
    }
}

impl fmt::Debug for AccountRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountRef").field("iban", &self.iban).field("bank", &self.bank).finish_non_exhaustive()
    }
}
