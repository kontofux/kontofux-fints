//! Fixtures of the API tests.

use std::path::PathBuf;

/// The bytes of the vector at `path` below `tests/vectors`.
pub fn vector(path: &str) -> Vec<u8> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(path);
    std::fs::read(&file).unwrap_or_else(|error| panic!("vector {}: {error}", file.display()))
}

/// Asserts that `T` can be moved to and shared with other threads.
pub fn assert_send_sync<T: Send + Sync + 'static>() {}
