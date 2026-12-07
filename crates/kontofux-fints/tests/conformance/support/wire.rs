//! Parsing with the default limits, a structural view of raw segments and a
//! readable comparison of wire bytes.

use std::fmt::Write as _;

use kontofux_fints::compat::{Conformance, Deviation, Deviations};
use kontofux_fints::limits::Limits;
use kontofux_fints::security::{Opened, PinTan};
use kontofux_fints::v3::message::{self, Frame, Incoming, MessageError};
use kontofux_fints::v3::wire::{self, RawMessage, RawSegment, RawValue, WireError};

/// Reads a message as the engine reads a PIN/TAN answer: the frame, the
/// envelope opened without a secret [PINTAN B.9], then the segments, which
/// `read` gets with the frame. An envelope PIN/TAN cannot open is reported
/// as [`MessageError::BrokenEnvelope`].
pub fn read_message<T>(
    input: &[u8],
    limits: &Limits,
    conformance: Conformance,
    deviations: &mut Deviations,
    read: impl FnOnce(&Frame<'_>, &Incoming<'_>) -> T,
) -> Result<T, MessageError> {
    let frame = message::read_with(input, limits, conformance, deviations)?;
    let opened = match frame.is_encrypted() {
        true => Some(PinTan::open_envelope(&frame).map_err(|_| MessageError::BrokenEnvelope)?),
        false => None,
    };
    let incoming = frame.contents(opened.as_ref().map(Opened::as_bytes), limits, conformance, deviations)?;
    Ok(read(&frame, &incoming))
}

/// Parses `input` with the default limits; the deviations come along.
pub fn parse(input: &[u8]) -> Result<(RawMessage<'_>, Vec<Deviation>), WireError> {
    parse_with(input, &Limits::default())
}

/// Parses `input` with `limits`.
pub fn parse_with<'a>(input: &'a [u8], limits: &Limits) -> Result<(RawMessage<'a>, Vec<Deviation>), WireError> {
    let mut deviations = Deviations::new();
    let message = wire::parse(input, limits, &mut deviations)?;
    Ok((message, deviations.into_vec()))
}

/// Parses `input`, which must be valid and free of deviations.
pub fn parse_clean(input: &[u8]) -> RawMessage<'_> {
    let (message, deviations) = parse(input).unwrap_or_else(|error| panic!("{error}: {}", show(input)));
    assert!(deviations.is_empty(), "unexpected deviations {deviations:?} in {}", show(input));
    message
}

/// A value as the tests compare it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A text value, escapes removed.
    Text(Vec<u8>),
    /// A binary value.
    Binary(Vec<u8>),
}

impl Value {
    /// A text value from a literal.
    pub fn text(text: &str) -> Self {
        Self::Text(text.as_bytes().to_vec())
    }
}

impl From<&RawValue<'_>> for Value {
    fn from(value: &RawValue<'_>) -> Self {
        match value {
            RawValue::Text(bytes) => Self::Text(bytes.to_vec()),
            RawValue::Binary(bytes) => Self::Binary(bytes.to_vec()),
        }
    }
}

/// The data elements of a segment, each as its group elements; `None` is
/// an empty position. Trailing empty positions are not part of the view,
/// so truncated and untruncated forms look the same.
pub type Tree = Vec<Vec<Option<Value>>>;

/// The structural view of `segment`, head included as element 1.
pub fn tree(segment: &RawSegment<'_, '_>) -> Tree {
    (1..=segment.element_count())
        .map(|element| {
            (1..=segment.group_count(element)).map(|group| segment.ge(element, group).map(Value::from)).collect()
        })
        .collect()
}

/// A tree from string literals, for expectations: `""` is an empty
/// position.
pub fn texts(elements: &[&[&str]]) -> Tree {
    elements
        .iter()
        .map(|group| group.iter().map(|value| if value.is_empty() { None } else { Some(Value::text(value)) }).collect())
        .collect()
}

/// Wire bytes for a human: ISO 8859-1 as characters, other bytes as
/// `\xNN`, one segment per line.
pub fn show(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for &byte in bytes {
        match byte {
            b'\'' if !escaped => out.push_str("'\n"),
            0x20..=0x7E | 0xA0..=0xFF => out.push(char::from(byte)),
            _ => {
                let _ = write!(out, "\\x{byte:02X}");
            }
        }
        escaped = byte == b'?' && !escaped;
    }
    out
}

/// Compares wire bytes and shows both sides segment by segment on failure.
pub fn assert_wire_eq(actual: &[u8], expected: &[u8]) {
    if actual != expected {
        let position =
            actual.iter().zip(expected).position(|(a, e)| a != e).unwrap_or(actual.len().min(expected.len()));
        panic!(
            "wire bytes differ at byte {position} (actual {} bytes, expected {}):\n--- actual\n{}\n--- expected\n{}",
            actual.len(),
            expected.len(),
            show(actual),
            show(expected)
        );
    }
}
