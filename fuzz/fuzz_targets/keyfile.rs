//! A key file of `kontofux-fints-keys` from disk: its envelope through
//! `KeyFile::unlock`, and its decrypted content
//! (`kontofux_fints_fuzz::companions::KeyFilePart`). Input: one selector
//! byte (bit 7: patch the known-good value instead of replacing it), then
//! the bytes or the patch.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| kontofux_fints_fuzz::companions::key_file(data));
