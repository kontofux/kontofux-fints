//! `Transmit::receive` of RAH-10 answers with arbitrary bank bytes
//! (`kontofux_fints_fuzz::rah::Stage`): the encryption envelope, the bank's
//! signature, answers in clear text and the bank keys of the first key
//! request. Input: one selector byte (bit 7: patch the well-formed answer
//! instead of replacing it), then the answer or the patch.
#![no_main]

use kontofux_fints_fuzz::Input;
use kontofux_fints_fuzz::rah::Stage;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(input) = Input::split(data) else { return };
    let stage = Stage::of(input.selector);
    let _accepted = stage.run(&input.bytes(stage.golden_answer()));
});
