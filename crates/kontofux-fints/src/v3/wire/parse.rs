//! The tolerant, bounded, single-pass parser of Formals H.1.

use std::borrow::Cow;

use super::{Entry, RawMessage, RawValue, SegmentHead, Token, WireError, is_syntax_character, reserve_erasing};
use crate::compat::{Deviation, DeviationKind, Deviations, Location};
use crate::limits::{LimitExceeded, LimitKind, Limits};
use crate::types::{ElementRef, SegmentId};

/// Parses one message: a sequence of segments, each ending with `'`.
///
/// `input` is untrusted. The parser never panics on it, is linear in its
/// length and allocates within `limits`. Accepted deviations from the
/// standard are appended to `deviations`; whether a deviation is accepted is
/// decided by the layers above, which know the conformance mode.
///
/// - Escapes are removed from text values; binary values (`@len@`) are
///   taken as they are and may contain any byte (Formals H.1.3, H.1.4).
/// - Truncated and untruncated optional elements are equivalent (H.1.5).
/// - An unescaped `@` inside a text value, and an unescaped `?` before a
///   character that is no syntax character, are taken literally and
///   reported as [`DeviationKind::UnescapedCharacter`].
/// - Every byte is accounted for: the segments' spans are contiguous from
///   the first byte, and only ASCII white space may follow the last segment
///   ([`RawMessage::trailing`], reported as [`DeviationKind::TrailingBytes`]).
/// - Refused with [`WireError::Syntax`]: empty input, an unterminated
///   segment, an escape character at the end of the input, a binary length
///   that is not a decimal number or reaches beyond the input, binary data
///   not followed by a separator, a malformed segment head (identifier,
///   number >= 1, version, optional reference >= 1, each `num ..3`, Formals
///   B.5.1), more than 65 535 elements or group elements in one segment.
/// - Refused with [`WireError::Limit`]: input longer than
///   [`Limits::max_message_len`], more segments than
///   [`Limits::max_segments`], more values (non-empty data elements and
///   group elements) than [`Limits::max_elements`], binary data longer than
///   [`Limits::max_binary_len`].
pub fn parse<'a>(input: &'a [u8], limits: &Limits, deviations: &mut Deviations) -> Result<RawMessage<'a>, WireError> {
    if input.len() > limits.max_message_len {
        return Err(exceeded(LimitKind::MessageLen, limits.max_message_len));
    }
    if input.is_empty() {
        return Err(WireError::Syntax { offset: 0 });
    }
    let mut parser = Parser { input, pos: 0, limits, deviations, entries: Vec::new(), tokens: Vec::new() };
    loop {
        parser.segment()?;
        let rest = input.get(parser.pos..).unwrap_or_default();
        if rest.is_empty() {
            break;
        }
        if rest.iter().all(u8::is_ascii_whitespace) {
            parser.deviations.push(Deviation::new(DeviationKind::TrailingBytes, Location::default()))?;
            break;
        }
    }
    let end = parser.pos;
    Ok(RawMessage { input, entries: parser.entries, tokens: parser.tokens, end })
}

fn exceeded(kind: LimitKind, max: usize) -> WireError {
    WireError::Limit(LimitExceeded::new(kind, u64::try_from(max).unwrap_or(u64::MAX)))
}

/// What ended a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delimiter {
    Element,
    GroupElement,
    Segment,
}

impl Delimiter {
    fn of(byte: u8) -> Option<Self> {
        match byte {
            b'+' => Some(Self::Element),
            b':' => Some(Self::GroupElement),
            b'\'' => Some(Self::Segment),
            _ => None,
        }
    }
}

struct Parser<'a, 'l, 'd> {
    input: &'a [u8],
    pos: usize,
    limits: &'l Limits,
    deviations: &'d mut Deviations,
    entries: Vec<Entry>,
    tokens: Vec<Token<'a>>,
}

impl<'a> Parser<'a, '_, '_> {
    fn syntax(&self) -> WireError {
        WireError::Syntax { offset: self.pos }
    }

    /// Parses one segment starting at `self.pos`, up to and including its
    /// terminator.
    fn segment(&mut self) -> Result<(), WireError> {
        if self.entries.len() >= self.limits.max_segments {
            return Err(exceeded(LimitKind::Segments, self.limits.max_segments));
        }
        let start = self.pos;
        let first_token = self.tokens.len();
        let (mut element, mut group_element) = (1u16, 1u16);
        let mut head = None;
        loop {
            let at = Position { head, element, group_element };
            let (value, delimiter) = self.value(&at)?;
            if let Some(value) = value {
                self.push(Token { element, group_element, value })?;
            }
            if element == 1 && delimiter != Delimiter::GroupElement {
                let values = self.tokens.get(first_token..).unwrap_or_default();
                head = Some(segment_head(values).ok_or(WireError::Syntax { offset: start })?);
            }
            match delimiter {
                Delimiter::Element => {
                    element = element.checked_add(1).ok_or_else(|| self.syntax())?;
                    group_element = 1;
                }
                Delimiter::GroupElement => {
                    group_element = group_element.checked_add(1).ok_or_else(|| self.syntax())?;
                }
                Delimiter::Segment => break,
            }
        }
        let head = head.ok_or(WireError::Syntax { offset: start })?;
        self.entries.push(Entry { head, bytes: start..self.pos, tokens: first_token..self.tokens.len() });
        Ok(())
    }

