//! [Formals H.1] the delimiter syntax, and [Formals B.5.1] the segment head:
//! layer (a), `kontofux_fints::v3::wire`.

mod binary;
mod escaping;
mod head;
mod limits;
mod omission;
mod rejection;
mod round_trip;
mod structure;
mod writer;

use kontofux_fints::types::SegmentId;
use kontofux_fints::v3::wire::SegmentHead;

/// A segment head for writer tests.
fn head(id: &'static str, number: u16, version: u16, reference: Option<u16>) -> SegmentHead {
    SegmentHead { id: SegmentId::from_static(id), number, version, reference }
}
