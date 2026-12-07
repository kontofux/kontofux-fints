//! The mandate of a direct debit and the creditor's identifier: what a
//! creditor needs to be allowed to collect ([DK 2.2.2] "Creditor
//! Identifier (CI)", "Mandate ID"; [DK 2.2.2.7], [DK 2.2.2.8]).

use std::fmt;

use crate::charset;
use crate::pain::Redacted;
use crate::types::{Date, Iban, InvalidReason, InvalidValue};

/// A SEPA creditor identifier ("Gläubiger-Identifikationsnummer", CI), for
/// example the Bundesbank's test identifier `DE98ZZZ09999999999`.
///
/// Checked when it is made ([DK 2.2.2] "Creditor Identifier (CI)"):
/// positions 1 and 2 an ISO country code, 3 and 4 check digits, 5 to 7 the
/// creditor business code (any letters or digits, `ZZZ` by default), from 8
/// on the national identifier, 8 to 35 characters in all, of the
/// characters the schema allows ([DK 2.3.1]); the check digits are those
/// of ISO 7064 MOD 97-10 over the national identifier (without characters
/// other than letters and digits), the country code and `00`, positions 5
/// to 7 disregarded.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct CreditorId(String);

impl CreditorId {
    /// The identifier `value`, as written (upper and lower case kept).
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] of the kind `"creditor identifier"` if the shape
    /// or the check digits are wrong.
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        if well_formed(value) && check_digits_match(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidValue::new("creditor identifier", InvalidReason::Checksum))
        }
    }

    /// The identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The shape of a creditor identifier: two letters, two digits, three
/// letters or digits (the business code, "any alphanumeric character",
/// [DK 2.2.2] "Creditor Identifier (CI)"), then 1 to 28 characters of the
/// basic set without the blank ([XSD pain.008.001.08_GBIC_5]
/// `GenericPersonIdentification1_SDD/Id`).
fn well_formed(value: &str) -> bool {
    let bytes = value.as_bytes();
    let national = |byte: &u8| byte.is_ascii() && *byte != b' ' && charset::is_sepa(char::from(*byte));
    (8..=35).contains(&bytes.len())
        && bytes.iter().take(2).all(u8::is_ascii_alphabetic)
        && bytes.iter().skip(2).take(2).all(u8::is_ascii_digit)
        && bytes.iter().skip(4).take(3).all(u8::is_ascii_alphanumeric)
        && bytes.iter().skip(7).all(national)
}

/// The check digits (positions 3 and 4) of a well-formed identifier, ISO
/// 7064 MOD 97-10 over the national identifier without its other
/// characters, the country code and `00`, the business code disregarded
/// ([DK 2.2.2]); letters count 10 to 35 whatever their case.
#[allow(clippy::arithmetic_side_effects, reason = "the remainder stays below 97, every term below 10 000")]
fn check_digits_match(value: &str) -> bool {
    let bytes = value.as_bytes();
    let national = bytes.iter().skip(7).filter(|byte| byte.is_ascii_alphanumeric());
    let checked = national.chain(bytes.iter().take(2)).chain(b"00".iter());
    let remainder = checked.fold(0_u32, |remainder, byte| match char::from(*byte).to_digit(36) {
        Some(value) if value < 10 => (remainder * 10 + value) % 97,
        Some(value) => (remainder * 100 + value) % 97,
        None => remainder,
    });
    let stated = bytes.get(2..4).and_then(|digits| std::str::from_utf8(digits).ok()?.parse::<u32>().ok());
    stated == Some(98 - remainder)
}

/// The identifier names a business, not a person: printed.
impl fmt::Debug for CreditorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("CreditorId").field(&self.0).finish()
    }
}

impl fmt::Display for CreditorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The mandate a direct debit is collected under ([DK 2.2.2.7]
/// `MndtRltdInf`): its identification, the day the debtor signed it, and
/// what changed since the last collection, if anything did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mandate {
    id: String,
    signed: Date,
    amendment: Option<Amendment>,
}