    fn push(&mut self, token: Token<'a>) -> Result<(), WireError> {
        if self.tokens.len() >= self.limits.max_elements {
            return Err(exceeded(LimitKind::Elements, self.limits.max_elements));
        }
        self.tokens.push(token);
        Ok(())
    }

    /// Reads one value and the delimiter after it; `None` for an empty one.
    fn value(&mut self, at: &Position) -> Result<(Option<RawValue<'a>>, Delimiter), WireError> {
        match self.input.get(self.pos) {
            None => Err(self.syntax()),
            Some(b'@') => self.binary(at),
            Some(_) => self.text(at),
        }
    }

    /// Binary data: `@len@` and `len` bytes, then a delimiter (H.1.4).
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "positions are within the input (each was read with `get` first), so a step of 1 cannot overflow; \
                  the length is checked"
    )]
    fn binary(&mut self, at: &Position) -> Result<(Option<RawValue<'a>>, Delimiter), WireError> {
        let marker = self.pos;
        let mut cursor = marker + 1;
        let mut len: usize = 0;
        let mut digits = 0usize;
        while let Some(&byte) = self.input.get(cursor).filter(|byte| byte.is_ascii_digit()) {
            len = len
                .checked_mul(10)
                .and_then(|len| len.checked_add(usize::try_from(char::from(byte).to_digit(10)?).ok()?))
                .ok_or_else(|| exceeded(LimitKind::BinaryLen, self.limits.max_binary_len))?;
            digits += 1;
            cursor += 1;
        }
        if digits == 0 || self.input.get(cursor) != Some(&b'@') {
            return Err(WireError::Syntax { offset: cursor });
        }
        if len > self.limits.max_binary_len {
            return Err(exceeded(LimitKind::BinaryLen, self.limits.max_binary_len));
        }
        if digits > 1 && self.input.get(marker + 1) == Some(&b'0') {
            self.deviations.push(Deviation::new(DeviationKind::NonCanonicalNumber, at.location()))?;
        }
        let data = cursor + 1;
        let end = data.checked_add(len).ok_or(WireError::Syntax { offset: marker })?;
        let bytes = self.input.get(data..end).ok_or(WireError::Syntax { offset: marker })?;
        self.pos = end;
        let delimiter =
            self.input.get(end).copied().and_then(Delimiter::of).ok_or(WireError::Syntax { offset: end })?;
        self.pos = end + 1;
        Ok((Some(RawValue::Binary(bytes)), delimiter))
    }

    /// A text value up to the next unescaped delimiter, escapes removed
    /// (H.1.3). Borrowed from the input unless an escape occurred.
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "positions are within the input (each was read with `get` first), so a step of 1 or 2 cannot overflow"
    )]
    fn text(&mut self, at: &Position) -> Result<(Option<RawValue<'a>>, Delimiter), WireError> {
        let start = self.pos;
        let mut owned: Option<Vec<u8>> = None;
        let mut reported = false;
        let delimiter = loop {
            let byte = *self.input.get(self.pos).ok_or_else(|| self.syntax())?;
            if let Some(delimiter) = Delimiter::of(byte) {
                break delimiter;
            }
            match byte {
                b'?' => match self.input.get(self.pos + 1) {
                    None => return Err(self.syntax()),
                    Some(&next) if is_syntax_character(next) => {
                        let unescaped =
                            owned.get_or_insert_with(|| self.input.get(start..self.pos).unwrap_or_default().to_vec());
                        push_erasing(unescaped, next);
                        self.pos += 2;
                        continue;
                    }
                    Some(_) => self.unescaped(at, &mut reported)?,
                },
                b'@' => self.unescaped(at, &mut reported)?,
                _ => {}
            }
            if let Some(unescaped) = owned.as_mut() {
                push_erasing(unescaped, byte);
            }
            self.pos += 1;
        };
        let raw = self.input.get(start..self.pos).unwrap_or_default();
        self.pos += 1;
        let value = match owned {
            Some(unescaped) => Some(RawValue::Text(Cow::Owned(unescaped))),
            None if raw.is_empty() => None,
            None => Some(RawValue::Text(Cow::Borrowed(raw))),
        };
        Ok((value, delimiter))
    }

    /// Records a syntax character that should have been escaped but cannot
    /// be misread, once per value: the count stays bounded by the number of
    /// values.
    fn unescaped(&mut self, at: &Position, reported: &mut bool) -> Result<(), WireError> {
        if std::mem::replace(reported, true) {
            return Ok(());
        }
        Ok(self.deviations.push(Deviation::new(DeviationKind::UnescapedCharacter, at.location()))?)
    }
}

