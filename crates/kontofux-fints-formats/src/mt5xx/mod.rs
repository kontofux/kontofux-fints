//! What the readers of the securities messages share (MT 535, MT 536,
//! MT 513, MT 515 and the copy of an MT 502): the ISO 15022 structure of
//! their messages on top of the SWIFT syntax of [`crate::swift`], that is
//! blocks ([`block`]), fields with a qualifier ([`Item`]), the values they
//! carry ([`values`], [`security`]) and the sequences several messages
//! have in common ([`general`], [`trade`]).
//!
//! The rules are those of FinTS 4.1 "Messages – Finanzdatenformate"
//! (2014-01-20), chapter C, cited as `[Datenformate C]`.

pub(crate) mod attributes;
pub(crate) mod block;
pub(crate) mod general;
pub(crate) mod security;
pub(crate) mod trade;
pub(crate) mod values;

use self::block::Block;
use self::values::QuantityProblem;
use crate::diag::{DiagnosticKind, Limits, Location, Read, ReadError, Recorder, Unreadable};
use crate::securities::{Quantity, Timestamp};
use crate::swift::lexer::Field;
use crate::swift::lexer::MessageStart;
use crate::swift::text::is_allowed;
use crate::swift::{self, Encoding, EntryCount};

/// Reads every message of an MT 5xx document as a tree of blocks and
/// hands it to `each`, bounded by `limits`. Characters outside the
/// character set are reported per field ("das empfangende System sollte …
/// keine Aufträge ablehnen" [Datenformate C]).
pub(crate) fn read<T>(
    document: &[u8],
    encoding: Encoding,
    limits: &Limits,
    mut each: impl FnMut(&Block<'_>, &mut Context<'_>) -> Result<T, ReadError>,
) -> Result<Read<Vec<T>>, ReadError> {
    let mut entries = EntryCount::new(limits);
    swift::read(document, encoding, limits, START, |message, recorder| {
        for field in &message.fields {
            if field.lines.iter().any(|line| !line.chars().all(is_allowed)) {
                recorder.report(DiagnosticKind::Charset, Some(field.line), field.tag);
            }
        }
        let root = block::blocks(message.fields, limits.max_depth)?;
        let mut context = Context { recorder, entries: &mut entries, unreadable: Vec::new() };
        for field in &root.fields {
            context.unknown(&Item::of(field));
        }
        each(&root, &mut context)
    })
}

/// A message starts with its sequence A, `:16R:GENL` [Datenformate C.1 to
/// C.5]: where the end marker of the one before is missing, the next
/// `:16R:GENL` ends it.
/// After it comes the page number `:28E:` or the reference `:20C::SEME`.
const START: MessageStart =
    MessageStart { starts: |tag, rest| tag == ":16R:" && rest.trim_end() == "GENL", second: &[":28E:", ":20C:"] };

/// The error for a document whose `field` is missing or broken beyond
/// tolerance.
pub(crate) fn malformed(field: impl Into<String>, line: u32) -> ReadError {
    ReadError::Malformed(Location::new(Some(line), field))
}

/// What a reader of one message works with: the diagnostics of the
/// document and the count of its entries.
#[derive(Debug)]
pub(crate) struct Context<'r> {
    recorder: &'r mut Recorder,
    entries: &'r mut EntryCount,
    /// The items of the message that could not be read.
    unreadable: Vec<Unreadable>,
}

impl Context<'_> {
    /// Records an item (a position, a transaction) that could not be read
    /// for `reason` and is left out; the statement keeps the record.
    pub fn unreadable(&mut self, reason: DiagnosticKind, line: u32, field: impl Into<String>) {
        let unreadable = self.recorder.unreadable(reason, Some(line), field);
        self.unreadable.push(unreadable);
    }

    /// The items of the message that could not be read, for its statement.
    pub fn take_unreadable(&mut self) -> Vec<Unreadable> {
        std::mem::take(&mut self.unreadable)
    }

    /// Records that `kind` was noticed at `field` on `line`.
    pub fn report(&mut self, kind: DiagnosticKind, line: u32, field: impl Into<String>) {
        self.recorder.report(kind, Some(line), field);
    }

    /// Records that `kind` was noticed at `item`.
    pub fn report_at(&mut self, kind: DiagnosticKind, item: &Item<'_, '_>) {
        self.report(kind, item.line, item.location());
    }

    /// Records a field the reader does not know; its content is not used.
    pub fn unknown(&mut self, item: &Item<'_, '_>) {
        self.report_at(DiagnosticKind::UnknownField, item);
    }

    /// Records a block the reader does not know; nothing in it is used.
    pub fn unknown_block(&mut self, block: &Block<'_>) {
        self.report(DiagnosticKind::UnknownField, block.line, block.location());
    }

    /// A date of option A or C (`:98a:`); reported where it is none.
    pub fn timestamp(&mut self, item: &Item<'_, '_>) -> Option<Timestamp> {
        let read = values::timestamp(item.value);
        if read.is_none() {
            self.report_at(DiagnosticKind::InvalidDate, item);
        }
        read
    }

    /// A quantity (`:93a:`, `:36B:`); reported where it cannot be read.
    pub fn quantity(&mut self, item: &Item<'_, '_>) -> Option<Quantity> {
        match values::quantity(item.value) {
            Ok(quantity) => Some(quantity),
            Err(QuantityProblem::Kind) => {
                self.report_at(DiagnosticKind::UnknownCode, item);
                None
            }
            Err(QuantityProblem::Amount) => {
                self.report_at(DiagnosticKind::InvalidAmount, item);
                None
            }
        }
    }

    /// `value` read with `read`, reported as not a number where it fails:
    /// amounts (`:19A:`), day counts (`:99A:`), rates (`:92a:`).
    pub fn number<T>(&mut self, item: &Item<'_, '_>, read: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        let value = read(item.value);
        if value.is_none() {
            self.report_at(DiagnosticKind::InvalidAmount, item);
        }
        value
    }

    /// Counts one entry; [`ReadError::TooLarge`] beyond the limit.
    pub fn entry(&mut self) -> Result<(), ReadError> {
        self.entries.add()
    }
}

