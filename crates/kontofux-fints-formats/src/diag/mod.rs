//! What readers and writers report: bounds, diagnostics and errors.
//!
//! Readers are *tolerant with a record*: a document from a bank that
//! deviates from its standard in a way that leaves the meaning clear is
//! read, and every deviation is listed in [`Read::diagnostics`]. What is
//! not understood is never guessed: it becomes a diagnostic and an absent
//! value, or, where the document as a whole cannot be trusted, a
//! [`ReadError`]. Writers are *strict*: they produce one canonical form and
//! refuse input that does not fit it ([`WriteError`]).
//!
//! An item a reader cannot read at all (a booking, a depot position, a
//! securities transaction) is never dropped silently: the value it belongs
//! to keeps an [`Unreadable`] record of it (for example
//! [`Statement::unreadable`](crate::Statement::unreadable)), so that a
//! caller sees that the value is incomplete without inspecting the
//! diagnostics, and [`DiagnosticKind::Unreadable`] is reported.
//!
//! Documents are untrusted input. Every reader takes [`Limits`] and checks
//! sizes and counts before it allocates for them.

mod recorder;
mod write;

pub(crate) use self::recorder::Recorder;
pub use self::write::WriteError;

use std::fmt;

/// Bounds for reading a document. `Default` suits real statements.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// The largest document, in bytes. Default: 64 MiB.
    pub max_len: usize,
    /// The most statements (messages, reports) in one document. Default:
    /// 10 000.
    pub max_statements: usize,
    /// The most entries in one document. Default: 1 000 000.
    pub max_entries: usize,
    /// The longest single text value, in bytes. Default: 64 KiB.
    pub max_text_len: usize,
    /// The deepest nesting of XML elements. Default: 64.
    pub max_depth: usize,
    /// The most XML elements a reader holds as one tree: one entry
    /// (`Ntry`), one balance or one block of a status report. A real entry
    /// has a few hundred. Default: 100 000.
    pub max_nodes: usize,
    /// The most diagnostics kept. The rest are counted in
    /// [`Read::suppressed`]. Default: 1 000.
    pub max_diagnostics: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_len: 64 * 1024 * 1024,
            max_statements: 10_000,
            max_entries: 1_000_000,
            max_text_len: 64 * 1024,
            max_depth: 64,
            max_nodes: 100_000,
            max_diagnostics: 1_000,
        }
    }
}

/// Which bound of [`Limits`] a document exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitKind {
    /// [`Limits::max_len`].
    Len,
    /// [`Limits::max_statements`].
    Statements,
    /// [`Limits::max_entries`].
    Entries,
    /// [`Limits::max_text_len`].
    TextLen,
    /// [`Limits::max_depth`].
    Depth,
    /// [`Limits::max_nodes`].
    Nodes,
}

/// Where in a document something was found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Location {
    /// The line, counted from one, where the reader knows it.
    pub line: Option<u32>,
    /// The field or element: an MT tag such as `:61:` or `:86:?20`, or an
    /// XML path such as `Ntry/NtryDtls/TxDtls/RmtInf`.
    pub field: String,
    /// The statement (message, report) of the document, counted from zero
    /// in document order, where the finding belongs to one.
    pub statement: Option<usize>,
    /// The entry of that statement, counted from zero as
    /// [`Statement::entries`](crate::Statement::entries) counts them, where
    /// the finding belongs to one. An entry that could not be read
    /// ([`Unreadable`]) has the position it would have had: the number of
    /// entries read before it.
    pub entry: Option<usize>,
}

impl Location {
    /// A location by line and field, outside any statement.
    pub(crate) fn new(line: Option<u32>, field: impl Into<String>) -> Self {
        Self { line, field: field.into(), statement: None, entry: None }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.field)?;
        if let Some(line) = self.line {
            write!(f, " (line {line})")?;
        }
        Ok(())
    }
}

/// How much a deviation costs the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// The form deviates, the meaning is clear and everything was read.
    Notice,
    /// One value is absent, was not used, or contradicts another: the
    /// item it belongs to is there, but not complete or not consistent.
    Value,
    /// A whole item (an entry, a position, a transaction) could not be read
    /// and is missing from the result ([`Unreadable`]).
    Item,
}

