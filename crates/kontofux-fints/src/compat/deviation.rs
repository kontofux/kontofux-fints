//! Deviations: the enumerated ways in which received data may differ from
//! the standard and still be understood (docs/ARCHITECTURE.md §14.1).

use std::fmt;

use crate::limits::{LimitExceeded, LimitKind, Limits};
use crate::types::{ElementRef, SegmentId};

/// The enumerated ways in which received data may differ from the standard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DeviationKind {
    /// The size in the message head differs from the actual size.
    MessageSizeMismatch,
    /// Segment numbers are not consecutive.
    SegmentNumberGap,
    /// A segment that answers a customer segment carries no reference to it
    /// ("Bezugssegment", Formals B.7.3): a return-code segment, read as
    /// about the whole message, or a data segment, read as the answer to
    /// the one business transaction of the request. Also a data segment
    /// that refers to a segment the request does not have (an earlier
    /// message's), where none refers to the request.
    MissingReferenceSegment,
    /// A data element is longer than its definition allows.
    LengthExceeded,
    /// A character outside the character set of the element's format
    /// (Formals B.1): in text a control character, or a byte 0x80 to 0x9F,
    /// which banks send as Windows-1252 (`€`, typographic quotes); the text
    /// is kept, line breaks and tabs as they are, the bytes 0x80 to 0x9F as
    /// their Windows-1252 characters, any other control character as
    /// U+FFFD. In an IBAN or BIC a lower-case letter or a blank, read as
    /// the identifier they spell.
    InvalidCharacter,
    /// Text encoded as UTF-8 instead of ISO 8859-1.
    Utf8InText,
    /// Bytes after the message end.
    TrailingBytes,
    /// A known segment that could not be decoded. It is kept raw.
    UndecodableSegment,
    /// A code value outside the list of its element: a value a later
    /// version of the standard or the bank added. Read as the list's
    /// `Other` variant, which the library never writes.
    UnknownCodeValue,
    /// A numeric code of a list written with leading zeros up to its
    /// maximum length (`01` for `1` in a `code ..2`): the list's codes have
    /// none [Messages D "Wertpapierorderstatus"], but the padded form cannot
    /// mean another value. Read as the code it pads.
    PaddedCode,
    /// A syntax character that should have been escaped but cannot be
    /// misread: `@` inside a text value (Formals H.1.3 asks to escape it, a
    /// binary value can only start an element). Taken literally; reported
    /// once per value.
    UnescapedCharacter,
    /// A repeated element was sent with fewer positions than its maximum
    /// number of repetitions, the next element following directly (Formals
    /// H.1.2 keeps every position of a repetition). Accepted where the table
    /// allows it and the rest of the segment reads; the location is the
    /// position where the repetitions end.
    CompressedRepetition,
    /// A mandatory element is absent where the specification's own rules
    /// call it optional, contradicting its table (HISSP's "Sicherheitsdatum
    /// und -uhrzeit", HBCI B.6.1.5: status `M`, "Enthält optional Datum und
    /// Uhrzeit"), or a return code without its text (Formals G). Read as
    /// absent.
    MissingMandatory,
    /// A conditional rule of the specification (status `C`, a value
    /// restriction) that the bank's data breaks without making it
    /// unusable, for example an IBAN without BIC in a `kti` [Messages
    /// B.3.2]. Read as sent.
    RuleViolated,
    /// One entry of a repeated list in the bank's data could not be read
    /// (one TAN method of `HITANS`, one account of `HISPA`); it is left out
    /// and the other entries are read. Where the entry was data the
    /// application asked for, the reply is also marked incomplete
    /// ([`Diagnostic::Incomplete`](crate::feedback::Diagnostic::Incomplete)).
    UnreadableEntry,
    /// A number in a form its format does not use but whose value is
    /// unambiguous: a binary length with leading zeros (`@007@`), or a zero
    /// amount in exponent form (`0E-9`; Deutsche Bank, zero balance,
    /// libfintx `FinTsClientMessageParsing.cs`). Read as its
    /// value.
    NonCanonicalNumber,
}

/// Where in a message something was observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Location {
    pub(crate) segment: Option<SegmentId>,
    pub(crate) number: Option<u16>,
    pub(crate) element: Option<ElementRef>,
}

impl Location {
    /// The segment `id` with `number` in its message.
    pub fn segment(id: SegmentId, number: u16) -> Self {
        Self { segment: Some(id), number: Some(number), element: None }
    }

    /// The same place, narrowed to one data element.
    #[must_use]
    pub fn at(mut self, element: ElementRef) -> Self {
        self.element = Some(element);
        self
    }

    /// The kind of the segment, if known.
    pub fn segment_id(&self) -> Option<SegmentId> {
        self.segment
    }

    /// The number of the segment in its message, if known.
    pub fn number(&self) -> Option<u16> {
        self.number
    }

    /// The data element in the segment, if the observation is that precise.
    pub fn element(&self) -> Option<ElementRef> {
        self.element
    }
}

/// One accepted difference between received data and the standard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deviation {
    kind: DeviationKind,
    location: Location,
}

impl Deviation {
    /// Describes a deviation of `kind` at `location`.
    pub fn new(kind: DeviationKind, location: Location) -> Self {
        Self { kind, location }
    }

    /// What differed.
    pub fn kind(&self) -> DeviationKind {
        self.kind
    }

    /// Where it was observed.
    pub fn location(&self) -> Location {
        self.location
    }
}

impl fmt::Display for Deviation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.kind)?;
        if let Some(segment) = self.location.segment {
            write!(f, " in {segment}")?;
        }
        if let Some(number) = self.location.number {
            write!(f, " (segment {number})")?;
        }
        Ok(())
    }
}

/// **Unstable:** not covered by semver (docs/API.md §2).
///
/// Collects the deviations found while decoding one message, at most
/// [`Limits::max_deviations`] of them: one more is
/// [`LimitKind::Deviations`], so that a hostile answer cannot make the list
/// grow with its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deviations {
    items: Vec<Deviation>,
    max: usize,
}

impl Default for Deviations {
    fn default() -> Self {
        Self::within(&Limits::default())
    }
}

impl Deviations {
    /// An empty collection bounded by [`Limits::default`].
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty collection bounded by `limits`.
    pub fn within(limits: &Limits) -> Self {
        Self { items: Vec::new(), max: limits.max_deviations }
    }

    /// Records one deviation.
    ///
    /// # Errors
    ///
    /// [`LimitKind::Deviations`] beyond the bound; nothing is recorded then.
    pub fn push(&mut self, deviation: Deviation) -> Result<(), LimitExceeded> {
        if self.items.len() >= self.max {
            return Err(LimitExceeded::new(LimitKind::Deviations, u64::try_from(self.max).unwrap_or(u64::MAX)));
        }
        self.items.push(deviation);
        Ok(())
    }

    /// The deviations recorded so far, in the order found.
    pub fn as_slice(&self) -> &[Deviation] {
        &self.items
    }

    /// Whether nothing deviated.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The recorded deviations, without copying.
    pub fn into_vec(self) -> Vec<Deviation> {
        self.items
    }

    /// How many deviations are recorded, to go back to with
    /// [`Deviations::truncate`].
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    /// Forgets the deviations recorded after the first `len`: those of an
    /// attempt that was given up.
    pub(crate) fn truncate(&mut self, len: usize) {
        self.items.truncate(len);
    }
}
