//! Loading state, challenges and store records from untrusted bytes
//! (`kontofux_fints_fuzz::persisted::Kind`). Input: one selector byte (bit
//! 7: patch the known-good value instead of replacing it), then the bytes
//! or the patch.
#![no_main]

use kontofux_fints_fuzz::Input;
use kontofux_fints_fuzz::persisted::Kind;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(input) = Input::split(data) else { return };
    let kind = Kind::of(input.selector);
    let _loaded = kind.load(&input.bytes(kind.base()));
});