/// What a reader noticed and tolerated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// A field or element the reader does not know. Its content was not
    /// used.
    UnknownField,
    /// A code value (a status, a balance type, a transaction code) the
    /// reader does not know. It is kept as text where the model allows.
    UnknownCode,
    /// A value that should be a date is not one. The value is absent, or,
    /// where only the day lies beyond the end of its month (30 February),
    /// the last day of that month.
    InvalidDate,
    /// A value that should be an amount is not one. The value is absent;
    /// for an MT940 amount without its decimal comma it is read as whole
    /// units and kept (it may be 100 times too high).
    InvalidAmount,
    /// A value that should be a plain number (how many transactions a
    /// status report is about, or their control sum) is not one, or is too
    /// large. It is absent.
    InvalidNumber,
    /// An account identifier (IBAN, BIC) failed validation. It is absent.
    InvalidAccount,
    /// A mandatory field is missing.
    MissingField,
    /// Characters outside the character set of the format, or text that is
    /// not valid in the declared encoding. Read as far as possible.
    Charset,
    /// A structural deviation with a clear meaning: wrong line ends, a
    /// missing end marker, a line that starts with a hyphen inside a field.
    Structure,
    /// Values that must agree do not: the amounts of a batch and the
    /// amount booked, the number of transactions of a batch, the sums of an
    /// MT942, the opening balance plus the entries and the closing
    /// balance, the numbers of transactions in a status report. Every value
    /// is kept as the bank sent it, except one a status report repeats
    /// although it may occur once, which is absent.
    Inconsistent,
    /// The status of entries contradicted the part of the bank's answer
    /// the document came in ("gebuchte" or "nicht gebuchte Umsätze"
    /// [Messages C.2.1.1.1, C.2.3.1.1.1]): the part decided
    /// (`bridge::read_statements_in`, feature `kontofux-fints`).
    StatusFromSlot,
    /// An item could not be read and is missing from the result; the value
    /// it belongs to records it ([`Unreadable`]).
    Unreadable,
}

impl DiagnosticKind {
    /// How much a deviation of this kind costs the caller.
    pub fn severity(self) -> Severity {
        match self {
            Self::UnknownCode | Self::Charset | Self::Structure => Severity::Notice,
            Self::UnknownField
            | Self::InvalidDate
            | Self::InvalidAmount
            | Self::InvalidNumber
            | Self::InvalidAccount
            | Self::MissingField
            | Self::Inconsistent
            | Self::StatusFromSlot => Severity::Value,
            Self::Unreadable => Severity::Item,
        }
    }
}

/// One thing a reader noticed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Diagnostic {
    /// What it is.
    pub kind: DiagnosticKind,
    /// Where it is.
    pub location: Location,
}

/// An item a reader could not read and left out of its result: an entry of
/// a statement, a position of a holdings statement or a transaction of a
/// securities statement. The value the item belongs to keeps the record,
/// so that its incompleteness cannot go unnoticed.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unreadable {
    /// Why it could not be read: [`DiagnosticKind::InvalidAmount`] for an
    /// amount that is not one, [`DiagnosticKind::Structure`] for parts
    /// that are not where the format has them,
    /// [`DiagnosticKind::MissingField`] for a part that is not there.
    pub reason: DiagnosticKind,
    /// Where it is.
    pub location: Location,
    content: Option<String>,
}

impl Unreadable {
    pub(crate) fn new(reason: DiagnosticKind, location: Location) -> Self {
        Self { reason, location, content: None }
    }

    /// What the bank sent for the item, so that a person can look at it: of
    /// an MT940 entry the content of its `:61:` and `:86:`, one line each; of
    /// a camt entry its `Ntry` as XML, without the content of the elements
    /// for card data (the number is masked), of `PrePdAcct` and of
    /// `SplmtryData`; free texts are as the bank sent them. At most
    /// [`Limits::max_text_len`] bytes, cut off beyond. `None` for the items
    /// of securities statements.
    ///
    /// Personal data: it names people, accounts and purposes. `Debug` does
    /// not show it, and it belongs in no log.
    pub fn content(&self) -> Option<&str> {
        self.content.as_deref()
    }

    /// Adds `text` to the content on a line of its own, up to `max` bytes
    /// in all.
    pub(crate) fn add_content(&mut self, text: &str, max: usize) {
        let content = self.content.get_or_insert_with(String::new);
        if !content.is_empty() && content.len() < max {
            content.push('\n');
        }
        let room = max.saturating_sub(content.len());
        let end = (0..=room.min(text.len())).rev().find(|&end| text.is_char_boundary(end)).unwrap_or(0);
        content.push_str(text.get(..end).unwrap_or_default());
    }
}

impl fmt::Debug for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Unreadable")
            .field("reason", &self.reason)
            .field("location", &self.location)
            .field("has_content", &self.content.is_some())
            .finish()
    }
}

/// The result of reading a document: the value and what the reader noticed
/// on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Read<T> {
    /// What was read.
    pub value: T,
    /// Every deviation that was tolerated, in document order, at most
    /// [`Limits::max_diagnostics`].
    pub diagnostics: Vec<Diagnostic>,
    /// How many further deviations were noticed and not kept, beyond
    /// [`Limits::max_diagnostics`]. Beyond the bound, a diagnostic about a
    /// value or an item displaces a kept notice: the notices are the ones
    /// suppressed first.
    pub suppressed: usize,
    /// How many contradictions the document holds
    /// ([`DiagnosticKind::Inconsistent`]: balances that do not add up to the
    /// entries, sums or counts that disagree with them), counted whether
    /// their diagnostics were kept or not. A contradiction means that an
    /// entry may be missing or misread.
    pub inconsistencies: usize,
}

