//! `sca::MatrixCode::decode`, the photoTAN container of "Challenge HHD_UC"
//! (RESEARCH R 43): never panics, and what it returns fits in the input.
#![no_main]

use kontofux_fints::sca::MatrixCode;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(code) = MatrixCode::decode(data) {
        assert!(!code.image().is_empty());
        assert_eq!(code.mime_type().len() + code.image().len() + 4, data.len(), "the container is read exactly");
    }
});
