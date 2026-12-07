//! The message reader [Formals B.5 to B.8]: header, tail, encryption
//! envelope, numbering and the return codes of a bank message, in tolerant
//! and strict mode, and the trace rendering of any bytes.
#![no_main]

use kontofux_fints::compat::{Conformance, Deviations};
use kontofux_fints::security::{Opened, PinTan};
use kontofux_fints::v3::message;
use kontofux_fints::v3::segment::DecodeCx;
use kontofux_fints_fuzz::world::wire_limits;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = wire_limits();
    for conformance in [Conformance::Tolerant, Conformance::Strict] {
        let mut deviations = Deviations::new();
        let Ok(frame) = message::read_with(data, &limits, conformance, &mut deviations) else { continue };
        let _ = (frame.header(), frame.is_encrypted());
        // The PIN/TAN envelope opens without a secret [PINTAN B.9].
        let opened = match frame.is_encrypted() {
            true => match PinTan::open_envelope(&frame) {
                Ok(opened) => Some(opened),
                Err(_) => continue,
            },
            false => None,
        };
        let content = opened.as_ref().map(Opened::as_bytes);
        let Ok(incoming) = frame.contents(content, &limits, conformance, &mut deviations) else { continue };
        assert!(incoming.segments().count() <= limits.max_segments());
        let mut found = Deviations::new();
        let _ = incoming.feedback(&mut DecodeCx::new(conformance, &mut found));
    }
    let _ = message::render(data, &limits);
});
