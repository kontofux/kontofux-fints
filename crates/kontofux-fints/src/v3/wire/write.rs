//! The strict serialiser: one canonical form (Formals H.1).

use std::fmt;

use zeroize::Zeroize;

use super::{SegmentHead, WireError, is_syntax_character};

/// Where the writer stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Between segments.
    Idle,
    /// In the head of a segment (element 1): no value can be written here.
    Head,
    /// At a position after the head.
    Body {
        /// Separators of data elements not written yet.
        elements: usize,
        /// Separators of group elements not written yet.
        group_elements: usize,
        /// Whether the current position already has its value.
        occupied: bool,
    },
}

/// The strict serialiser: the only way this crate produces wire bytes.
///
/// It emits one canonical form: the five syntax characters `+ : ' ? @` in
/// text escaped with `?` (Formals H.1.1, H.1.3), trailing empty elements and
/// group elements truncated (H.1.5), binary data as `@len@` with the length
/// in bytes (H.1.4). Separators are written lazily: an empty element only
/// costs its separator when a value follows it.
///
/// Positions follow the specification tables: [`Writer::begin_segment`]
/// writes the head, which is element 1; [`Writer::next_element`] moves to
/// the next data element and [`Writer::next_group_element`] to the next
/// element of the current group. A message that contains a PIN is erased
/// from memory by whoever owns the finished bytes.
pub struct Writer {
    bytes: Vec<u8>,
    state: State,
}

impl Default for Writer {
    fn default() -> Self {
        Self { bytes: Vec::new(), state: State::Idle }
    }
}

impl Drop for Writer {
    /// Erases what was written: a message may contain a PIN or TAN.
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}

/// Makes room for `additional` bytes in `bytes`. When the buffer has to
/// move, the old one is erased first, so that no copy of a secret is left
/// behind in freed memory.
pub(crate) fn reserve_erasing(bytes: &mut Vec<u8>, additional: usize) {
    if bytes.spare_capacity_mut().len() >= additional {
        return;
    }
    let capacity = bytes.len().saturating_add(additional).max(bytes.capacity().saturating_mul(2)).max(64);
    let mut moved = Vec::with_capacity(capacity);
    moved.extend_from_slice(bytes);
    bytes.zeroize();
    *bytes = moved;
}

impl fmt::Debug for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Writer").field("len", &self.bytes.len()).finish()
    }
}

impl Writer {
    /// An empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a segment by writing its head. A head with number 0 or
    /// reference 0, or a segment begun inside another, is
    /// [`WireError::Misuse`] (Formals B.5.1).
    pub fn begin_segment(&mut self, head: &SegmentHead) -> Result<(), WireError> {
        // `num ..3` each, numbers and references from 1 (Formals B.5.1):
        // what the parser refuses is never written.
        let in_range = |value: u16| (1..=999).contains(&value);
        if self.state != State::Idle
            || !in_range(head.number)
            || !in_range(head.version)
            || head.reference.is_some_and(|reference| !in_range(reference))
        {
            return Err(WireError::Misuse);
        }
        let mut text = format!("{}:{}:{}", head.id, head.number, head.version);
        if let Some(reference) = head.reference {
            text.push_str(&format!(":{reference}"));
        }
        self.extend(text.as_bytes());
        self.state = State::Head;
        Ok(())
    }

    /// Moves to the next data element of the current segment.
    pub fn next_element(&mut self) -> Result<(), WireError> {
        let elements = match self.state {
            State::Idle => return Err(WireError::Misuse),
            State::Head => 1,
            State::Body { elements, .. } => elements.saturating_add(1),
        };
        self.state = State::Body { elements, group_elements: 0, occupied: false };
        Ok(())
    }

    /// Moves to the next element of the current data element group.
    pub fn next_group_element(&mut self) -> Result<(), WireError> {
        match self.state {
            State::Body { elements, group_elements, .. } => {
                let group_elements = group_elements.saturating_add(1);
                self.state = State::Body { elements, group_elements, occupied: false };
                Ok(())
            }
            State::Idle | State::Head => Err(WireError::Misuse),
        }
    }

