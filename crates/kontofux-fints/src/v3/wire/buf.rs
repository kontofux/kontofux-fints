//! Owned segments: a segment that outlives the message it came from.

use std::fmt;

use super::{RawMessage, SegmentHead, WireError, parse};
use crate::compat::{Conformance, Deviations};
use crate::limits::Limits;

/// An owned segment: its head and its exact bytes.
///
/// Used wherever a segment must outlive the response it came from: in raw
/// replies and in the persisted state.
#[derive(Clone, PartialEq, Eq)]
pub struct SegmentBuf {
    pub(super) head: SegmentHead,
    pub(super) bytes: Vec<u8>,
}

impl SegmentBuf {
    /// Checks that `bytes` are exactly one well-formed segment without
    /// deviations, and keeps them: for segments read back from storage.
    /// Refused bytes are erased as well.
    pub fn new(mut bytes: Vec<u8>, limits: &Limits) -> Result<Self, WireError> {
        let head = single(&bytes, limits, Conformance::Strict, &mut Deviations::within(limits)).and_then(|message| {
            message.segment(0).map(|segment| *segment.head()).ok_or(WireError::Syntax { offset: 0 })
        });
        match head {
            Ok(head) => Ok(Self { head, bytes }),
            Err(error) => {
                zeroize::Zeroize::zeroize(&mut bytes);
                Err(error)
            }
        }
    }

    /// The segment head.
    pub fn head(&self) -> &SegmentHead {
        &self.head
    }

    /// The exact bytes of the segment, including its terminator.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Erases the bytes when the segment is dropped: a segment kept for a
/// resubmission can carry a secret (the new PIN of `HKPAE`, a TAN of a
/// TAN-generator operation, an activation code), and no secret may
/// outlive its use in freed memory.
impl Drop for SegmentBuf {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.bytes);
    }
}

impl fmt::Debug for SegmentBuf {
    /// Prints head and length only: segment content may be personal data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentBuf").field("head", &self.head).field("len", &self.bytes.len()).finish()
    }
}

/// Parses `bytes`, which must be exactly one segment without trailing bytes.
///
/// Deviations are recorded in `Tolerant` mode and refused in `Strict` mode.
/// The returned message has exactly one segment.
pub(crate) fn single<'a>(
    bytes: &'a [u8],
    limits: &Limits,
    conformance: Conformance,
    deviations: &mut Deviations,
) -> Result<RawMessage<'a>, WireError> {
    let mut found = Deviations::within(limits);
    let message = parse(bytes, limits, &mut found)?;
    if message.len() != 1 || !message.trailing().is_empty() {
        let offset = message.segment(0).map_or(0, |segment| segment.as_bytes().len());
        return Err(WireError::Syntax { offset });
    }
    for deviation in found.into_vec() {
        if conformance == Conformance::Strict {
            return Err(WireError::Deviation(deviation));
        }
        deviations.push(deviation)?;
    }
    Ok(message)
}