impl Mandate {
    /// The mandate `id` ("Mandatsreferenz", at most 35 characters of the
    /// basic set, [DK 2.3.1]), signed on `signed`.
    ///
    /// Mandate identifications compare without regard to case, and a blank
    /// is a character like any other ([DK 2.2.2] "Mandate ID").
    pub fn new(id: impl Into<String>, signed: Date) -> Self {
        Self { id: id.into(), signed, amendment: None }
    }

    /// Says that the mandate changed since the last collection
    /// (`AmdmntInd` `true` with `AmdmntInfDtls`, [DK 2.2.2.8]).
    #[must_use]
    pub fn with_amendment(mut self, amendment: Amendment) -> Self {
        self.amendment = Some(amendment);
        self
    }

    /// The mandate identification.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The day the debtor signed the mandate.
    pub fn signed(&self) -> Date {
        self.signed
    }

    /// What changed, if the mandate was amended.
    pub fn amendment(&self) -> Option<&Amendment> {
        self.amendment.as_ref()
    }
}

/// What changed in a mandate since the last collection ([DK 2.2.2.8]
/// "Amendment Information Details"): each original value that is no longer
/// valid. At least one must be given; the writer refuses an empty one
/// ([`WriteError::Missing`](crate::WriteError::Missing)).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Amendment {
    original_mandate_id: Option<String>,
    original_creditor_id: Option<CreditorId>,
    original_creditor_name: Option<Redacted>,
    original_debtor_account: Option<OriginalDebtorAccount>,
}

impl Amendment {
    /// An amendment that names nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The mandate identification changed; this was the old one
    /// (`OrgnlMndtId`).
    #[must_use]
    pub fn with_original_mandate_id(mut self, id: impl Into<String>) -> Self {
        self.original_mandate_id = Some(id.into());
        self
    }

    /// The creditor identifier changed; this was the old one
    /// (`OrgnlCdtrSchmeId/Id`).
    #[must_use]
    pub fn with_original_creditor_id(mut self, id: CreditorId) -> Self {
        self.original_creditor_id = Some(id);
        self
    }

    /// The creditor's name changed; this was the old one
    /// (`OrgnlCdtrSchmeId/Nm`, at most 70 characters). The new name is the
    /// creditor of the document.
    #[must_use]
    pub fn with_original_creditor_name(mut self, name: impl Into<String>) -> Self {
        self.original_creditor_name = Some(Redacted(name.into()));
        self
    }

    /// The debtor's account changed ([`OriginalDebtorAccount`]).
    #[must_use]
    pub fn with_original_debtor_account(mut self, account: OriginalDebtorAccount) -> Self {
        self.original_debtor_account = Some(account);
        self
    }

    /// The old mandate identification, if it changed.
    pub fn original_mandate_id(&self) -> Option<&str> {
        self.original_mandate_id.as_deref()
    }

    /// The old creditor identifier, if it changed.
    pub fn original_creditor_id(&self) -> Option<&CreditorId> {
        self.original_creditor_id.as_ref()
    }

    /// The old creditor name, if it changed.
    pub fn original_creditor_name(&self) -> Option<&str> {
        self.original_creditor_name.as_ref().map(|name| name.0.as_str())
    }

    /// How the debtor's account changed, if it did.
    pub fn original_debtor_account(&self) -> Option<&OriginalDebtorAccount> {
        self.original_debtor_account.as_ref()
    }
}

/// How the debtor's account changed under the same mandate ([DK 2.2.2.8]
/// `OrgnlDbtrAcct`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OriginalDebtorAccount {
    /// Another account at the same bank; this was the old IBAN ("only
    /// permitted in the case of an account change where the debtor agent
    /// does not change").
    SameBank(Iban),
    /// An account at another bank: the code `SMNDA` ("Same Mandate New
    /// Debtor Account").
    OtherBank,
}
