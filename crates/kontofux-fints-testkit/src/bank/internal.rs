//! The accounts the mock bank accepts as recipients of a transfer to an
//! account it keeps for the customer ("SEPA-Übertrag") [Messages
//! C.10.2.8.2].

use kontofux_fints::types::{Bic, Iban};

use super::scenario::Scenario;
use super::transaction::Transaction;

/// An account the bank keeps as recipient for transfers from one of the
/// user's accounts (`HICUB`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockRecipientAccount {
    pub(crate) from: Iban,
    pub(crate) iban: Iban,
    pub(crate) bic: Option<Bic>,
    pub(crate) name: Option<String>,
    pub(crate) name_2: Option<String>,
    pub(crate) product_name: Option<String>,
}

impl MockRecipientAccount {
    /// Transfers from the user's account `from` may go to `iban`, held by
    /// `name`, at the mock bank itself.
    pub fn new(from: Iban, iban: Iban, name: &str) -> Self {
        Self { from, iban, bic: None, name: Some(name.to_owned()), name_2: None, product_name: None }
    }

    /// The BIC of the account's bank (default: the mock bank's).
    #[must_use]
    pub fn bic(mut self, bic: Bic) -> Self {
        self.bic = Some(bic);
        self
    }

    /// The bank gives no name, as it may for an account at another bank.
    #[must_use]
    pub fn unnamed(mut self) -> Self {
        self.name = None;
        self
    }

    /// "Name 2 Empfänger" (default: none).
    #[must_use]
    pub fn second_name(mut self, name: &str) -> Self {
        self.name_2 = Some(name.to_owned());
        self
    }

    /// "Kontoproduktbezeichnung" (default: none).
    #[must_use]
    pub fn product_name(mut self, name: &str) -> Self {
        self.product_name = Some(name.to_owned());
        self
    }
}

impl Scenario {
    /// The bank keeps `recipient` and lists it with `HKCUB` (default: none;
    /// 3010). It declines a transfer (`HKCUM`) to any other account with
    /// 9210, and one with an execution date with 9150 [Messages
    /// C.10.2.8.2.2].
    #[must_use]
    pub fn recipient_account(mut self, recipient: MockRecipientAccount) -> Self {
        self.recipients.push(recipient);
        self
    }

    /// Whether the bank lists internal transfers (`HKCUM`) in `HIVPPS` as
    /// orders that need a Verification of Payee, besides its other credit
    /// transfers (default: no). Takes effect with [`Scenario::payee_check`].
    #[must_use]
    pub fn internal_payee_check(mut self, checked: bool) -> Self {
        self.internal_payee_checked = checked;
        self
    }

    /// The bank lists at most `entries` entries of `transaction` per answer
    /// and continues with a touchdown point (default: all at once) [Formals
    /// B.6.3]. For the scheduled transfers (`HKCSB`), the recipient accounts
    /// (`HKCUB`), the returnable debits (`HKDSB`), the trusted payees
    /// (`HKPWB`) and the exemption orders (`HKFRD`).
    #[must_use]
    pub fn entries_per_page(mut self, transaction: Transaction, entries: usize) -> Self {
        self.per_page.retain(|(listed, _)| *listed != transaction);
        self.per_page.push((transaction, entries));
        self
    }

    /// How many entries of `transaction` one answer lists at most.
    pub(crate) fn page_size(&self, transaction: Transaction) -> Option<usize> {
        self.per_page.iter().find(|(listed, _)| *listed == transaction).map(|(_, entries)| *entries)
    }
}
