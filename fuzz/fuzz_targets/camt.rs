//! The camt.052/053 reader (ISO 20022, DFÜ agreement appendix 3, chapter
//! 7) on the bounded XML reader: never panics, and its output stays within
//! `Limits`.
#![no_main]

use kontofux_fints_formats::camt;
use kontofux_fints_fuzz::formats::{check_statements, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = limits();
    check_statements(camt::read(data, &limits), &limits);
    let _ = kontofux_fints_formats::detect(data);
});
