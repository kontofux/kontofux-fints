//! The layout of the FinTS institute list and the meaning of its columns.
//!
//! The tool knows exactly one layout. A list whose header differs in any
//! column (renamed, moved, added, removed) is refused rather than read by
//! position, because a shifted column would put one bank's address under
//! another bank's code.

use kontofux_fints_banks::{BankCode, Bic, Date, ProtocolVersion, Service};

use crate::ImportError;

/// The header of the list, column by column, with runs of white space
/// written as one blank (the list has `HBCI- Zugang` followed by several
/// blanks and `IP-Adresse`).
pub const HEADER: [&str; 27] = [
    "Nr.",
    "BLZ",
    "BIC",
    "Institut",
    "Ort",
    "RZ",
    "Organisation",
    "HBCI-Zugang DNS",
    "HBCI- Zugang IP-Adresse",
    "HBCI-Version",
    "DDV",
    "RDH-1",
    "RDH-2",
    "RDH-3",
    "RDH-4",
    "RDH-5",
    "RDH-6",
    "RDH-7",
    "RDH-8",
    "RDH-9",
    "RDH-10",
    "RAH-7",
    "RAH-9",
    "RAH-10",
    "PIN/TAN-Zugang URL",
    "Version",
    "Datum letzte Änderung",
];

const NUMBER: usize = 0;
const BANK_CODE: usize = 1;
const BIC: usize = 2;
const NAME: usize = 3;
const TOWN: usize = 4;
const HBCI_VERSION: usize = 9;
const CHIP_CARD: usize = 10;
/// RDH-1 to RDH-10 and RAH-7, RAH-9, RAH-10: the key-based profiles.
const KEY_FILE: std::ops::RangeInclusive<usize> = 11..=23;
const PIN_TAN_URL: usize = 24;
const PIN_TAN_VERSION: usize = 25;
const CHANGED: usize = 26;

