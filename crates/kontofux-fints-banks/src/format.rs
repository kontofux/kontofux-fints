//! The data format of the directory: a small, line-based text format.
//!
//! The data embedded in the crate and a data file an application loads at
//! run time have the same format, specified here and in `docs/DATA.md`.
//! Text was chosen over a binary format on purpose: a data update is a diff
//! a human can review, the import tool's output is reproducible byte for
//! byte, and at a few thousand banks the size (a few hundred kilobytes) and
//! the load time (well below the cost of one bank dialog) do not matter.
//!
//! ```text
//! kontofux-fints-banks<TAB>1                                   first line: magic, format version
//! kind<TAB>official | sample                         what the data is
//! date<TAB>2026-11-18                                the day the data describes
//! source<TAB>free text                               any number of lines
//! # comment
//! B<TAB>bank code<TAB>BIC<TAB>name<TAB>location<TAB>PIN/TAN URL<TAB>versions<TAB>services
//! ```
//!
//! - UTF-8; lines end with LF (CR LF is accepted); fields are separated by
//!   one tab and contain neither tabs nor line breaks.
//! - `B` lines: the bank code has eight digits and is unique; BIC, location
//!   and URL may be empty; `versions` is a comma-separated list of protocol
//!   version numbers (`220`, `300`, `410`); `services` a comma-separated
//!   list of `pintan`, `key-file`, `chip-card`.
//! - The URL must be `https`. A line with any other scheme is skipped.
//!
//! # Tolerance
//!
//! Reading is tolerant where that is safe and strict where it is not:
//!
//! - a line that cannot be understood (an invalid value, a repeated bank
//!   code, a record type or service this version does not know) is
//!   *skipped and reported*; the rest of the file is used. Fields after the
//!   eighth are ignored, so that the format can grow;
//! - a file with a higher format version, without the magic or without a
//!   date is refused as a whole;
//! - sizes are bounded ([`Limits`]) before anything is allocated for them.

use std::fmt;

use crate::directory::Directory;
use crate::entry::{Bank, BankCode, Bic, InvalidEntry, ProtocolVersion, Service};
use kontofux_fints_types::Date;

/// The format version this release reads and writes.
pub const FORMAT_VERSION: u32 = 1;

const MAGIC: &str = "kontofux-fints-banks";

/// Bounds for reading a data file. `Default` suits real data many times
/// over.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// The largest file, in bytes. Default: 16 MiB.
    pub max_len: usize,
    /// The longest line, in bytes. Default: 4 096.
    pub max_line_len: usize,
    /// The most banks. Default: 200 000.
    pub max_banks: usize,
    /// How many skipped lines are reported individually; the rest is only
    /// counted. Default: 100.
    pub max_reported: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { max_len: 16 * 1024 * 1024, max_line_len: 4096, max_banks: 200_000, max_reported: 100 }
    }
}

/// Why a data file was refused as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// The data is not UTF-8 text or does not start with the format's magic.
    NotRecognised,
    /// The data was written in a newer format than this release reads.
    TooNew {
        /// The format version found.
        found: u32,
        /// The newest format version this release reads.
        supported: u32,
    },
    /// The data has no valid `date` line.
    MissingDate,
    /// The data is larger, or has more banks, than [`Limits`] allow.
    TooLarge,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRecognised => f.write_str("not a bank directory data file"),
            Self::TooNew { found, supported } => {
                write!(f, "written in format {found}, but this release reads formats up to {supported}")
            }
            Self::MissingDate => f.write_str("the data does not say which day it describes"),
            Self::TooLarge => f.write_str("the data exceeds the configured limits"),
        }
    }
}

impl std::error::Error for LoadError {}

/// What the data in a directory is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DataKind {
    /// Made-up banks for tests and examples. **Not usable for banking.**
    Sample,
    /// Imported from the official sources (`docs/DATA.md`).
    Official,
    /// Anything else, for example an application's own list.
    Other,
}

/// Where the data of a directory comes from and how old it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataInfo {
    kind: DataKind,
    date: Date,
    sources: Vec<String>,
}

impl DataInfo {
    /// Describes data of `kind` as of `date`.
    pub fn new(kind: DataKind, date: Date) -> Self {
        Self { kind, date, sources: Vec::new() }
    }

    /// Adds a line that names a source, for example a file name with its
    /// checksum. Tabs and line breaks are replaced by blanks.
    #[must_use]
    pub fn with_source(mut self, source: &str) -> Self {
        self.sources.push(source.chars().map(|c| if c.is_control() { ' ' } else { c }).collect());
        self
    }