impl<T> Read<T> {
    /// A result without diagnostics.
    pub fn new(value: T) -> Self {
        Self { value, diagnostics: Vec::new(), suppressed: 0, inconsistencies: 0 }
    }

    /// Whether the document was read without any deviation, kept or not.
    pub fn is_clean(&self) -> bool {
        self.diagnostics.is_empty() && self.suppressed == 0
    }

    /// The highest severity among the kept diagnostics; `None` for none.
    /// Suppressed diagnostics are not known; an item that was not read is
    /// recorded in the value as well (see [`Unreadable`]).
    pub fn severity(&self) -> Option<Severity> {
        self.diagnostics.iter().map(|diagnostic| diagnostic.kind.severity()).max()
    }
}

/// Why a document could not be read at all.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadError {
    /// The document is not in the format the reader was asked to read.
    NotRecognised,
    /// The document is in a schema or version the reader does not support.
    /// The name is the one found in the document.
    UnsupportedSchema(String),
    /// The XML declaration names an encoding other than UTF-8, the only one
    /// the readers decode. The name is the one found in the document.
    UnsupportedEncoding(String),
    /// The document exceeds a bound of [`Limits`].
    TooLarge(LimitKind),
    /// The document is damaged beyond what a reader may tolerate: not
    /// well-formed, cut off, or without the parts that give the rest its
    /// meaning.
    Malformed(Location),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRecognised => f.write_str("the document is not in the expected format"),
            Self::UnsupportedSchema(name) => write!(f, "unsupported schema {name}"),
            Self::UnsupportedEncoding(name) => write!(f, "unsupported encoding {name}"),
            Self::TooLarge(kind) => write!(f, "the document exceeds a limit ({kind:?})"),
            Self::Malformed(location) => write!(f, "the document is malformed at {location}"),
        }
    }
}

impl std::error::Error for ReadError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_documented_ones() {
        let limits = Limits::default();
        assert_eq!((limits.max_len, limits.max_statements, limits.max_entries), (64 << 20, 10_000, 1_000_000));
        assert_eq!((limits.max_text_len, limits.max_depth, limits.max_diagnostics), (64 << 10, 64, 1_000));
        assert_eq!(limits.max_nodes, 100_000);
    }

    #[test]
    fn a_clean_read_has_no_diagnostics_kept_or_suppressed() {
        let mut read = Read::new(3);
        assert!(read.is_clean() && read.severity().is_none());
        read.suppressed = 1;
        assert!(!read.is_clean());
        read.suppressed = 0;
        let location = Location::new(Some(7), ":86:");
        read.diagnostics.push(Diagnostic { kind: DiagnosticKind::UnknownField, location });
        assert!(!read.is_clean());
    }

    #[test]
    fn only_a_missing_item_has_the_highest_severity() {
        let mut read = Read::new(());
        for kind in [DiagnosticKind::Structure, DiagnosticKind::InvalidDate] {
            read.diagnostics.push(Diagnostic { kind, location: Location::default() });
        }
        assert_eq!(read.severity(), Some(Severity::Value));
        assert_eq!(DiagnosticKind::Unreadable.severity(), Severity::Item);
        assert_eq!(DiagnosticKind::Charset.severity(), Severity::Notice);
        assert_eq!(DiagnosticKind::Inconsistent.severity(), Severity::Value);
    }

    #[test]
    fn the_content_of_an_unreadable_item_is_bounded_and_not_printed() {
        let mut item = Unreadable::new(DiagnosticKind::InvalidAmount, Location::new(Some(7), ":61:"));
        assert_eq!(item.content(), None);
        item.add_content("Erika", 9);
        item.add_content("Mü\u{20ac}", 9);
        // The euro sign has three bytes and no room left.
        assert_eq!(item.content(), Some("Erika\nMü"));
        item.add_content("more", 9);
        assert_eq!(item.content(), Some("Erika\nMü"));
        assert!(!format!("{item:?}").contains("Erika"));
    }

    #[test]
    fn errors_say_what_is_wrong_and_where() {
        assert_eq!(
            ReadError::UnsupportedSchema("camt.052.001.99".into()).to_string(),
            "unsupported schema camt.052.001.99"
        );
        let malformed = ReadError::Malformed(Location::new(Some(12), ":20:"));
        assert_eq!(malformed.to_string(), "the document is malformed at :20: (line 12)");
        assert_eq!(ReadError::UnsupportedEncoding("ISO-8859-1".into()).to_string(), "unsupported encoding ISO-8859-1");
        let character = crate::charset::check("ä").unwrap_err();
        let error = WriteError::InvalidCharacter { field: "Nm", character };
        assert_eq!(error.to_string(), "Nm: character 'ä' at position 0 is not allowed");
        assert_eq!(WriteError::Length { field: "Ustrd", max: 140 }.to_string(), "Ustrd must have 1 to 140 characters");
    }
}
