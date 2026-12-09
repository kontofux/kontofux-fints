//! The directory: banks in memory, with the lookups.

use crate::entry::{Bank, BankCode, Bic};
use crate::format::{self, DataInfo, Limits, LoadError, Loaded};

/// The data shipped inside the crate: derived from the FinTS institute list
/// (`docs/DATA.md`).
const EMBEDDED: &str = include_str!("../data/banks.tsv");
/// Banks that do not exist, for examples and tests.
const SAMPLE: &str = include_str!("../data/sample.tsv");

/// The most banks a search returns, whatever limit is asked for.
const MAX_RESULTS: usize = 1000;
/// How much of a search text is looked at.
const MAX_QUERY_CHARS: usize = 200;
/// How many words of a search text are used.
const MAX_QUERY_WORDS: usize = 8;

/// A set of banks with lookups by Bankleitzahl, BIC and name.
///
/// A directory is plain owned data. An application creates one from the
/// data embedded in the crate ([`Directory::embedded`]) or from a data file
/// of its own ([`Directory::from_bytes`]), may lay newer data over it
/// ([`Directory::overlay`], [`Directory::insert`]), and keeps it for as
/// long as it likes. Nothing is global and nothing is read from disk or the
/// network by this crate.
#[derive(Debug, Clone)]
pub struct Directory {
    info: DataInfo,
    /// Sorted by bank code, each code once.
    banks: Vec<Bank>,
    /// `(office BIC, index into banks)`, sorted.
    by_bic: Vec<(String, usize)>,
    /// The search text of each bank, parallel to `banks`, and how much of
    /// it is the name.
    folded: Vec<(String, usize)>,
}

/// Brings text into the form names are compared in: lower case, German
/// umlauts and sharp s written out, everything that is neither a letter nor
/// a digit turned into a blank.
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        match character {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            other if other.is_alphanumeric() => out.push(other),
            _ => out.push(' '),
        }
    }
    out
}

/// The text a bank is searched by, starting with its name, and the length
/// of that name.
fn search_text(bank: &Bank) -> (String, usize) {
    let mut text = fold(bank.name());
    let name_len = text.len();
    let bic = bank.bic().map_or("", Bic::as_str);
    text.push(' ');
    text.push_str(&fold(&format!("{} {} {}", bank.location(), bank.bank_code().code(), bic)));
    (text, name_len)
}

impl Directory {
    /// The directory shipped with the crate: the banks of the FinTS
    /// institute list of Die Deutsche Kreditwirtschaft, as of the day
    /// [`DataInfo::date`] names ([`DataInfo::kind`] is
    /// [`DataKind::Official`](format::DataKind::Official)). Banks change
    /// their addresses several times a year: see the crate documentation
    /// for updating the data at run time.
    pub fn embedded() -> Self {
        parse_or_empty(EMBEDDED)
    }

    /// Six banks that do not exist, for examples and tests: their bank
    /// codes start with `0`, their BICs name the country `XX`, their
    /// addresses are under the reserved domain `.invalid`.
    /// [`DataInfo::kind`] is [`DataKind::Sample`](format::DataKind::Sample);
    /// never offer these banks for real banking.
    pub fn sample() -> Self {
        parse_or_empty(SAMPLE)
    }

    /// Reads a data file in the format of [`crate::format`], with the
    /// default [`Limits`]. This is how an application replaces or updates
    /// the embedded data at run time, without a new release of the library.
    ///
    /// The input is untrusted: it is bounded, lines that cannot be used are
    /// skipped and reported in the result, and only `https` addresses are
    /// ever accepted.
    ///
    /// # Errors
    ///
    /// [`LoadError`] if the data is no directory file this version can read (not recognised, a
    /// newer format, no date) or exceeds the bounds as a whole; single unusable lines are skipped
    /// and listed in the result instead.
    pub fn from_bytes(data: &[u8]) -> Result<Loaded, LoadError> {
        format::parse(data, &Limits::default())
    }

    /// Like [`Directory::from_bytes`], with other bounds.
    ///
    /// # Errors
    ///
    /// [`LoadError`] if the data is no directory file this version can read (not recognised, a
    /// newer format, no date) or exceeds the bounds as a whole; single unusable lines are skipped
    /// and listed in the result instead.
    pub fn from_bytes_with(data: &[u8], limits: &Limits) -> Result<Loaded, LoadError> {
        format::parse(data, limits)
    }

    /// An empty directory that describes itself with `info`.
    pub fn new(info: DataInfo) -> Self {
        Self::from_sorted(info, Vec::new())
    }

    /// A directory of `banks`, which are sorted by bank code and unique.
    pub(crate) fn from_sorted(info: DataInfo, banks: Vec<Bank>) -> Self {
        let mut directory = Self { info, banks, by_bic: Vec::new(), folded: Vec::new() };
        directory.index();
        directory
    }

    fn index(&mut self) {
        self.by_bic = self
            .banks
            .iter()
            .enumerate()
            .filter_map(|(index, bank)| Some((bank.bic()?.office().to_owned(), index)))
            .collect();
        self.by_bic.sort();
        self.folded = self.banks.iter().map(search_text).collect();
    }

    /// Where the data comes from and which day it describes.
    pub fn info(&self) -> &DataInfo {
        &self.info
    }

    /// The number of banks.
    pub fn len(&self) -> usize {
        self.banks.len()
    }

    /// Whether the directory has no banks.
    pub fn is_empty(&self) -> bool {
        self.banks.is_empty()
    }

