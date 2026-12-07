//! `v3::wire::Writer` with arbitrary values: whatever text
//! and binary values it writes, at whatever positions, its own parser reads
//! back the same values at the same positions, without a deviation. Input:
//! a control byte (bit 0: new element, bit 1: binary, bits 2 to 7: length)
//! and that many bytes, repeated.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| kontofux_fints_fuzz::writer::writer_text(data));
