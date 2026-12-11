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
    pub(crate) more: Option<Box<MoreParty>>,
}

/// What banks say about few parties.
#[derive(Clone, PartialEq, Eq, Default)]
pub(crate) struct MoreParty {
    pub address: Option<Address>,
    pub bank_name: Option<String>,
    pub bank_address: Option<Address>,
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

    /// The account number as the bank gives it besides or instead of an
    /// IBAN: MT940 field `:25:`, or `:86:` subfield `?31` of a domestic
    /// entry; camt `Othr/Id`. Also the text of an IBAN that is not valid,
    /// so that it is not lost (reported as
    /// [`DiagnosticKind::InvalidAccount`](crate::DiagnosticKind::InvalidAccount)).
    pub fn account_number(&self) -> Option<&str> {
        self.account_number.as_deref()
    }

    /// The national bank code that belongs to [`Party::account_number`]:
    /// MT940 `:25:` and `:86:` subfield `?30`; camt `ClrSysMmbId/MmbId`.
    /// Also the text of a `?30` that is neither a bank code nor a valid BIC.
    pub fn bank_code(&self) -> Option<&str> {
        self.bank_code.as_deref()
    }

    /// The ultimate debtor or creditor ("abweichender Auftraggeber" or
    /// "Empfänger"), where the payment names one.
    pub fn ultimate_name(&self) -> Option<&str> {
        self.ultimate_name.as_deref()
    }

    /// The postal address (camt `PstlAdr`).
    pub fn address(&self) -> Option<&Address> {
        self.more.as_ref()?.address.as_ref()
    }

    /// The name of the account's bank (camt `DbtrAgt` or `CdtrAgt`, of the
    /// statement's account `Svcr`: `FinInstnId/Nm`).
    pub fn bank_name(&self) -> Option<&str> {
        self.more.as_ref()?.bank_name.as_deref()
    }

    /// The postal address of the account's bank.
    pub fn bank_address(&self) -> Option<&Address> {
        self.more.as_ref()?.bank_address.as_ref()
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

/// A postal address (camt `PstlAdr`, DFÜ agreement appendix 3, 7.1.8.1):
/// structured, as lines, or both. Personal data: `Debug` shows the country
/// only.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Address {
    pub(crate) street: Option<String>,
    pub(crate) building_number: Option<String>,
    pub(crate) post_box: Option<String>,
    pub(crate) post_code: Option<String>,
    pub(crate) town: Option<String>,
    pub(crate) subdivision: Option<String>,
    pub(crate) country: Option<String>,
    pub(crate) lines: Vec<String>,
}

impl Address {
    /// The street (`StrtNm`).
    pub fn street(&self) -> Option<&str> {
        self.street.as_deref()
    }

    /// The building number (`BldgNb`).
    pub fn building_number(&self) -> Option<&str> {
        self.building_number.as_deref()
    }

    /// The post box (`PstBx`).
    pub fn post_box(&self) -> Option<&str> {
        self.post_box.as_deref()
    }

    /// The post code (`PstCd`).
    pub fn post_code(&self) -> Option<&str> {
        self.post_code.as_deref()
    }

    /// The town (`TwnNm`).
    pub fn town(&self) -> Option<&str> {
        self.town.as_deref()
    }

    /// The part of the country, such as a state (`CtrySubDvsn`).
    pub fn subdivision(&self) -> Option<&str> {
        self.subdivision.as_deref()
    }

    /// The country, as the two letters of ISO 3166 (`Ctry`).
    pub fn country(&self) -> Option<&str> {
        self.country.as_deref()
    }

    /// What the fields above do not hold, in the order of the format:
    /// department, building name, floor, room, parts of the town, and the
    /// lines of an unstructured address (`AdrLine`).
    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Address").field("country", &self.country).finish_non_exhaustive()
    }
}
