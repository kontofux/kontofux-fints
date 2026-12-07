//! Local-only specification vectors: the examples of the specification
//! made concrete (`tests/vectors/pintan/`, `tests/vectors/formals/`).
//!
//! The examples are copyrighted by Die Deutsche Kreditwirtschaft and are not
//! part of the repository; a developer who has the documents keeps them
//! locally (CONTRIBUTING.md, "Local-only specification vectors"). A test
//! that reads one ends early where it is absent and says so; the synthetic
//! vectors cover the same code without them.

use std::io::Write;
use std::path::PathBuf;

/// The bytes of the local-only vector at `path` below `tests/vectors/`, or
/// `None` where it is absent. The skip is written to the process's standard
/// error directly, not with `eprintln!`, which the test harness captures: a
/// skipped conformance check shows in every run.
pub fn spec_vector(path: &str) -> Option<Vec<u8>> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(path);
    match std::fs::read(&file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Nothing else to do if standard error cannot be written.
            let _ = writeln!(std::io::stderr().lock(), "skipped: local-only spec vector {} is absent", file.display());
            None
        }
        Err(error) => panic!("spec vector {}: {error}", file.display()),
    }
}
