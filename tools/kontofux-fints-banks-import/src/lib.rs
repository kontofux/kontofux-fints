//! Derives the data file of `kontofux-fints-banks` from the FinTS institute
//! list of Die Deutsche Kreditwirtschaft (`crates/kontofux-fints-banks/docs/DATA.md`).
//!
//! A maintainer's tool, run by hand when a new list arrives; never part of a
//! build. [`import`] is the whole conversion, without file or network
//! access: the binary reads the list, calls it and writes the result.
//!
//! What the conversion guarantees:
//!
//! - it reads only the one layout it knows and refuses a list whose header
//!   differs, or a value it does not understand, naming the line;
//! - rows of one bank code must agree on the PIN/TAN address, or it stops
//!   and names them all: it never chooses between two addresses;
//! - only `https` addresses are written; others are reported and left out;
//! - the output is canonical: the same list (and date) gives the same
//!   bytes, and it reads back through the crate's own reader without a
//!   skipped line.

#![forbid(unsafe_code)]

mod csv;
mod encoding;
mod list;

use std::collections::BTreeMap;
use std::fmt;

use kontofux_fints_banks::format::{self, Limits};
use kontofux_fints_banks::{Bank, BankCode, DataInfo, DataKind, Date, Directory, InvalidEntry, Service};
use sha2::{Digest, Sha256};

pub use crate::csv::CsvError;
pub use crate::encoding::{Encoding, EncodingError};
pub use crate::list::HEADER;

/// The largest list the tool reads. The real one has well under a
/// megabyte.
pub const MAX_INPUT: usize = 64 * 1024 * 1024;

/// The list to convert.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The file's content.
    pub bytes: &'a [u8],
    /// The file's name, without directories, for the `source` line.
    pub file_name: &'a str,
    /// The day the data describes; `None` for the newest change date the
    /// list gives.
    pub date: Option<Date>,
}

/// The result of a conversion.
#[derive(Debug, Clone)]
pub struct Import {
    /// The data file, in the crate's canonical format.
    pub text: String,
    /// What was read, merged and left out.
    pub report: Report,
}

/// One bank code whose rows say different things about a value that is
/// not the address; which one was used, and the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The bank code.
    pub bank_code: String,
    /// The value written.
    pub used: String,
    /// The other values of the code's rows.
    pub others: Vec<String>,
}

/// A value of the list that was not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// The line it is on.
    pub line: usize,
    /// The bank code of the row.
    pub bank_code: String,
    /// The value.
    pub value: String,
}

/// What the conversion did, for the maintainer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The encoding the list was read in.
    pub encoding: Option<Encoding>,
    /// The records after the header.
    pub rows: usize,
    /// Rows without any value besides their number, skipped.
    pub empty_rows: usize,
    /// Banks written.
    pub banks: usize,
    /// Bank codes that have more than one row.
    pub codes_with_several_rows: usize,
    /// Bank codes whose rows name the bank differently: the most frequent
    /// name is written (on a tie, the first).
    pub names: Vec<Difference>,
    /// Bank codes whose rows name different towns (branches): the town of
    /// the row whose name is written.
    pub towns: Vec<Difference>,
    /// Bank codes whose rows give different BICs: the BIC of the row whose
    /// name is written.
    pub bics: Vec<Difference>,
    /// Bank codes whose rows list different security profiles: all are
    /// written.
    pub services: Vec<String>,
    /// BICs that are no valid BIC (the list has placeholders such as
    /// `#NV`): the bank is written without one.
    pub invalid_bics: Vec<LeftOut>,
    /// PIN/TAN addresses that are not plain `https` URLs: the bank is
    /// written without one.
    pub left_out_addresses: Vec<LeftOut>,
    /// The newest change date in the list.
    pub newest_change: Option<Date>,
    /// The date written.
    pub date: Option<Date>,
}

/// Two or more different PIN/TAN addresses for one bank code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The bank code.
    pub bank_code: String,
    /// Each row with an address: its line and the address.
    pub rows: Vec<(usize, String)>,
}

