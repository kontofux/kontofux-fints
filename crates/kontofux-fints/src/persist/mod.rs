//! The envelope of persisted values: state, challenges and store records.
//!
//! The encoding is the library's own, not a serialisation-framework derive,
//! so its layout does not change with a refactoring
//! (docs/ARCHITECTURE.md §11):
//!
//! ```text
//! "HBCI"  kind: u8  format: u16  length: u32  { tag: u16  length: u32  bytes }*  crc: u32
//! ```
//!
//! Integers are big-endian. The first length is that of the sections
//! together; the CRC-32 (IEEE 802.3) covers everything before it. A value
//! cut anywhere, also exactly between two sections, is refused as
//! truncated, and a changed byte as corrupt: a shorter value that
//! still looks valid would silently lose a section, such as the record of
//! an order in doubt. Sections with a tag this version does not know are
//! kept and written back, so state written by a newer release of the same
//! format survives a round trip through an older one.

mod crc;
mod fields;

use crate::limits::{LimitExceeded, LimitKind, Limits};
use crate::state::StateError;

pub(crate) use self::fields::{Fields, Found};

const MAGIC: &[u8; 4] = b"HBCI";

/// The format written and read by this version. The library is not
/// released yet: older formats are not read (the value is not recognised),
/// and the format current at the first release is frozen with it. Format 3:
/// the state keeps the age of its parameter data and the one-step function
/// among the allowed methods.
pub(crate) const FORMAT: u16 = 3;

/// Magic, kind, format and body length.
const HEADER_LEN: usize = 11;

/// The CRC-32 at the end.
const TRAILER_LEN: usize = 4;

/// The largest persisted value accepted: what one maximal message of
/// parameter data can need, with room to spare.
pub(crate) const MAX_LEN: usize = 64 * 1024 * 1024;

/// The bounds for protocol data kept in a persisted value (order segments,
/// parameter data) when it is read again: those of the envelope, not those
/// of a bank message, so that what was accepted under the setup's larger
/// limits still loads. Reading stays bounded: the envelope is
/// at most [`MAX_LEN`] bytes, and so is everything in it.
pub(crate) fn limits() -> Limits {
    Limits::default()
        .with_max_message_len(MAX_LEN)
        .with_max_binary_len(MAX_LEN)
        .with_max_segments(MAX_LEN / 8)
        .with_max_elements(MAX_LEN)
}

/// The largest number of sections accepted. The formats use a handful; the
/// bound keeps a value made of empty sections from costing several times its
/// own size in bookkeeping.
pub(crate) const MAX_SECTIONS: usize = 1024;

/// What an envelope contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An `AccessState`.
    State,
    /// A `Challenge`.
    Challenge,
    /// The record a store keeps for one access: state, pending challenge
    /// and open intents together.
    Record,
}

impl Kind {
    fn tag(self) -> u8 {
        match self {
            Self::State => b'S',
            Self::Challenge => b'C',
            Self::Record => b'R',
        }
    }
}

/// One tagged section of an envelope.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Section {
    pub(crate) tag: u16,
    pub(crate) bytes: Vec<u8>,
}

impl std::fmt::Debug for Section {
    /// Sections hold personal data: only tag and size are printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Section").field("tag", &self.tag).field("len", &self.bytes.len()).finish()
    }
}

/// Writes an envelope.
pub(crate) fn encode(kind: Kind, sections: &[Section]) -> Vec<u8> {
    let body_len = encoded_len(sections);
    // A capacity only: the length written below is checked.
    let mut out = Vec::with_capacity(body_len.saturating_add(HEADER_LEN + TRAILER_LEN));
    out.extend_from_slice(MAGIC);
    out.push(kind.tag());
    out.extend_from_slice(&FORMAT.to_be_bytes());
    // A value never exceeds `MAX_LEN`, which fits; a larger one could not
    // have been read or created.
    out.extend_from_slice(&u32::try_from(body_len).unwrap_or(u32::MAX).to_be_bytes());
    write_sections(&mut out, sections);
    let crc = crc::crc32(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn encoded_len(sections: &[Section]) -> usize {
    // Each section is bounded by `MAX_LEN` when it is made, so the sum of a
    // record's few sections fits; past `usize` it would still not be written
    // as a smaller length (the `u32` conversion above fails closed).
    sections.iter().fold(0usize, |len, section| len.saturating_add(section.bytes.len()).saturating_add(6))
}

/// Appends `sections` as `{ tag: u16  length: u32  bytes }*`: the body of an
/// envelope, and the form of a value nested in a section ([`Fields`]).
pub(crate) fn write_sections(out: &mut Vec<u8>, sections: &[Section]) {
    out.reserve(encoded_len(sections));
    for section in sections {
        out.extend_from_slice(&section.tag.to_be_bytes());
        // A section never exceeds `MAX_LEN`, which fits; a larger one could
        // not have been read or created.
        out.extend_from_slice(&u32::try_from(section.bytes.len()).unwrap_or(u32::MAX).to_be_bytes());
        out.extend_from_slice(&section.bytes);
    }
}

/// Takes `count` bytes from the front of `input`.
pub(crate) fn take<'a>(input: &mut &'a [u8], count: usize) -> Result<&'a [u8], StateError> {
    let (head, tail) = input.split_at_checked(count).ok_or(StateError::Truncated)?;
    *input = tail;
    Ok(head)
}

