//! Shared fixtures of the conformance tests: the vectors, value builders
//! and checks of diagnostics.

#[cfg(feature = "xml")]
pub mod xsd;

pub mod mutate;

use std::io::Write;
use std::path::PathBuf;

use kontofux_fints_formats::{Amount, Currency, Date, Decimal, Diagnostic, DiagnosticKind, Iban};

/// The directory of the test vectors.
pub fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

/// The bytes of the vector at `path` below `tests/vectors`.
pub fn vector(path: &str) -> Vec<u8> {
    let file = vectors().join(path);
    std::fs::read(&file).unwrap_or_else(|error| panic!("vector {}: {error}", file.display()))
}

/// The bytes of the local-only vector at `path` below `tests/vectors`, an
/// example transcribed from a specification (`…/spec_*`, `mt940/dk_example.sta`),
/// or `None` where it is absent. Those examples are copyrighted by Die
/// Deutsche Kreditwirtschaft and not part of the repository
/// (CONTRIBUTING.md, "Local-only specification vectors"); a test that reads
/// one ends early without it, and the synthetic vectors cover the same
/// code. The skip is written to the process's standard error directly, not
/// with `eprintln!`, which the test harness captures: a skipped conformance
/// check shows in every run.
pub fn spec_vector(path: &str) -> Option<Vec<u8>> {
    let file = vectors().join(path);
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

/// The vector at `path` with `from` replaced by `to`; fails if `from` does
/// not occur, so that a changed vector cannot silently make a variant equal
/// to its original.
pub fn variant(path: &str, from: &str, to: &str) -> Vec<u8> {
    let document = vector(path);
    assert!(String::from_utf8_lossy(&document).contains(from), "{path} does not contain {from:?}");
    replaced(&document, from, to)
}

/// `document` with `from` replaced by `to`; fails if `from` does not occur
/// (see [`variant`]).
pub fn replaced(document: &[u8], from: &str, to: &str) -> Vec<u8> {
    let text = std::str::from_utf8(document).unwrap();
    assert!(text.contains(from), "the document does not contain {from:?}");
    text.replace(from, to).into_bytes()
}

/// A calendar day.
pub fn date(year: u16, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

/// An amount in euro, in cents; negative for a debit.
pub fn eur(cents: i64) -> Amount {
    Amount { value: Decimal::new(cents, 2).unwrap(), currency: Currency::EUR }
}

/// A valid IBAN.
pub fn iban(text: &str) -> Iban {
    Iban::parse(text).unwrap()
}

/// Whether a diagnostic of `kind` was reported.
pub fn has(diagnostics: &[Diagnostic], kind: DiagnosticKind) -> bool {
    diagnostics.iter().any(|diagnostic| diagnostic.kind == kind)
}

/// Whether a diagnostic of `kind` was reported for a field whose location
/// contains `field`.
pub fn has_at(diagnostics: &[Diagnostic], kind: DiagnosticKind, field: &str) -> bool {
    diagnostics.iter().any(|diagnostic| diagnostic.kind == kind && diagnostic.location.field.contains(field))
}
