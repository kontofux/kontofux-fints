//! Layer (a): the wire syntax of FinTS 3.0 and HBCI 2.2.
//!
//! The syntax is small and fully specified (Formals H.1): `+` separates
//! data elements, `:` separates the elements of a group, `'` ends a segment,
//! `?` escapes a syntax character, and `@len@` introduces `len` raw bytes.
//!
//! Contract of this layer (docs/ARCHITECTURE.md §4):
//!
//! - **Lossless.** Every segment keeps the exact bytes it came from.
//! - **Tolerant in, strict out.** [`parse`] accepts the enumerated deviations
//!   and reports each one; [`Writer`] produces exactly one canonical form.
//! - **Zero-copy.** A [`RawMessage`] borrows from the input; binary data is
//!   never copied or interpreted.
//! - **Linear and bounded.** One pass, no recursion, every count and length
//!   checked against [`Limits`](crate::limits::Limits) before anything is allocated. The bounds
//!   hold per parse: a message with an envelope is parsed twice, its frame
//!   and the envelope's content, each within the limits.
//! - **Bytes, not strings.** Text is decoded by the segment layer.

mod buf;
mod error;
mod parse;
mod write;

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

use crate::types::SegmentId;
use zeroize::Zeroize;

pub use self::buf::SegmentBuf;
pub(crate) use self::buf::single;
pub use self::error::WireError;
pub use self::parse::parse;
pub use self::write::Writer;
pub(crate) use self::write::reserve_erasing;

/// The five syntax characters (Formals H.1.1): they are escaped with `?` in
/// text values (H.1.3).
const SYNTAX_CHARACTERS: &[u8] = b"+:'?@";

/// Whether `byte` is one of the syntax characters of Formals H.1.1.
fn is_syntax_character(byte: u8) -> bool {
    SYNTAX_CHARACTERS.contains(&byte)
}

/// The head every segment starts with ("Segmentkopf", Formals B.5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentHead {
    /// The segment kind.
    pub id: SegmentId,
    /// The position of the segment in its message, starting at 1.
    pub number: u16,
    /// The version of the segment format.
    pub version: u16,
    /// In bank messages: the number of the customer segment this one answers.
    pub reference: Option<u16>,
}

/// One data element or group element as it stands in the message.
///
/// Values are the user's data, and in a customer message the PIN: `Debug`
/// prints kind and size only, here and for every type of this module. The
/// unescaped copies a [`RawMessage`] owns are erased when it is dropped.
#[derive(Clone, PartialEq, Eq)]
pub enum RawValue<'a> {
    /// A text value with escapes removed: ISO 8859-1 bytes, not yet decoded.
    /// Borrowed unless the value contained an escape.
    Text(Cow<'a, [u8]>),
    /// Binary data (`@len@…`), exactly as received.
    Binary(&'a [u8]),
}

impl RawValue<'_> {
    /// The bytes of the value.
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(bytes) => bytes,
            Self::Binary(bytes) => bytes,
        }
    }
}

impl fmt::Debug for RawValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(bytes) => write!(f, "Text({} bytes)", bytes.len()),
            Self::Binary(bytes) => write!(f, "Binary({} bytes)", bytes.len()),
        }
    }
}

/// One non-empty value and its position inside its segment.
#[derive(Debug, Clone)]
struct Token<'a> {
    element: u16,
    group_element: u16,
    value: RawValue<'a>,
}

/// A text value the parser unescaped into a buffer of its own (one that
/// contained an escape) may be a PIN or TAN of a customer message: it is
/// erased when the message index is dropped.
impl Drop for Token<'_> {
    fn drop(&mut self) {
        erase(&mut self.value);
    }
}

/// Erases a value that owns its bytes; a borrowed one belongs to the input,
/// whose owner erases it.
fn erase(value: &mut RawValue<'_>) {
    if let RawValue::Text(Cow::Owned(bytes)) = value {
        bytes.zeroize();
    }
}

impl Token<'_> {
    fn position(&self) -> (u16, u16) {
        (self.element, self.group_element)
    }
}

/// The index entry of one segment.
#[derive(Debug, Clone)]
struct Entry {
    head: SegmentHead,
    bytes: Range<usize>,
    tokens: Range<usize>,
}

/// A parsed message: an index over the input, which it borrows.
///
/// All values of all segments live in one arena in position order, so
/// parsing allocates a constant number of buffers per message, not one per
/// element (escaped text values aside, which own their unescaped bytes).
#[derive(Clone)]
pub struct RawMessage<'a> {
    input: &'a [u8],
    entries: Vec<Entry>,
    tokens: Vec<Token<'a>>,
    /// Where the last segment ends: everything after it is
    /// [`RawMessage::trailing`].
    end: usize,
}

impl fmt::Debug for RawMessage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawMessage").field("len", &self.input.len()).field("segments", &self.entries.len()).finish()
    }
}

/// One segment of a [`RawMessage`].
#[derive(Clone, Copy)]
pub struct RawSegment<'m, 'a> {
    message: &'m RawMessage<'a>,
    entry: &'m Entry,
}

impl fmt::Debug for RawSegment<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawSegment").field("head", &self.entry.head).field("len", &self.entry.bytes.len()).finish()
    }
}

impl<'a> RawMessage<'a> {
    /// The segments in message order.
    pub fn segments(&self) -> impl ExactSizeIterator<Item = RawSegment<'_, 'a>> {
        self.entries.iter().map(move |entry| RawSegment { message: self, entry })
    }

