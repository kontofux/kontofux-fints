//! One segment to bytes and back: for tools, the test kit and tests that
//! look at a single segment outside a message.
//!
//! Messages are built and read with [`crate::v3::message`].

use super::{DecodeCx, EncodeError, Segment, SegmentError, SegmentWriter};
use crate::v3::wire::{self, SegmentHead, Writer};

/// A decoded segment with the head it arrived with.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded<S> {
    /// The segment head: number, version and, in bank messages, the number of
    /// the customer segment it refers to.
    pub head: SegmentHead,
    /// The typed segment.
    pub segment: S,
}

/// Decodes `bytes`, which must be exactly one segment including its
/// terminator, as `S`.
///
/// Fails with [`SegmentError::Wire`] if the bytes are not one well-formed
/// segment and with [`SegmentError::WrongSegment`] if identifier or version
/// differ from `S`. Accepted deviations, of the syntax and of the elements,
/// are reported through `cx`; in `Strict` mode each is
/// [`SegmentError::Deviation`].
pub fn from_bytes<S: Segment>(bytes: &[u8], cx: &mut DecodeCx<'_>) -> Result<Decoded<S>, SegmentError> {
    let limits = cx.limits().clone();
    let mut found = crate::compat::Deviations::within(&limits);
    let message = wire::single(bytes, &limits, crate::compat::Conformance::Tolerant, &mut found)?;
    for deviation in found.into_vec() {
        cx.deviation(deviation)?;
    }
    let raw = message.segment(0).ok_or(SegmentError::Wire(wire::WireError::Syntax { offset: 0 }))?;
    let head = *raw.head();
    if head.id != S::ID || head.version != S::VERSION {
        return Err(SegmentError::WrongSegment);
    }
    let segment = S::decode(&raw, cx)?;
    Ok(Decoded { head, segment })
}

/// Encodes `segment` in canonical form with the head `S::ID:number:S::VERSION`
/// and, if given, `:reference` (Formals B.5.1; only bank segments carry a
/// reference).
pub fn to_bytes<S: Segment>(segment: &S, number: u16, reference: Option<u16>) -> Result<Vec<u8>, EncodeError> {
    let mut writer = Writer::new();
    write(&mut writer, segment, number, reference)?;
    Ok(writer.into_bytes())
}

/// Appends `segment` with the given head to `writer`.
pub(crate) fn write<S: Segment>(
    writer: &mut Writer,
    segment: &S,
    number: u16,
    reference: Option<u16>,
) -> Result<(), EncodeError> {
    writer.begin_segment(&SegmentHead { id: S::ID, number, version: S::VERSION, reference })?;
    segment.encode(&mut SegmentWriter::new(writer))?;
    writer.end_segment()?;
    Ok(())
}
