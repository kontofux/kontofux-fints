//! The Base64 envelope of FinTS over HTTPS ([PINTAN A], filter function MIM
//! of the Formals data dictionary): decoding never panics and never exceeds
//! its bound; encoding and decoding round-trip.
#![no_main]

use kontofux_fints::transport::http;
use libfuzzer_sys::fuzz_target;

const MAX: usize = 4_096;

fuzz_target!(|data: &[u8]| {
    if let Ok(message) = http::decode(data, MAX) {
        assert!(message.len() <= MAX, "decoded beyond the bound");
        assert!(message.len() <= data.len(), "decoding never grows");
    }
    if data.len() <= MAX {
        assert_eq!(http::decode(&http::encode(data), MAX).ok().as_deref(), Some(data), "round trip");
    }
});