    /// What the data is. Check for [`DataKind::Sample`] before relying on
    /// it.
    pub fn kind(&self) -> DataKind {
        self.kind
    }

    /// The day the data describes. Bank data changes several times a year:
    /// an application can tell its user how old the directory is and offer
    /// an update.
    pub fn date(&self) -> Date {
        self.date
    }

    /// The sources, as the data file names them.
    pub fn sources(&self) -> &[String] {
        &self.sources
    }

    pub(crate) fn set_sources(&mut self, sources: Vec<String>) {
        self.sources = sources;
    }
}

/// Why a line of a data file was not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SkipReason {
    /// A value on the line is invalid.
    Entry(InvalidEntry),
    /// A `B` line has too few fields.
    Fields,
    /// The line is longer than [`Limits::max_line_len`].
    LineTooLong,
    /// The line has a record type this release does not know.
    UnknownRecord,
    /// The bank code occurred on an earlier line, which was kept.
    Duplicate,
}

/// A line of a data file that was not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skipped {
    /// The number of the line, counted from one.
    pub line: usize,
    /// Why it was skipped.
    pub reason: SkipReason,
}

/// A directory read from a data file, with what the reader left out.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Loaded {
    /// The directory.
    pub directory: Directory,
    /// The first skipped lines, at most [`Limits::max_reported`].
    pub skipped: Vec<Skipped>,
    /// How many lines were skipped in total.
    pub skipped_total: usize,
}

fn list<T>(field: &str, item: impl Fn(&str) -> Option<T>) -> Vec<T> {
    // An item this release does not know is left out, not an error: a newer
    // data file may name services that an older library cannot use anyway.
    field.split(',').map(str::trim).filter(|part| !part.is_empty()).filter_map(item).collect()
}

/// A Bankleitzahl as data files and banks print it: blanks between the
/// digits (`100 100 10`) are ignored.
fn bank_code(code: &str) -> Result<BankCode, SkipReason> {
    let digits: String = code.chars().filter(|character| *character != ' ').collect();
    BankCode::germany(&digits).map_err(|_| SkipReason::Entry(InvalidEntry::BankCode))
}

fn bank(fields: &[&str]) -> Result<Bank, SkipReason> {
    let [code, bic, name, location, url, versions, services, ..] = fields else { return Err(SkipReason::Fields) };
    let invalid = SkipReason::Entry;
    let mut bank = Bank::new(bank_code(code)?, name).map_err(invalid)?;
    if !bic.trim().is_empty() {
        bank = bank.with_bic(Bic::parse(bic.trim()).map_err(|_| invalid(InvalidEntry::Bic))?);
    }
    bank = bank.with_location(location).map_err(invalid)?;
    if !url.trim().is_empty() {
        bank = bank.with_pin_tan_url(url).map_err(invalid)?;
    }
    let versions = list(versions, |part| part.parse().ok().and_then(|number| ProtocolVersion::new(number).ok()));
    Ok(bank.with_protocols(versions).with_services(list(services, Service::from_name)))
}

/// Reads a data file. See the module documentation for what is tolerated.
///
/// # Errors
///
/// [`LoadError`] if the data is no directory file this version can read (not recognised, a newer
/// format, no date) or exceeds the bounds as a whole; single unusable lines are skipped and listed
/// in the result instead.
pub fn parse(data: &[u8], limits: &Limits) -> Result<Loaded, LoadError> {
    if data.len() > limits.max_len {
        return Err(LoadError::TooLarge);
    }
    let text = std::str::from_utf8(data).map_err(|_| LoadError::NotRecognised)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().zip(1usize..).map(|(line, number)| (number, line.strip_suffix('\r').unwrap_or(line)));
    let (_, first) = lines.next().ok_or(LoadError::NotRecognised)?;
    header(first)?;
    let mut reader = Reader::new(limits);
    for (number, line) in lines {
        reader.line(number, line)?;
    }
    reader.finish()
}

/// Checks the first line: the magic and a format version this release
/// reads.
fn header(first: &str) -> Result<(), LoadError> {
    let version = first.strip_prefix(MAGIC).and_then(|rest| rest.strip_prefix('\t')).ok_or(LoadError::NotRecognised)?;
    let found: u32 = version.split('\t').next().unwrap_or("").parse().map_err(|_| LoadError::NotRecognised)?;
    if found > FORMAT_VERSION {
        return Err(LoadError::TooNew { found, supported: FORMAT_VERSION });
    }
    Ok(())
}

