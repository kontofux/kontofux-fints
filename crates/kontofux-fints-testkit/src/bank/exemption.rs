//! The exemption orders of the mock bank's user (`HKFRD`, `HKFRA`,
//! `HKFRN`, `HKFRL`) [Messages C.9.1].

use kontofux_fints::op::MaritalStatus;
use kontofux_fints::types::{Amount, Date, Iban};

use super::scenario::Scenario;

/// An exemption order the bank holds (`HIFRD`), or a certificate of the
/// tax office.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockExemptionOrder {
    pub(crate) id: String,
    pub(crate) valid_from: Date,
    pub(crate) valid_to: Option<Date>,
    /// `None` for a certificate.
    pub(crate) amount: Option<Amount>,
    pub(crate) used: Option<Amount>,
    pub(crate) marital_status: Option<MaritalStatus>,
    pub(crate) submitted: Option<Date>,
    pub(crate) institution: Option<u8>,
    pub(crate) accounts: Vec<Iban>,
    pub(crate) id_listed: bool,
}

impl MockExemptionOrder {
    /// The order over `amount` from `valid_from` until revoked, held under
    /// `id`, of a single person.
    pub fn new(id: &str, amount: Amount, valid_from: Date) -> Self {
        Self {
            id: id.to_owned(),
            valid_from,
            valid_to: None,
            amount: Some(amount),
            used: None,
            marital_status: Some(MaritalStatus::Single),
            submitted: None,
            institution: None,
            accounts: Vec::new(),
            id_listed: true,
        }
    }

    /// A certificate of the tax office ("NV-Bescheinigung"), listed with
    /// version 4 only.
    pub fn certificate(id: &str, valid_from: Date) -> Self {
        let order = Self::new(id, crate::fixtures::euros(0), valid_from);
        Self { amount: None, marital_status: None, ..order }
    }

    /// Its last day.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.valid_to = Some(date);
        self
    }

    /// What was used of the amount.
    #[must_use]
    pub fn used(mut self, amount: Amount) -> Self {
        self.used = Some(amount);
        self
    }

    /// The marital status it was given for (default: single); `None`: the
    /// bank holds it without one and lists none.
    #[must_use]
    pub fn marital_status(mut self, status: Option<MaritalStatus>) -> Self {
        self.marital_status = status;
        self
    }

    /// The date it was submitted on.
    #[must_use]
    pub fn submitted(mut self, date: Date) -> Self {
        self.submitted = Some(date);
        self
    }

    /// The institution it is held at, by its number of
    /// [`Scenario::exemption_institutions`].
    #[must_use]
    pub fn at_institution(mut self, id: u8) -> Self {
        self.institution = Some(id);
        self
    }

    /// The accounts the answer names: in version 2 those the order applies
    /// to, in versions 3 and 4 those it does not.
    #[must_use]
    pub fn naming(mut self, accounts: Vec<Iban>) -> Self {
        self.accounts = accounts;
        self
    }

    /// The bank lists it without its id ("Auftragsidentifikation" is
    /// optional).
    #[must_use]
    pub fn without_listed_id(mut self) -> Self {
        self.id_listed = false;
        self
    }
}

impl Scenario {
    /// The bank holds `order` (default: none; 3010).
    #[must_use]
    pub fn exemption_order(mut self, order: MockExemptionOrder) -> Self {
        self.exemptions.push(order);
        self
    }

    /// The bank answers for these institutions ("Institutsmerkmale"), and
    /// for all of them only if asked to ("Alle Institute erlaubt"); without
    /// that it lists the orders of the first one alone (default: one
    /// institution, not named).
    #[must_use]
    pub fn exemption_institutions(mut self, institutions: &[(u8, &str)]) -> Self {
        self.institutions = institutions.iter().map(|(id, name)| (*id, (*name).to_owned())).collect();
        self
    }
}
