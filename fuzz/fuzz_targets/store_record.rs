//! The record file of `kontofux-fints-store-fs`: a file that reads writes
//! back into the same bytes. Input: the file.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| kontofux_fints_fuzz::companions::store_record(data));
