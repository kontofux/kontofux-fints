//! The writer contract of the segment codec: every
//! registered segment that decodes strictly encodes to canonical bytes that
//! decode strictly again and encode to the same bytes, and the library's
//! own output passes its strict parser.
#![no_main]

use kontofux_fints::compat::Deviations;
use kontofux_fints::v3::segment::registry::{self, RoundTripError};
use kontofux_fints::v3::wire;
use kontofux_fints_fuzz::world::wire_limits;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = wire_limits();
    let Ok(message) = wire::parse(data, &limits, &mut Deviations::new()) else { return };
    for segment in message.segments() {
        match registry::round_trip(&segment) {
            None | Some(Ok(_)) | Some(Err(RoundTripError::Decode(_))) => {}
            Some(Err(error)) => panic!("{} {}: {error:?}", segment.head().id, segment.head().version),
        }
    }
});
