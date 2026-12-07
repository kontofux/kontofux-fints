//! RAH-10's decryption with a real RSA key in `kontofux-fints-keys`: the
//! session key (raw RSA, zero padding) and the message (AES-256-CBC, ZKA
//! padding) (`kontofux_fints_fuzz::companions::Decryption`). Input: one
//! selector byte (bit 7: patch the known-good value), then the bytes or the
//! patch.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| kontofux_fints_fuzz::companions::rah_crypto(data));