    /// Writes a text value at the current position, escaping syntax
    /// characters. `value` is ISO 8859-1; an empty value writes nothing (an
    /// empty element is an absent one, Formals H.1.5). A second value at the
    /// same position, or a value in the head, is [`WireError::Misuse`].
    pub fn text(&mut self, value: &[u8]) -> Result<(), WireError> {
        self.occupy()?;
        if value.is_empty() {
            return Ok(());
        }
        self.flush();
        reserve_erasing(&mut self.bytes, value.len().saturating_mul(2));
        for &byte in value {
            if is_syntax_character(byte) {
                self.bytes.push(b'?');
            }
            self.bytes.push(byte);
        }
        Ok(())
    }

    /// Writes binary data at the current position, with its length prefix.
    /// Empty data is written as `@0@`: a present value without bytes.
    pub fn binary(&mut self, value: &[u8]) -> Result<(), WireError> {
        self.occupy()?;
        self.flush();
        self.extend(format!("@{}@", value.len()).as_bytes());
        self.extend(value);
        Ok(())
    }

    /// Ends the current segment; empty positions at its end are dropped.
    pub fn end_segment(&mut self) -> Result<(), WireError> {
        if self.state == State::Idle {
            return Err(WireError::Misuse);
        }
        self.extend(b"'");
        self.state = State::Idle;
        Ok(())
    }

    /// Appends segments that are already in canonical form, for example
    /// those a message builder collected. Only between segments.
    pub(crate) fn raw_segments(&mut self, segments: &[u8]) -> Result<(), WireError> {
        if self.state != State::Idle {
            return Err(WireError::Misuse);
        }
        self.extend(segments);
        Ok(())
    }

    /// The number of bytes written so far.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether nothing was written yet.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The bytes written so far, still owned (and erased) by the writer.
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The bytes written.
    pub fn into_bytes(mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }

    fn extend(&mut self, bytes: &[u8]) {
        reserve_erasing(&mut self.bytes, bytes.len());
        self.bytes.extend_from_slice(bytes);
    }

    /// Marks the current position as written, refusing a second value and
    /// any value outside a body position.
    fn occupy(&mut self) -> Result<(), WireError> {
        match &mut self.state {
            State::Body { occupied, .. } if !*occupied => {
                *occupied = true;
                Ok(())
            }
            _ => Err(WireError::Misuse),
        }
    }

    /// Writes the separators that lead to the current position.
    fn flush(&mut self) {
        if let State::Body { elements, group_elements, occupied } = self.state {
            reserve_erasing(&mut self.bytes, elements.saturating_add(group_elements));
            self.bytes.extend(std::iter::repeat_n(b'+', elements));
            self.bytes.extend(std::iter::repeat_n(b':', group_elements));
            self.state = State::Body { elements: 0, group_elements: 0, occupied };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SegmentId;

    fn head(number: u16, reference: Option<u16>) -> SegmentHead {
        SegmentHead { id: SegmentId::from_static("HKXYZ"), number, version: 1, reference }
    }

    #[test]
    fn a_head_with_number_or_reference_zero_is_misuse() {
        assert_eq!(Writer::new().begin_segment(&head(0, None)), Err(WireError::Misuse));
        assert_eq!(Writer::new().begin_segment(&head(1, Some(0))), Err(WireError::Misuse));
    }

    #[test]
    fn separators_after_a_group_are_reset_for_the_next_element() {
        let mut writer = Writer::new();
        writer.begin_segment(&head(1, None)).unwrap();
        writer.next_element().unwrap();
        writer.text(b"a").unwrap();
        writer.next_group_element().unwrap();
        writer.next_group_element().unwrap();
        writer.next_element().unwrap();
        writer.text(b"b").unwrap();
        writer.end_segment().unwrap();
        assert_eq!(writer.into_bytes(), b"HKXYZ:1:1+a+b'");
    }

    #[test]
    fn an_empty_binary_value_is_written() {
        let mut writer = Writer::new();
        writer.begin_segment(&head(2, Some(3))).unwrap();
        writer.next_element().unwrap();
        writer.binary(b"").unwrap();
        writer.end_segment().unwrap();
        assert_eq!(writer.into_bytes(), b"HKXYZ:2:1:3+@0@'");
    }
}
