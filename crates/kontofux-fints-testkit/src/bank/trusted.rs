//! The payees the mock bank's user trusts (`HKPWB`, `HKPWE`, `HKPWA`,
//! `HKPWL`) [Messages C.11.4].

use kontofux_fints::types::{Bic, Iban};

use super::scenario::Scenario;

/// An entry of the user's trusted payees (`HIPWB`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockTrustedPayee {
    pub(crate) id: String,
    pub(crate) entry_name: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) iban: Option<Iban>,
    pub(crate) bic: Option<Bic>,
}

impl MockTrustedPayee {
    /// The payee `name` with the account `iban`, held under `id`; the entry
    /// has the payee's name.
    pub fn new(id: &str, name: &str, iban: Iban) -> Self {
        Self {
            id: id.to_owned(),
            entry_name: Some(name.to_owned()),
            name: Some(name.to_owned()),
            iban: Some(iban),
            bic: None,
        }
    }

    /// The user's own name for the entry.
    #[must_use]
    pub fn called(mut self, entry_name: &str) -> Self {
        self.entry_name = Some(entry_name.to_owned());
        self
    }

    /// The bank lists the id alone, as version 1 of `HIPWB` allows.
    #[must_use]
    pub fn id_only(mut self) -> Self {
        (self.entry_name, self.name, self.iban) = (None, None, None);
        self
    }

    /// The bank's id of the entry.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The user's name for the entry, the payee's name and its IBAN.
    pub fn details(&self) -> (Option<&str>, Option<&str>, Option<&str>) {
        (self.entry_name.as_deref(), self.name.as_deref(), self.iban.as_ref().map(Iban::as_str))
    }
}

/// How the mock bank keeps the trusted payees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MockTrust {
    pub(crate) payees: Vec<MockTrustedPayee>,
    pub(crate) needs_account: bool,
    pub(crate) needs_data: bool,
    pub(crate) all_deletable: bool,
    /// Entry name, payee name, account.
    pub(crate) changeable: (bool, bool, bool),
}

impl Default for MockTrust {
    fn default() -> Self {
        let changeable = (true, true, true);
        Self { payees: Vec::new(), needs_account: false, needs_data: false, all_deletable: false, changeable }
    }
}

impl Scenario {
    /// The user trusts `payee` (default: nobody; 3010).
    #[must_use]
    pub fn trusted_payee(mut self, payee: MockTrustedPayee) -> Self {
        self.trust.payees.push(payee);
        self
    }

    /// Whether the orders on trusted payees must name one of the user's own
    /// accounts ("Eigene Kontoverbindung erforderlich"; default: no, and
    /// version 2 of them then refuses one).
    #[must_use]
    pub fn trusted_payees_need_account(mut self, needed: bool) -> Self {
        self.trust.needs_account = needed;
        self
    }

    /// Whether removing a trusted payee needs what the entry says ("Senden
    /// der Whitelist-Daten erforderlich"; default: no), and whether the
    /// bank would delete all entries at once ("Alle Einträge löschen
    /// erlaubt"; default: no).
    #[must_use]
    pub fn trusted_payee_removal(mut self, needs_data: bool, all_deletable: bool) -> Self {
        (self.trust.needs_data, self.trust.all_deletable) = (needs_data, all_deletable);
        self
    }

    /// What a change of a trusted payee may touch, in version 2 of `HIPWAS`:
    /// the entry's name, the payee's name, the account (default: all).
    #[must_use]
    pub fn trusted_payee_changes(mut self, entry_name: bool, name: bool, account: bool) -> Self {
        self.trust.changeable = (entry_name, name, account);
        self
    }
}