/// One field of an MT 5xx message, split into the parts of its generic
/// form `:QUAL/ISSUER/value` where it has that form (`:98A::STAT//19990529`,
/// `:94B::TRAD/ZEKR/FREE`); a field of another form (`:35B:`, `:28E:`,
/// `:23G:`) has no qualifier and its first line as value.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Item<'f, 'a> {
    /// The field.
    pub field: &'f Field<'a>,
    /// The tag with its colons: `:98A:`.
    pub tag: &'a str,
    /// The qualifier, four characters: `STAT`; empty without one.
    pub qualifier: &'a str,
    /// The data source scheme ("Sender-Code"): `ZEKR`, `DEBL`; mostly empty.
    pub issuer: &'a str,
    /// The rest of the first line, without trailing blanks.
    pub value: &'a str,
    /// The line the field starts on.
    pub line: u32,
}

impl<'f, 'a> Item<'f, 'a> {
    /// The parts of `field`.
    pub fn of(field: &'f Field<'a>) -> Self {
        let first = field.first().trim_end();
        let generic = first.strip_prefix(':').and_then(|rest| {
            let (qualifier, rest) = rest.split_once('/')?;
            let (issuer, value) = rest.split_once('/')?;
            Some((qualifier, issuer, value))
        });
        let (qualifier, issuer, value) = generic.unwrap_or(("", "", first));
        Self { field, tag: field.tag, qualifier, issuer, value, line: field.line }
    }

    /// The field for a diagnostic: tag and qualifier, `:93C::PEND`, or the
    /// tag alone.
    pub fn location(&self) -> String {
        if self.qualifier.is_empty() { self.tag.to_owned() } else { format!("{}:{}", self.tag, self.qualifier) }
    }

    /// The option letter of the tag: `A` of `:98A:`.
    pub fn option(&self) -> Option<char> {
        self.tag.chars().nth(3).filter(char::is_ascii_uppercase)
    }

    /// The lines of the content: the value, then each further line of the
    /// field, without trailing blanks.
    pub fn lines(&self) -> impl Iterator<Item = &'a str> {
        std::iter::once(self.value).chain(self.field.lines.iter().skip(1).map(|line| line.trim_end()))
    }

    /// The lines of a free text, without empty ones.
    pub fn text(&self) -> Vec<String> {
        self.lines().filter(|line| !line.trim().is_empty()).map(str::to_owned).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item<'f>(field: &'f Field<'static>) -> Item<'f, 'static> {
        Item::of(field)
    }

    fn field(tag: &'static str, lines: Vec<&'static str>) -> Field<'static> {
        Field { tag, line: 3, len: 0, lines }
    }

    #[test]
    fn a_generic_field_has_a_qualifier_an_issuer_and_a_value() {
        let date = field(":98A:", vec![":STAT//19990529"]);
        let date = item(&date);
        assert_eq!((date.qualifier, date.issuer, date.value), ("STAT", "", "19990529"));
        assert_eq!((date.location(), date.option()), (":98A::STAT".to_owned(), Some('A')));
        let venue = field(":94B:", vec![":TRAD/ZEKR/FREE/XFRA"]);
        let venue = item(&venue);
        assert_eq!((venue.qualifier, venue.issuer, venue.value), ("TRAD", "ZEKR", "FREE/XFRA"));
    }

    #[test]
    fn other_fields_have_their_first_line_as_value() {
        let security = field(":35B:", vec!["ISIN DE0123456789", "/DE/123456 ", "Mustermann AG"]);
        let security = item(&security);
        assert_eq!(
            (security.qualifier, security.value, security.location()),
            ("", "ISIN DE0123456789", ":35B:".into())
        );
        assert_eq!(security.lines().collect::<Vec<_>>(), ["ISIN DE0123456789", "/DE/123456", "Mustermann AG"]);
        let function = field(":23G:", vec![":NEWM"]);
        assert_eq!(item(&function).value, ":NEWM");
        let tag = field(":28E:", vec!["1/ONLY"]);
        assert_eq!((item(&tag).value, item(&tag).option()), ("1/ONLY", Some('E')));
    }

    #[test]
    fn a_free_text_leaves_out_empty_lines() {
        let narrative = field(":70E:", vec![":TRDE//Kauf", "", "Ordernummer 1"]);
        assert_eq!(item(&narrative).text(), ["Kauf", "Ordernummer 1"]);
    }

    #[test]
    fn a_message_starts_with_its_general_sequence() {
        assert!((START.starts)(":16R:", "GENL"));
        assert!(!(START.starts)(":16R:", "FIN"));
        assert!(!(START.starts)(":20C:", ":SEME//NONREF"));
    }
}