/// Text as the list writes it, with line breaks inside a cell and runs of
/// blanks made one blank.
pub fn normalise(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Checks the header record.
///
/// # Errors
///
/// [`ImportError::Header`] naming the first column that differs.
pub fn check_header(line: usize, fields: &[String]) -> Result<(), ImportError> {
    let found: Vec<String> = fields.iter().map(|field| normalise(field)).collect();
    let length = found.len().max(HEADER.len());
    for column in 0..length {
        let (expected, actual) = (HEADER.get(column).copied(), found.get(column).map(String::as_str));
        if expected != actual {
            return Err(ImportError::Header {
                line,
                column: column.saturating_add(1),
                expected: expected.map(str::to_owned),
                found: actual.map(str::to_owned),
            });
        }
    }
    Ok(())
}

/// One row of the list that describes a bank.
#[derive(Debug, Clone)]
pub struct Row {
    /// The line of the file the row starts on.
    pub line: usize,
    /// The bank code.
    pub bank_code: BankCode,
    /// The BIC as written, normalised; may be empty or no valid BIC.
    pub bic: String,
    /// The name, normalised.
    pub name: String,
    /// The town, normalised.
    pub town: String,
    /// The PIN/TAN address as written, without surrounding blanks, if any.
    pub address: Option<String>,
    /// The versions of the classic HBCI access and of the PIN/TAN access.
    pub versions: Vec<ProtocolVersion>,
    /// Chip card and key file, as the security profile columns say.
    pub services: Vec<Service>,
    /// The day the row was last changed, if the list says.
    pub changed: Option<Date>,
}

impl Row {
    /// The BIC, if the list gives a valid one.
    pub fn valid_bic(&self) -> Option<Bic> {
        Bic::parse(&self.bic).ok()
    }
}

/// What one record of the list is.
pub enum Parsed {
    /// A bank.
    Bank(Box<Row>),
    /// A row without any value besides perhaps its number: the list has a
    /// block of these after its last bank.
    Empty,
}

/// Reads one record after the header.
///
/// # Errors
///
/// [`ImportError::FieldCount`] for a record with another number of fields
/// than the header, [`ImportError::Value`] naming the column of a value
/// the tool does not understand.
pub fn parse(line: usize, fields: &[String]) -> Result<Parsed, ImportError> {
    let content = |index: usize| fields.get(index).map_or("", |field| field.trim());
    let empty = fields.iter().enumerate().all(|(index, field)| index == NUMBER || field.trim().is_empty());
    if empty && fields.len() <= HEADER.len() {
        return Ok(Parsed::Empty);
    }
    if fields.len() != HEADER.len() {
        return Err(ImportError::FieldCount { line, expected: HEADER.len(), found: fields.len() });
    }
    let invalid = |column: usize| ImportError::Value {
        line,
        column: HEADER.get(column).copied().unwrap_or_default(),
        value: content(column).to_owned(),
    };
    let bank_code = BankCode::germany(content(BANK_CODE)).map_err(|_| invalid(BANK_CODE))?;
    let name = normalise(content(NAME));
    if name.is_empty() {
        return Err(invalid(NAME));
    }
    let mut versions = Vec::new();
    versions.extend(dotted_version(content(HBCI_VERSION)).map_err(|()| invalid(HBCI_VERSION))?);
    versions.extend(pin_tan_version(content(PIN_TAN_VERSION)).map_err(|()| invalid(PIN_TAN_VERSION))?);
    let mut services = Vec::new();
    if flag(content(CHIP_CARD)).map_err(|()| invalid(CHIP_CARD))? {
        services.push(Service::ChipCard);
    }
    for column in KEY_FILE {
        if flag(content(column)).map_err(|()| invalid(column))? && !services.contains(&Service::KeyFile) {
            services.push(Service::KeyFile);
        }
    }
    let address = Some(content(PIN_TAN_URL).to_owned()).filter(|address| !address.is_empty());
    Ok(Parsed::Bank(Box::new(Row {
        line,
        bank_code,
        bic: normalise(content(BIC)),
        name,
        town: normalise(content(TOWN)),
        address,
        versions,
        services,
        changed: date(content(CHANGED)).map_err(|()| invalid(CHANGED))?,
    })))
}

/// A security profile column: `ja` or empty.
fn flag(value: &str) -> Result<bool, ()> {
    match value {
        "" => Ok(false),
        _ if value.eq_ignore_ascii_case("ja") => Ok(true),
        _ => Err(()),
    }
}

/// A version as `3.0` or `2.2.1`: major, minor and an optional patch
/// digit, as the number `ProtocolVersion` takes (`300`, `221`).
fn dotted_version(value: &str) -> Result<Option<ProtocolVersion>, ()> {
    if value.is_empty() {
        return Ok(None);
    }
    let digits: Vec<u16> = value
        .split('.')
        .map(|part| match part.as_bytes() {
            [digit] if digit.is_ascii_digit() => Ok(u16::from(digit - b'0')),
            _ => Err(()),
        })
        .collect::<Result<_, _>>()?;
    let number = match digits.as_slice() {
        [major, minor] => major * 100 + minor * 10,
        [major, minor, patch] => major * 100 + minor * 10 + patch,
        _ => return Err(()),
    };
    ProtocolVersion::new(number).map(Some).map_err(|_| ())
}

/// The version of the PIN/TAN access: `FinTS V3.0`.
fn pin_tan_version(value: &str) -> Result<Option<ProtocolVersion>, ()> {
    if value.is_empty() {
        return Ok(None);
    }
    match value.strip_prefix("FinTS V") {
        Some(version) if !version.is_empty() => dotted_version(version),
        _ => Err(()),
    }
}

/// A day as `DD.MM.YYYY`.
fn date(value: &str) -> Result<Option<Date>, ()> {
    if value.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = value.split('.').collect();
    let [day, month, year] = parts.as_slice() else { return Err(()) };
    let digits = |text: &str, length: usize| text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit());
    if !(digits(day, 2) && digits(month, 2) && digits(year, 4)) {
        return Err(());
    }
    let (day, month, year) =
        (day.parse().map_err(|_| ())?, month.parse().map_err(|_| ())?, year.parse().map_err(|_| ())?);
    Date::new(year, month, day).map(Some).map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_as_the_list_writes_them() {
        assert_eq!(dotted_version("3.0"), Ok(Some(ProtocolVersion::FINTS_3_0)));
        assert_eq!(dotted_version("2.2"), Ok(Some(ProtocolVersion::HBCI_2_2)));
        assert_eq!(dotted_version("2.0.1").unwrap().unwrap().number(), 201);
        assert_eq!(dotted_version(""), Ok(None));
        assert_eq!(pin_tan_version("FinTS V3.0"), Ok(Some(ProtocolVersion::FINTS_3_0)));
        assert_eq!(pin_tan_version("FinTS V4.0").unwrap().unwrap().number(), 400);
        for unknown in ["3", "3.", "3.0.0.1", "10.0", "3,0", "V3.0", " 3.0", "0.0"] {
            assert_eq!(dotted_version(unknown), Err(()), "{unknown}");
        }
        for unknown in ["3.0", "FinTS 3.0", "HBCI V2.2", "FinTS V"] {
            assert_eq!(pin_tan_version(unknown), Err(()), "{unknown}");
        }
    }

    #[test]
    fn flags_are_yes_or_empty_and_nothing_else() {
        assert_eq!((flag(""), flag("ja"), flag("JA")), (Ok(false), Ok(true), Ok(true)));
        for unknown in ["nein", "x", "1", "j"] {
            assert_eq!(flag(unknown), Err(()), "{unknown}");
        }
    }

    #[test]
    fn dates_are_day_month_year() {
        assert_eq!(date("12.10.2026"), Ok(Some(Date::new(2026, 10, 12).unwrap())));
        assert_eq!(date(""), Ok(None));
        for invalid in ["2026-10-12", "1.10.2026", "31.02.2026", "12.10.26", "12.10.2026.", "aa.bb.cccc"] {
            assert_eq!(date(invalid), Err(()), "{invalid}");
        }
    }

    #[test]
    fn line_breaks_and_runs_of_blanks_become_one_blank() {
        assert_eq!(normalise(" Bank \r\n(vormals  Alt) "), "Bank (vormals Alt)");
    }
}
