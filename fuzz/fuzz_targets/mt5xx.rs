//! The SWIFT MT 5xx readers of the securities business (Datenformate C):
//! MT 535 (holdings), MT 536 (transactions), the MT 502 copy, MT 513
//! (execution notice) and MT 515 (settlement), and `detect`. None panics,
//! and their output stays within `Limits`.
#![no_main]

use kontofux_fints_formats::{mt502, mt513, mt515, mt535, mt536};
use kontofux_fints_fuzz::formats::{check_messages, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = limits();
    check_messages(mt535::read(data, &limits), &limits);
    check_messages(mt536::read(data, &limits), &limits);
    check_messages(mt502::read(data, &limits), &limits);
    check_messages(mt513::read(data, &limits), &limits);
    check_messages(mt515::read(data, &limits), &limits);
    let _ = kontofux_fints_formats::detect(data);
});
