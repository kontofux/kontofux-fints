//! A prepared order of `kontofux-fints-banking` read from untrusted bytes
//! as every kind of order. Input: one selector byte (bit 7: patch the
//! known-good transfer instead of replacing it), then the bytes or the
//! patch.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| kontofux_fints_fuzz::prepared::prepared_order(data));