    /// The segment at zero-based position `index` in the message.
    pub fn segment(&self, index: usize) -> Option<RawSegment<'_, 'a>> {
        self.entries.get(index).map(|entry| RawSegment { message: self, entry })
    }

    /// The number of segments.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the message has no segments.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The complete input the message was parsed from.
    pub fn as_bytes(&self) -> &'a [u8] {
        self.input
    }

    /// The bytes after the terminator of the last segment, which the parser
    /// tolerated (ASCII white space, reported as
    /// [`DeviationKind::TrailingBytes`](crate::compat::DeviationKind::TrailingBytes)).
    /// Together with the segments they account for every input byte.
    pub fn trailing(&self) -> &'a [u8] {
        self.input.get(self.end..).unwrap_or_default()
    }
}

impl<'m, 'a> RawSegment<'m, 'a> {
    /// The segment head.
    pub fn head(&self) -> &'m SegmentHead {
        &self.entry.head
    }

    /// The value at one-based position `element`, if present: the data
    /// element, or for a group its first group element (whether it is a
    /// group says [`RawSegment::group_count`]). The segment head is element
    /// 1.
    pub fn de(&self, element: u16) -> Option<&'m RawValue<'a>> {
        self.ge(element, 1)
    }

    /// The group element at one-based position `group_element` of the data
    /// element group at one-based position `element`, if present.
    ///
    /// Logarithmic in the number of values of the segment.
    pub fn ge(&self, element: u16, group_element: u16) -> Option<&'m RawValue<'a>> {
        let tokens = self.tokens();
        let index = tokens.binary_search_by(|token| token.position().cmp(&(element, group_element))).ok()?;
        tokens.get(index).map(|token| &token.value)
    }

    /// The number of data elements up to the last one with a value,
    /// including the head (element 1). Truncated and untruncated forms of a
    /// segment have the same count (Formals H.1.5).
    pub fn element_count(&self) -> u16 {
        self.tokens().last().map_or(0, |token| token.element)
    }

    /// The number of group elements of data element `element` up to the
    /// last one with a value; 0 if the element is empty.
    pub fn group_count(&self, element: u16) -> u16 {
        let tokens = self.tokens();
        let end = tokens.partition_point(|token| token.element <= element);
        match end.checked_sub(1).and_then(|last| tokens.get(last)) {
            Some(token) if token.element == element => token.group_element,
            _ => 0,
        }
    }

    fn tokens(&self) -> &'m [Token<'a>] {
        self.message.tokens.get(self.entry.tokens.clone()).unwrap_or_default()
    }

    /// The exact bytes of the segment, including its terminator.
    pub fn as_bytes(&self) -> &'a [u8] {
        self.message.input.get(self.entry.bytes.clone()).unwrap_or_default()
    }

    /// An owned copy of the segment that outlives the message.
    // `&self` although the view is `Copy`: the name and receiver are the
    // tier-2 API that the test kit and tools use (clippy reports it only in
    // a build without `unstable-protocol`, where the type is not exported).
    #[allow(clippy::wrong_self_convention)]
    pub fn to_owned_segment(&self) -> SegmentBuf {
        SegmentBuf { head: self.entry.head, bytes: self.as_bytes().to_vec() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::Deviations;
    use crate::limits::Limits;

    fn message(input: &[u8]) -> RawMessage<'_> {
        parse(input, &Limits::default(), &mut Deviations::new()).unwrap()
    }

    #[test]
    fn positions_are_found_in_a_segment_with_many_values() {
        let input = b"HKXYZ:1:1+a:b:c++d+e:f'";
        let message = message(input);
        let segment = message.segment(0).unwrap();
        assert_eq!(segment.ge(2, 3).map(RawValue::as_bytes), Some(&b"c"[..]));
        assert_eq!(segment.de(3), None);
        assert_eq!(segment.ge(5, 2).map(RawValue::as_bytes), Some(&b"f"[..]));
        assert_eq!((segment.group_count(2), segment.group_count(3), segment.group_count(5)), (3, 0, 2));
        assert_eq!(segment.group_count(9), 0);
        assert_eq!(segment.element_count(), 5);
    }

    #[test]
    fn a_stored_segment_must_be_exactly_one_clean_segment() {
        let limits = Limits::default();
        let stored = SegmentBuf::new(b"HKEND:3:1+4711'".to_vec(), &limits).unwrap();
        assert_eq!(stored.head().number, 3);
        assert!(SegmentBuf::new(b"HKEND:3:1+4711'HKEND:4:1'".to_vec(), &limits).is_err());
        assert!(SegmentBuf::new(b"HKEND:3:1+a@b'".to_vec(), &limits).is_err());
        assert!(SegmentBuf::new(b"HKEND:3:1+4711' ".to_vec(), &limits).is_err());
    }

    #[test]
    fn an_unescaped_copy_is_erased_and_a_borrowed_value_left_alone() {
        // An escaped PIN (`12?+34`) is unescaped into a buffer the message
        // index owns; dropping a token erases it.
        let input = b"HNSHA:5:2+1++12?+34'";
        let message = message(input);
        let mut owned = message.segment(0).unwrap().ge(4, 1).unwrap().clone();
        assert!(matches!(owned, RawValue::Text(Cow::Owned(_))));
        erase(&mut owned);
        assert!(owned.as_bytes().is_empty());

        let mut borrowed = RawValue::Text(Cow::Borrowed(b"1234"));
        erase(&mut borrowed);
        assert_eq!(borrowed.as_bytes(), b"1234");
    }
}