/// Reads an envelope of the expected kind. The input is untrusted: its size
/// is bounded by [`MAX_LEN`], the number of its sections by [`MAX_SECTIONS`],
/// section contents are only copied after their length was checked against
/// the input that is really there, and nothing is read from a value whose
/// length or checksum does not match.
pub(crate) fn decode(kind: Kind, whole: &[u8]) -> Result<Vec<Section>, StateError> {
    let mut input = whole;
    if input.len() > MAX_LEN {
        let max = u64::try_from(MAX_LEN).unwrap_or(u64::MAX);
        return Err(StateError::Limit(LimitExceeded::new(LimitKind::StateLen, max)));
    }
    if take(&mut input, MAGIC.len())? != MAGIC {
        return Err(StateError::NotRecognised);
    }
    if take(&mut input, 1)? != [kind.tag()] {
        return Err(StateError::WrongKind);
    }
    let found = u16::from_be_bytes(number(&mut input)?);
    if found > FORMAT {
        return Err(StateError::TooNew { found, supported: FORMAT });
    }
    if found < FORMAT {
        return Err(StateError::NotRecognised);
    }
    let body_len = usize::try_from(u32::from_be_bytes(number(&mut input)?)).map_err(|_| StateError::Truncated)?;
    let body = take(&mut input, body_len)?;
    let crc = u32::from_be_bytes(number(&mut input)?);
    if !input.is_empty() {
        return Err(StateError::Corrupt);
    }
    let covered = whole.len().saturating_sub(TRAILER_LEN);
    if whole.get(..covered).is_none_or(|covered| crc::crc32(covered) != crc) {
        return Err(StateError::Corrupt);
    }
    read_sections(body)
}

/// Takes a big-endian number of `N` bytes from the front of `input`.
fn number<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], StateError> {
    <[u8; N]>::try_from(take(input, N)?).map_err(|_| StateError::Truncated)
}

/// Reads what [`write_sections`] wrote, with the same bounds as an
/// envelope: at most [`MAX_SECTIONS`], every length checked against the
/// input before anything is copied.
pub(crate) fn read_sections(mut input: &[u8]) -> Result<Vec<Section>, StateError> {
    let mut sections = Vec::new();
    while !input.is_empty() {
        let tag = u16::from_be_bytes(<[u8; 2]>::try_from(take(&mut input, 2)?).map_err(|_| StateError::Truncated)?);
        let len = u32::from_be_bytes(<[u8; 4]>::try_from(take(&mut input, 4)?).map_err(|_| StateError::Truncated)?);
        let len = usize::try_from(len).map_err(|_| StateError::Truncated)?;
        if sections.len() >= MAX_SECTIONS {
            let max = u64::try_from(MAX_SECTIONS).unwrap_or(u64::MAX);
            return Err(StateError::Limit(LimitExceeded::new(LimitKind::StateSections, max)));
        }
        sections.push(Section { tag, bytes: take(&mut input, len)?.to_vec() });
    }
    Ok(sections)
}

/// Reads a byte string from any serde format: as bytes where the format has
/// them, as a sequence of integers where it does not.
#[cfg(feature = "serde")]
pub(crate) mod serde_bytes {
    use std::fmt;

    use serde::de::{Deserializer, Error, SeqAccess, Visitor};

    use super::MAX_LEN;

    struct Bytes;

    impl<'de> Visitor<'de> for Bytes {
        type Value = Vec<u8>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a byte string")
        }

