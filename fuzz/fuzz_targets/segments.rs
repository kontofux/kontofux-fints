//! Every segment version of the registry decoded from arbitrary bytes, in
//! tolerant and in strict mode [Formals B.5, H.1]: never panics.
#![no_main]

use kontofux_fints::compat::{Conformance, Deviations};
use kontofux_fints::v3::segment::{DecodeCx, registry};
use kontofux_fints::v3::wire;
use kontofux_fints_fuzz::world::wire_limits;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = wire_limits();
    let mut found = Deviations::new();
    let Ok(message) = wire::parse(data, &limits, &mut found) else { return };
    for segment in message.segments() {
        let head = segment.head();
        let known = registry::is_known(head.id, head.version);
        for conformance in [Conformance::Tolerant, Conformance::Strict] {
            let mut deviations = Deviations::new();
            let described = registry::describe(&segment, &mut DecodeCx::new(conformance, &mut deviations));
            assert_eq!(described.is_some(), known, "the registry knows what it describes");
        }
    }
});