/// Appends to an unescaped text value, which may be a PIN or TAN: a buffer
/// that has to grow is erased before it is freed (the value itself is
/// erased when it is dropped, see [`RawValue`]).
fn push_erasing(bytes: &mut Vec<u8>, byte: u8) {
    reserve_erasing(bytes, 1);
    bytes.push(byte);
}

/// Where a value stands, for the location of a deviation.
struct Position {
    head: Option<SegmentHead>,
    element: u16,
    group_element: u16,
}

impl Position {
    /// The place of the value, for a deviation.
    fn location(&self) -> Location {
        Location {
            segment: self.head.map(|head| head.id),
            number: self.head.map(|head| head.number),
            element: Some(ElementRef { element: self.element, group_element: Some(self.group_element) }),
        }
    }
}

/// Validates the values of data element 1: identifier, number, version and
/// an optional reference, all text (Formals B.5.1, G "Segmentkopf").
fn segment_head(values: &[Token<'_>]) -> Option<SegmentHead> {
    let text = |group_element: u16| match values.iter().find(|token| token.group_element == group_element) {
        Some(Token { value: RawValue::Text(bytes), .. }) => Some(bytes.as_ref()),
        _ => None,
    };
    if values.iter().any(|token| token.element != 1 || token.group_element > 4) {
        return None;
    }
    if values.len() != 3 && values.len() != 4 {
        return None;
    }
    let id = SegmentId::new(std::str::from_utf8(text(1)?).ok()?).ok()?;
    let number = head_number(text(2)?).filter(|number| *number >= 1)?;
    let version = head_number(text(3)?)?;
    let reference = match values.len() {
        4 => Some(head_number(text(4)?).filter(|reference| *reference >= 1)?),
        _ => None,
    };
    Some(SegmentHead { id, number, version, reference })
}

/// `num ..3`: one to three digits without a leading zero.
fn head_number(bytes: &[u8]) -> Option<u16> {
    if bytes.is_empty() || bytes.len() > 3 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes.first() == Some(&b'0') {
        return None;
    }
    bytes.iter().try_fold(0u16, |number, digit| {
        number.checked_mul(10)?.checked_add(u16::try_from(char::from(*digit).to_digit(10)?).ok()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_default(input: &[u8]) -> Result<(RawMessage<'_>, Vec<Deviation>), WireError> {
        let mut deviations = Deviations::new();
        parse(input, &Limits::default(), &mut deviations).map(|message| (message, deviations.into_vec()))
    }

    #[test]
    fn text_without_escapes_is_borrowed() {
        let (message, _) = parse_default(b"HKXYZ:1:1+abc+a?+b'").unwrap();
        let segment = message.segment(0).unwrap();
        assert!(matches!(segment.de(2), Some(RawValue::Text(Cow::Borrowed(b"abc")))));
        assert!(matches!(segment.de(3), Some(RawValue::Text(Cow::Owned(_)))));
    }

    #[test]
    fn a_deviation_names_its_segment_and_position() {
        let (_, deviations) = parse_default(b"HKXYZ:7:1+a:b@c'").unwrap();
        let location = deviations[0].location();
        assert_eq!((location.segment, location.number), (Some(SegmentId::from_static("HKXYZ")), Some(7)));
        assert_eq!(location.element, Some(ElementRef { element: 2, group_element: Some(2) }));
    }

    #[test]
    fn an_escape_after_an_unescaped_question_mark_still_unescapes() {
        let (message, deviations) = parse_default(b"HKXYZ:1:1+a? b?+c'").unwrap();
        assert_eq!(message.segment(0).unwrap().de(2).map(RawValue::as_bytes), Some(&b"a? b+c"[..]));
        assert_eq!(deviations.len(), 1);
    }

    #[test]
    fn head_numbers_have_no_leading_zero() {
        assert_eq!(head_number(b"998"), Some(998));
        assert_eq!(head_number(b"0"), Some(0));
        assert_eq!(head_number(b"01"), None);
        assert_eq!(head_number(b""), None);
    }

    #[test]
    fn too_many_elements_in_one_segment_are_refused() {
        let input = [b"HKXYZ:1:1".as_slice(), &[b'+'; 65_535], b"x'"].concat();
        assert!(matches!(parse_default(&input), Err(WireError::Syntax { .. })));
    }

    #[test]
    fn the_input_length_is_checked_first() {
        let limits = Limits { max_message_len: 3, ..Limits::default() };
        let result = parse(b"HKXYZ", &limits, &mut Deviations::new());
        assert!(matches!(result, Err(WireError::Limit(limit)) if limit.kind() == LimitKind::MessageLen));
    }
}
