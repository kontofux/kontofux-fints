//! The MT940/MT942 reader (DFÜ agreement appendix 3, chapter 8): never
//! panics, and its output stays within `Limits`.
#![no_main]

use kontofux_fints_formats::mt940;
use kontofux_fints_fuzz::formats::{check_statements, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = limits();
    check_statements(mt940::read(data, &limits), &limits);
    let _ = kontofux_fints_formats::detect(data);
});