/// Why the list was not converted. Nothing is written then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The list is larger than [`MAX_INPUT`].
    TooLarge,
    /// The bytes are no text.
    Encoding(EncodingError),
    /// The text is no well-formed export.
    Csv(CsvError),
    /// The list is empty.
    NoHeader,
    /// The header differs from the one layout the tool knows ([`HEADER`]).
    Header {
        /// The header's line.
        line: usize,
        /// The first column that differs, counted from one.
        column: usize,
        /// What the tool expects there, `None` past the last column.
        expected: Option<String>,
        /// What the list has there, `None` past its last column.
        found: Option<String>,
    },
    /// A row has another number of fields than the header.
    FieldCount {
        /// The row's line.
        line: usize,
        /// The header's number of fields.
        expected: usize,
        /// The row's number of fields.
        found: usize,
    },
    /// A value the tool does not understand.
    Value {
        /// The row's line.
        line: usize,
        /// The column.
        column: &'static str,
        /// The value.
        value: String,
    },
    /// Rows of one bank code name different PIN/TAN addresses.
    Conflicts(Vec<Conflict>),
    /// The list names no bank.
    NoBanks,
    /// The list gives no change date and none was given.
    NoDate,
    /// The date given is before the newest change in the list.
    DateBeforeChanges {
        /// The date given.
        given: Date,
        /// The newest change.
        newest: Date,
    },
    /// The output does not read back as written: a fault of the tool or
    /// the format, never to be ignored.
    Check(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let or_none = |value: &Option<String>| value.as_deref().map_or("nothing".to_owned(), |v| format!("{v:?}"));
        match self {
            Self::TooLarge => write!(f, "the list is larger than {MAX_INPUT} bytes"),
            Self::Encoding(EncodingError::InvalidUtf8(offset)) => {
                write!(f, "the list starts with a UTF-8 byte order mark, but byte {offset} is no UTF-8")
            }
            Self::Encoding(EncodingError::Undefined(offset)) => {
                write!(f, "byte {offset} is neither UTF-8 nor defined in Windows-1252")
            }
            Self::Csv(CsvError::UnterminatedQuote(line)) => write!(f, "line {line}: a quoted field is never closed"),
            Self::Csv(CsvError::TextAfterQuote(line)) => write!(f, "line {line}: text after the closing quote"),
            Self::NoHeader => f.write_str("the list is empty"),
            Self::Header { line, column, expected, found } => write!(
                f,
                "line {line}: unknown layout, column {column} is {} where {} was expected; \
                 adapt the tool to the new layout",
                or_none(found),
                or_none(expected),
            ),
            Self::FieldCount { line, expected, found } => {
                write!(f, "line {line}: {found} fields, the header has {expected}")
            }
            Self::Value { line, column, value } => write!(f, "line {line}: column {column:?} has {value:?}"),
            Self::Conflicts(conflicts) => {
                f.write_str("rows of one bank code name different PIN/TAN addresses:")?;
                for conflict in conflicts {
                    write!(f, "\n  bank code {}:", conflict.bank_code)?;
                    for (line, address) in &conflict.rows {
                        write!(f, "\n    line {line}: {address}")?;
                    }
                }
                Ok(())
            }
            Self::NoBanks => f.write_str("the list names no bank"),
            Self::NoDate => f.write_str("the list has no change date: give the date with --date"),
            Self::DateBeforeChanges { given, newest } => {
                write!(f, "the date {given} is before the newest change in the list, {newest}")
            }
            Self::Check(problem) => write!(f, "the output does not read back: {problem}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Converts the institute list to the data format.
///
/// # Errors
///
/// [`ImportError`] for a list that is not in the one known layout, has a
/// value the tool does not understand, names different addresses for one
/// bank code or has no date; nothing is produced then.
pub fn import(input: &Input<'_>) -> Result<Import, ImportError> {
    if input.bytes.len() > MAX_INPUT {
        return Err(ImportError::TooLarge);
    }
    let (text, encoding) = encoding::decode(input.bytes).map_err(ImportError::Encoding)?;
    let records = csv::records(&text).map_err(ImportError::Csv)?;
    let (header, rows) = records.split_first().ok_or(ImportError::NoHeader)?;
    list::check_header(header.line, &header.fields)?;

    let mut report = Report { encoding: Some(encoding), rows: rows.len(), ..Report::default() };
    let mut codes: BTreeMap<BankCode, Vec<list::Row>> = BTreeMap::new();
    for record in rows {
        match list::parse(record.line, &record.fields)? {
            list::Parsed::Empty => report.empty_rows = report.empty_rows.saturating_add(1),
            list::Parsed::Bank(row) => codes.entry(row.bank_code.clone()).or_default().push(*row),
        }
    }
    if codes.is_empty() {
        return Err(ImportError::NoBanks);
    }
    let conflicts: Vec<Conflict> = codes.values().filter_map(|rows| conflict(rows)).collect();
    if !conflicts.is_empty() {
        return Err(ImportError::Conflicts(conflicts));
    }

    report.newest_change = codes.values().flatten().filter_map(|row| row.changed).max();
    let date = match (input.date, report.newest_change) {
        (Some(given), Some(newest)) if given < newest => {
            return Err(ImportError::DateBeforeChanges { given, newest });
        }
        (Some(given), _) => given,
        (None, Some(newest)) => newest,
        (None, None) => return Err(ImportError::NoDate),
    };
    report.date = Some(date);

    let source = format!(
        "FinTS institute list of Die Deutsche Kreditwirtschaft, file \"{}\", SHA-256 {}",
        input.file_name,
        sha256(input.bytes)
    );
    let mut directory = Directory::new(DataInfo::new(DataKind::Official, date).with_source(&source));
    for rows in codes.values() {
        directory.insert(merge(rows, &mut report)?);
    }
    report.banks = directory.len();
    let text = format::write(&directory);
    check(&text, report.banks)?;
    Ok(Import { text, report })
}

/// The rows of one bank code, if they name more than one address. Rows
/// without an address take no part: they say nothing about where the
/// bank's PIN/TAN access is.
fn conflict(rows: &[list::Row]) -> Option<Conflict> {
    let first = rows.iter().find_map(|row| row.address.as_deref())?;
    if rows.iter().filter_map(|row| row.address.as_deref()).all(|address| address == first) {
        return None;
    }
    let bank_code = rows.first().map(|row| row.bank_code.code().to_owned()).unwrap_or_default();
    let rows = rows.iter().filter_map(|row| Some((row.line, row.address.clone()?))).collect();
    Some(Conflict { bank_code, rows })
}

/// One bank from the rows of its bank code (which agree on the address).
///
/// The name is the one most rows give, on a tie the first row's: a code
/// with branches lists the bank under its own name many times and a
/// regional name once. Town and BIC are those of the first row with that
/// name. Versions and services are those of all rows together.
fn merge(rows: &[list::Row], report: &mut Report) -> Result<Bank, ImportError> {
    let Some(first) = rows.first() else { return Err(ImportError::NoBanks) };
    let code = first.bank_code.code().to_owned();
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for row in rows {
        match counts.iter_mut().find(|(name, _)| *name == row.name) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => counts.push((&row.name, 1)),
        }
    }
    // `max_by_key` returns the last maximum: reversed, the first one.
    let name = counts.iter().rev().max_by_key(|(_, count)| *count).map_or(first.name.as_str(), |(name, _)| name);
    let chosen = rows.iter().find(|row| row.name == name).unwrap_or(first);

    if rows.len() > 1 {
        report.codes_with_several_rows = report.codes_with_several_rows.saturating_add(1);
        record_difference(&mut report.names, &code, rows, |row| &row.name, &chosen.name);
        record_difference(&mut report.towns, &code, rows, |row| &row.town, &chosen.town);
        record_difference(&mut report.bics, &code, rows, |row| &row.bic, &chosen.bic);
        if rows.iter().any(|row| row.services != first.services) {
            report.services.push(code.clone());
        }
    }

    let invalid = |row: &list::Row, column: &'static str, value: &str| ImportError::Value {
        line: row.line,
        column,
        value: value.to_owned(),
    };
    let mut bank = Bank::new(first.bank_code.clone(), &chosen.name)
        .map_err(|_| invalid(chosen, "Institut", &chosen.name))?
        .with_location(&chosen.town)
        .map_err(|_| invalid(chosen, "Ort", &chosen.town))?;
    match chosen.valid_bic() {
        Some(bic) => bank = bank.with_bic(bic),
        None if chosen.bic.is_empty() => {}
        None => {
            report.invalid_bics.push(LeftOut { line: chosen.line, bank_code: code.clone(), value: chosen.bic.clone() })
        }
    }
    let mut services: Vec<Service> = rows.iter().flat_map(|row| row.services.iter().copied()).collect();
    if let Some(row) = rows.iter().find(|row| row.address.is_some()) {
        let address = row.address.clone().unwrap_or_default();
        match bank.clone().with_pin_tan_url(&address) {
            Ok(with_address) => {
                bank = with_address;
                services.push(Service::PinTan);
            }
            Err(InvalidEntry::Url) => {
                report.left_out_addresses.push(LeftOut { line: row.line, bank_code: code, value: address });
            }
            Err(_) => return Err(invalid(row, "PIN/TAN-Zugang URL", &address)),
        }
    }
    let versions = rows.iter().flat_map(|row| row.versions.iter().copied());
    Ok(bank.with_protocols(versions).with_services(services))
}

/// Notes a bank code whose rows give more than one value of a field.
fn record_difference<'r>(
    differences: &mut Vec<Difference>,
    code: &str,
    rows: &'r [list::Row],
    field: impl Fn(&'r list::Row) -> &'r String,
    used: &str,
) {
    let mut others: Vec<String> = Vec::new();
    for value in rows.iter().map(field) {
        if value != used && !others.contains(value) {
            others.push(value.clone());
        }
    }
    if !others.is_empty() {
        differences.push(Difference { bank_code: code.to_owned(), used: used.to_owned(), others });
    }
}

/// Reads the output back with the crate's reader: every line used, the
/// same number of banks, the same bytes when written again.
fn check(text: &str, banks: usize) -> Result<(), ImportError> {
    let loaded = format::parse(text.as_bytes(), &Limits::default())
        .map_err(|error| ImportError::Check(format!("refused: {error}")))?;
    if loaded.skipped_total != 0 {
        return Err(ImportError::Check(format!("lines skipped: {:?}", loaded.skipped)));
    }
    if loaded.directory.len() != banks {
        return Err(ImportError::Check(format!("{} banks read, {banks} written", loaded.directory.len())));
    }
    if format::write(&loaded.directory) != text {
        return Err(ImportError::Check("written again, the data differs".to_owned()));
    }
    Ok(())
}

/// The SHA-256 sum of `bytes` in lowercase hex, as `sha256sum` prints it.
fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_is_the_one_sha256sum_prints() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