        fn visit_bytes<E: Error>(self, bytes: &[u8]) -> Result<Vec<u8>, E> {
            Ok(bytes.to_vec())
        }

        fn visit_byte_buf<E: Error>(self, bytes: Vec<u8>) -> Result<Vec<u8>, E> {
            Ok(bytes)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
            // The size hint is untrusted: it only pre-allocates within bounds.
            let mut bytes = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(4096));
            while let Some(byte) = seq.next_element::<u8>()? {
                if bytes.len() >= MAX_LEN {
                    return Err(A::Error::custom("persisted value too large"));
                }
                bytes.push(byte);
            }
            Ok(bytes)
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        deserializer.deserialize_byte_buf(Bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections() -> Vec<Section> {
        vec![Section { tag: 7, bytes: b"abc".to_vec() }, Section { tag: 0xFFFF, bytes: Vec::new() }]
    }

    #[test]
    fn an_envelope_round_trips() {
        let bytes = encode(Kind::State, &sections());
        assert_eq!(&bytes[..7], b"HBCIS\0\x03");
        assert_eq!(decode(Kind::State, &bytes).unwrap(), sections());
        assert_eq!(decode(Kind::Challenge, &encode(Kind::Challenge, &[])).unwrap(), []);
    }

    #[test]
    fn foreign_and_mismatched_data_is_refused() {
        assert_eq!(decode(Kind::State, b"PK\x03\x04 not ours"), Err(StateError::NotRecognised));
        assert_eq!(decode(Kind::State, b""), Err(StateError::Truncated));
        assert_eq!(decode(Kind::Challenge, &encode(Kind::State, &[])), Err(StateError::WrongKind));
    }

    #[test]
    fn a_newer_format_is_refused_not_half_read() {
        let mut bytes = encode(Kind::State, &sections());
        bytes[5..7].copy_from_slice(&(FORMAT + 1).to_be_bytes());
        assert_eq!(decode(Kind::State, &bytes), Err(StateError::TooNew { found: FORMAT + 1, supported: FORMAT }));
    }

    /// No legacy before the first release: an older format is not read.
    #[test]
    fn an_older_format_is_refused() {
        let mut bytes = encode(Kind::State, &sections());
        bytes[5..7].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(decode(Kind::State, &bytes), Err(StateError::NotRecognised));
    }

    /// Also a cut exactly between two sections.
    #[test]
    fn every_truncation_is_detected() {
        let bytes = encode(Kind::State, &sections());
        for len in 0..bytes.len() {
            assert_eq!(decode(Kind::State, &bytes[..len]), Err(StateError::Truncated), "{len}");
        }
    }

    #[test]
    fn a_changed_byte_is_detected() {
        let bytes = encode(Kind::State, &sections());
        for position in 7..bytes.len() {
            let mut damaged = bytes.clone();
            damaged[position] ^= 0x01;
            assert!(decode(Kind::State, &damaged).is_err(), "{position}");
        }
        let mut longer = bytes;
        longer.push(0);
        assert!(decode(Kind::State, &longer).is_err());
    }

    #[test]
    fn the_number_of_sections_is_bounded() {
        let empty = Section { tag: 1, bytes: Vec::new() };
        let most = encode(Kind::State, &vec![empty.clone(); MAX_SECTIONS]);
        assert_eq!(decode(Kind::State, &most).unwrap().len(), MAX_SECTIONS);
        let too_many = encode(Kind::State, &vec![empty; MAX_SECTIONS + 1]);
        let error = decode(Kind::State, &too_many).unwrap_err();
        assert!(matches!(error, StateError::Limit(limit) if limit.kind() == LimitKind::StateSections));
    }

    #[test]
    fn sections_are_not_printed() {
        let section = Section { tag: 7, bytes: b"IBAN".to_vec() };
        assert_eq!(format!("{section:?}"), "Section { tag: 7, len: 4 }");
    }

    #[test]
    fn a_hostile_length_does_not_allocate() {
        let mut bytes = encode(Kind::State, &[]);
        bytes[7..11].copy_from_slice(&[0xFF; 4]);
        assert_eq!(decode(Kind::State, &bytes), Err(StateError::Truncated));
        let mut section = Vec::new();
        write_sections(&mut section, &[]);
        section.extend_from_slice(&[0, 1, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(read_sections(&section), Err(StateError::Truncated));
    }
}