/// What the lines after the header said so far.
struct Reader<'l> {
    limits: &'l Limits,
    kind: DataKind,
    date: Option<Date>,
    sources: Vec<String>,
    banks: Vec<Bank>,
    skipped: Vec<Skipped>,
    skipped_total: usize,
}

impl<'l> Reader<'l> {
    fn new(limits: &'l Limits) -> Self {
        let (kind, date, sources, banks) = (DataKind::Other, None, Vec::new(), Vec::new());
        Self { limits, kind, date, sources, banks, skipped: Vec::new(), skipped_total: 0 }
    }

    /// Counts a skipped line, and reports it within `max_reported`.
    fn skip(&mut self, line: usize, reason: SkipReason) {
        // At most one per line of the text: exact.
        self.skipped_total = self.skipped_total.saturating_add(1);
        if self.skipped.len() < self.limits.max_reported {
            self.skipped.push(Skipped { line, reason });
        }
    }

    /// Reads one line: a comment, a header record or a bank.
    fn line(&mut self, number: usize, line: &str) -> Result<(), LoadError> {
        if line.is_empty() || line.starts_with('#') {
            return Ok(());
        }
        if line.len() > self.limits.max_line_len {
            self.skip(number, SkipReason::LineTooLong);
            return Ok(());
        }
        let (record, rest) = line.split_once('\t').unwrap_or((line, ""));
        match record {
            "kind" => {
                self.kind = match rest {
                    "sample" => DataKind::Sample,
                    "official" => DataKind::Official,
                    _ => DataKind::Other,
                }
            }
            "date" => self.date = Date::parse(rest).ok().or(self.date),
            "source" => self.sources.push(rest.to_owned()),
            "B" => {
                if self.banks.len() >= self.limits.max_banks {
                    return Err(LoadError::TooLarge);
                }
                let fields: Vec<&str> = rest.split('\t').collect();
                match bank(&fields) {
                    Ok(bank) => self.banks.push(bank),
                    Err(reason) => self.skip(number, reason),
                }
            }
            _ => self.skip(number, SkipReason::UnknownRecord),
        }
        Ok(())
    }

    /// The directory, without repeated bank codes.
    fn finish(mut self) -> Result<Loaded, LoadError> {
        let mut info = DataInfo::new(self.kind, self.date.ok_or(LoadError::MissingDate)?);
        info.sources = std::mem::take(&mut self.sources);
        // Duplicates are found after sorting, so that a large file costs
        // O(n log n). The sort is stable: the first line of a bank code wins.
        let mut banks = std::mem::take(&mut self.banks);
        banks.sort_by(|left, right| left.bank_code().cmp(right.bank_code()));
        let before = banks.len();
        banks.dedup_by(|later, earlier| later.bank_code() == earlier.bank_code());
        for _ in banks.len()..before {
            // The line number of a repeated bank code is not kept.
            self.skip(0, SkipReason::Duplicate);
        }
        let Self { skipped, skipped_total, .. } = self;
        Ok(Loaded { directory: Directory::from_sorted(info, banks), skipped, skipped_total })
    }
}

/// Writes a directory in the data format: the header, then one line per
/// bank in the order of the bank codes. The output is the same for the same
/// directory, byte for byte, and reads back as an equal directory.
pub fn write(directory: &Directory) -> String {
    let info = directory.info();
    let kind = match info.kind() {
        DataKind::Sample => "sample",
        DataKind::Official => "official",
        DataKind::Other => "other",
    };
    let mut out = format!("{MAGIC}\t{FORMAT_VERSION}\nkind\t{kind}\ndate\t{}\n", info.date());
    for source in info.sources() {
        out.push_str("source\t");
        out.push_str(source);
        out.push('\n');
    }
    for bank in directory.iter() {
        let versions: Vec<String> = bank.protocols().iter().map(|version| version.number().to_string()).collect();
        let services: Vec<&str> = bank.services().iter().map(|service| service.name()).collect();
        out.push_str(&format!(
            "B\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            bank.bank_code().code(),
            bank.bic().map_or("", Bic::as_str),
            bank.name(),
            bank.location(),
            bank.pin_tan_url().unwrap_or(""),
            versions.join(","),
            services.join(","),
        ));
    }
    out
}

#[cfg(test)]
mod tests;
