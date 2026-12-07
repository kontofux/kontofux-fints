//! `Transmit::receive` with arbitrary bank bytes in each state of the golden
//! exchanges (`kontofux_fints_fuzz::engine::Stage`). Input: one selector
//! byte (bit 7: patch the golden answer instead of replacing it), then the
//! answer or the patch.
#![no_main]

use kontofux_fints_fuzz::Input;
use kontofux_fints_fuzz::engine::Stage;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(input) = Input::split(data) else { return };
    let stage = Stage::of(input.selector);
    let _accepted = stage.run(&input.bytes(stage.golden_answer()));
});