    /// Every bank, in the order of the bank codes.
    pub fn iter(&self) -> std::slice::Iter<'_, Bank> {
        self.banks.iter()
    }

    /// The bank with the Bankleitzahl `code`.
    pub fn by_bank_code(&self, code: &BankCode) -> Option<&Bank> {
        let index = self.banks.binary_search_by_key(&code, Bank::bank_code).ok()?;
        self.banks.get(index)
    }

    /// The banks with the BIC `bic`, in the order of their bank codes. One
    /// BIC often belongs to several bank codes.
    ///
    /// A BIC with the branch code `XXX` and the same BIC without a branch
    /// code name the same office and find the same banks. If a BIC with
    /// another branch code is not in the directory, the banks of the
    /// institution's primary office are returned instead.
    pub fn by_bic(&self, bic: &Bic) -> Vec<&Bank> {
        let exact = self.with_office(bic.office());
        if exact.is_empty() && bic.office() != bic.institution() { self.with_office(bic.institution()) } else { exact }
    }

    fn with_office(&self, office: &str) -> Vec<&Bank> {
        let start = self.by_bic.partition_point(|(known, _)| known.as_str() < office);
        let mut found: Vec<usize> =
            self.by_bic.iter().skip(start).take_while(|(known, _)| known == office).map(|(_, index)| *index).collect();
        found.sort_unstable();
        found.into_iter().filter_map(|index| self.banks.get(index)).collect()
    }

    /// The banks that match a search text, best first, at most `limit`.
    ///
    /// Every word of the text must occur in the bank's name, town, bank
    /// code or BIC. Case does not matter, and `ä` equals `ae` (likewise
    /// `ö`, `ü`, `ß`). Banks whose name starts with the first word come
    /// first, then the order is by name and bank code. An empty text finds
    /// nothing.
    ///
    /// The search looks at every bank: a few thousand short strings, fast
    /// enough to run on every key stroke.
    pub fn search(&self, text: &str, limit: usize) -> Vec<&Bank> {
        let text: String = text.chars().take(MAX_QUERY_CHARS).collect();
        let folded = fold(&text);
        let words: Vec<&str> = folded.split_whitespace().take(MAX_QUERY_WORDS).collect();
        let Some(first) = words.first() else { return Vec::new() };
        let mut found: Vec<(bool, &str, &Bank)> = self
            .banks
            .iter()
            .zip(&self.folded)
            .filter(|(_, (haystack, _))| words.iter().all(|word| haystack.contains(word)))
            .map(|(bank, (haystack, name_len))| {
                (!haystack.starts_with(first), haystack.get(..*name_len).unwrap_or(haystack), bank)
            })
            .collect();
        found.sort_by(|a, b| (a.0, a.1, a.2.bank_code()).cmp(&(b.0, b.1, b.2.bank_code())));
        found.into_iter().take(limit.min(MAX_RESULTS)).map(|(_, _, bank)| bank).collect()
    }

    /// Adds `bank`, or replaces the bank with the same bank code and
    /// returns it. For single corrections by the application or its user;
    /// for many banks at once, use [`Directory::overlay`].
    pub fn insert(&mut self, bank: Bank) -> Option<Bank> {
        let replaced = match self.banks.binary_search_by_key(&bank.bank_code(), Bank::bank_code) {
            Ok(index) => self.banks.get_mut(index).map(|slot| std::mem::replace(slot, bank)),
            Err(index) => {
                self.banks.insert(index, bank);
                None
            }
        };
        self.index();
        replaced
    }

    /// Lays `newer` over this directory: its banks replace the banks with
    /// the same bank code and the others are added. Banks that only this
    /// directory has are kept, since an update may be partial. The
    /// description of the data becomes that of `newer` if its date is not
    /// older; its sources are added.
    ///
    /// The banks of `newer` replace the others **whatever the two dates
    /// say**. Compare [`DataInfo::date`](crate::DataInfo::date) first when
    /// the data laid over may be the older one: a data file an application
    /// kept can be older than the data embedded in a later release of this
    /// crate, and would then bring outdated addresses back.
    pub fn overlay(&mut self, newer: Directory) {
        let mut merged = Vec::with_capacity(self.banks.len().saturating_add(newer.banks.len()));
        let mut old = std::mem::take(&mut self.banks).into_iter().peekable();
        let mut new = newer.banks.into_iter().peekable();
        loop {
            match (old.peek(), new.peek()) {
                (Some(left), Some(right)) if left.bank_code() < right.bank_code() => merged.extend(old.next()),
                (Some(left), Some(right)) if left.bank_code() == right.bank_code() => {
                    old.next();
                    merged.extend(new.next());
                }
                (_, Some(_)) => merged.extend(new.next()),
                (Some(_), None) => merged.extend(old.next()),
                (None, None) => break,
            }
        }
        self.banks = merged;
        let mut sources = self.info.sources().to_vec();
        for source in newer.info.sources() {
            if !sources.contains(source) {
                sources.push(source.clone());
            }
        }
        if newer.info.date() >= self.info.date() {
            self.info = newer.info;
        }
        self.info.set_sources(sources);
        self.index();
    }

    /// The directory in the data format, for an application that keeps an
    /// updated copy ([`crate::format::write`]).
    pub fn to_text(&self) -> String {
        format::write(self)
    }
}

/// The data shipped inside the crate, which the tests of this crate check;
/// should it ever not load, the directory is empty rather than a panic.
fn parse_or_empty(data: &str) -> Directory {
    match format::parse(data.as_bytes(), &Limits::default()) {
        Ok(loaded) => loaded.directory,
        Err(_) => Directory::new(DataInfo::new(format::DataKind::Other, kontofux_fints_types::Timestamp::EPOCH.date())),
    }
}

impl<'a> IntoIterator for &'a Directory {
    type Item = &'a Bank;
    type IntoIter = std::slice::Iter<'a, Bank>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
