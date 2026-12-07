//! The HTTP answer as `kontofux-fints-http` reads it after the request
//! (status lines, header fields, a body with a length, in chunks or ended
//! by closing): never beyond its bounds. Input: one byte for the body's
//! bound (in units of 64 bytes), then the answer.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| kontofux_fints_fuzz::companions::http_response(data));
