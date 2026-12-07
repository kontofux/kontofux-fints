//! `v3::wire::parse` [Formals H.1]: never panics, stays within `Limits`,
//! and every element the parser reports can be read back.
#![no_main]

use kontofux_fints::compat::Deviations;
use kontofux_fints::v3::wire;
use kontofux_fints_fuzz::world::wire_limits;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = wire_limits();
    let mut deviations = Deviations::new();
    let Ok(message) = wire::parse(data, &limits, &mut deviations) else { return };
    assert!(deviations.as_slice().len() <= limits.max_deviations(), "more deviations than the limit");
    assert!(message.len() <= limits.max_segments(), "more segments than the limit");
    assert!(message.trailing().len() <= data.len());
    let mut elements = 0usize;
    for segment in message.segments() {
        assert!(segment.as_bytes().len() <= data.len());
        for element in 1..=segment.element_count() {
            elements += 1;
            for group in 1..=segment.group_count(element) {
                let _ = segment.ge(element, group).map(|value| value.as_bytes().len());
            }
            let _ = segment.de(element);
        }
    }
    assert!(elements <= limits.max_elements(), "more elements than the limit");
});
