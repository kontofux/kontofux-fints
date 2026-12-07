//! From the bank directory to a setup (feature `directory`).
//!
//! The protocol library is always given explicit values: a bank code for
//! the setup, an address for the transport. The directory (`kontofux-fints-banks`)
//! knows both for a bank the user names. This module is the one step
//! between them, with the checks an application should not forget.

use std::fmt;

use kontofux_fints::types::BankCode;
pub use kontofux_fints_banks::format::{SkipReason, Skipped};
pub use kontofux_fints_banks::{
    Bank, DataInfo, DataKind, Directory, InvalidEntry, Limits, LoadError, Loaded, ProtocolVersion, Service,
};

/// What an application needs to reach a bank with PIN/TAN.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Endpoint {
    /// The bank code, for [`Setup::builder`](crate::Setup::builder).
    pub bank: BankCode,
    /// The address of the bank's FinTS PIN/TAN access, for the transport.
    /// Always an `https` URL.
    pub url: String,
    /// The bank's name, to show the user which bank was found.
    pub name: String,
    /// Whether the directory's data is the synthetic sample: such an
    /// endpoint leads nowhere and must not be offered for real banking.
    pub sample: bool,
}

/// Why the directory gave no endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LookupError {
    /// The text is not a Bankleitzahl: eight digits.
    InvalidBankCode,
    /// The directory has no bank with this code. It may be out of date:
    /// let the user enter the address by hand.
    UnknownBank,
    /// The bank is known, but the directory names no PIN/TAN access for it.
    NoPinTanAccess,
    /// The directory holds the synthetic sample data, whose endpoints lead
    /// nowhere: load real data (`Directory::from_bytes`) for real banking,
    /// or use [`sample_endpoint`] in examples and tests.
    SampleData,
}

impl fmt::Display for LookupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidBankCode => "a bank code has eight digits",
            Self::UnknownBank => "the bank directory does not know this bank",
            Self::NoPinTanAccess => "the bank directory names no PIN/TAN access for this bank",
            Self::SampleData => "the bank directory holds sample data only",
        })
    }
}

impl std::error::Error for LookupError {}

/// Looks up the bank with the Bankleitzahl `bank_code` and returns what a
/// setup and a transport need.
///
/// The result is a suggestion: show the bank's name to the user before
/// using the address, and let the user correct it.
///
/// # Errors
///
/// [`LookupError::InvalidBankCode`] for a text that is no Bankleitzahl,
/// [`LookupError::UnknownBank`], [`LookupError::NoPinTanAccess`], and
/// [`LookupError::SampleData`] for the synthetic sample directory.
///
/// # Examples
///
/// ```
/// use kontofux_fints_banking::directory::{Directory, LookupError, endpoint, sample_endpoint};
///
/// let directory = Directory::embedded(); // the synthetic sample
/// assert_eq!(endpoint(&directory, "000 000 01"), Err(LookupError::SampleData));
/// let found = sample_endpoint(&directory, "000 000 01")?;
/// assert_eq!(found.url, "https://fints.beispielbank.invalid/pintan");
/// # Ok::<(), LookupError>(())
/// ```
pub fn endpoint(directory: &Directory, bank_code: &str) -> Result<Endpoint, LookupError> {
    real(directory)?;
    sample_endpoint(directory, bank_code)
}

/// Like [`endpoint`], also in the synthetic sample directory: for examples
/// and tests, never for real banking ([`Endpoint::sample`] says which).
///
/// # Errors
///
/// As [`endpoint`], without [`LookupError::SampleData`].
pub fn sample_endpoint(directory: &Directory, bank_code: &str) -> Result<Endpoint, LookupError> {
    // Banks print the Bankleitzahl in groups (`100 100 10`).
    let digits: String = bank_code.chars().filter(|character| *character != ' ').collect();
    let code = BankCode::germany(&digits).map_err(|_| LookupError::InvalidBankCode)?;
    let bank = directory.by_bank_code(&code).ok_or(LookupError::UnknownBank)?;
    endpoint_in(directory, bank)
}

/// Like [`endpoint`], for a bank the user picked from a search.
///
/// # Errors
///
/// [`LookupError::NoPinTanAccess`], [`LookupError::SampleData`].
pub fn endpoint_of(directory: &Directory, bank: &Bank) -> Result<Endpoint, LookupError> {
    real(directory)?;
    endpoint_in(directory, bank)
}

/// Refuses the synthetic sample data.
fn real(directory: &Directory) -> Result<(), LookupError> {
    match directory.info().kind() {
        DataKind::Sample => Err(LookupError::SampleData),
        _ => Ok(()),
    }
}

fn endpoint_in(directory: &Directory, bank: &Bank) -> Result<Endpoint, LookupError> {
    let url = bank.pin_tan_url().ok_or(LookupError::NoPinTanAccess)?;
    Ok(Endpoint {
        bank: bank.bank_code().clone(),
        url: url.to_owned(),
        name: bank.name().to_owned(),
        sample: directory.info().kind() == DataKind::Sample,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bank_code_leads_to_what_setup_and_transport_need() {
        let directory = Directory::embedded();
        assert_eq!(endpoint(&directory, "000 000 01"), Err(LookupError::SampleData), "never a sample for real");
        let endpoint = sample_endpoint(&directory, "000 000 01").unwrap();
        assert_eq!(endpoint.bank, BankCode::germany("00000001").unwrap());
        assert_eq!(endpoint.url, "https://fints.beispielbank.invalid/pintan");
        assert_eq!(endpoint.name, "Beispielbank Musterstadt");
        assert!(endpoint.sample, "the embedded data is a sample");

        let picked = directory.search("kreissparkasse", 1);
        assert_eq!(endpoint_in(&directory, picked[0]).unwrap().url, "https://hbci.sparkasse-nirgendwo.invalid/");
        assert_eq!(endpoint_of(&directory, picked[0]), Err(LookupError::SampleData));
    }

    #[test]
    fn what_the_directory_cannot_answer_is_said_plainly() {
        let directory = Directory::embedded();
        assert_eq!(sample_endpoint(&directory, "1234"), Err(LookupError::InvalidBankCode));
        assert_eq!(sample_endpoint(&directory, "00000003"), Err(LookupError::UnknownBank));
        assert_eq!(sample_endpoint(&directory, "00000099"), Err(LookupError::NoPinTanAccess));
    }
}
