//! Validation against the official XML schemas, with `xmllint`.
//!
//! The schemas are not part of the repository: the ISO 20022 originals and
//! the German banking industry's technical validation subsets (DFÜ
//! agreement, appendix 3) carry no licence that clearly allows
//! redistribution. They are read from `spec/xsd/` at the root of the
//! repository, where a developer downloads them (see `README.md` of this
//! crate, "Development"). Where a schema or `xmllint` is missing, the check
//! is skipped with a message on standard error; it never touches the
//! network (`--nonet`).

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The schema files that validate each schema name, preferred first: the
/// German subset where one exists (it is stricter), the ISO original
/// otherwise.
const FILES: &[(&str, &[&str])] = &[
    ("pain.001.001.09", &["pain.001.001.09_GBIC_5.xsd", "pain.001.001.09.xsd"]),
    ("pain.001.001.03", &["pain.001.001.03_GBIC_3.xsd", "pain.001.001.03.xsd"]),
    ("pain.001.003.03", &["pain.001.003.03.xsd"]),
    ("pain.008.001.08", &["pain.008.001.08_GBIC_5.xsd", "pain.008.001.08.xsd"]),
    ("pain.008.001.02", &["pain.008.001.02_GBIC_3.xsd", "pain.008.001.02.xsd"]),
    ("pain.002.001.10", &["pain.002.001.10.xsd"]),
    ("pain.002.001.03", &["pain.002.001.03_GBIC_3.xsd", "pain.002.001.03.xsd"]),
    ("camt.052.001.08", &["camt.052.001.08.xsd"]),
    ("camt.052.001.02", &["camt.052.001.02.xsd"]),
    ("camt.053.001.08", &["camt.053.001.08.xsd"]),
    ("camt.053.001.02", &["camt.053.001.02.xsd"]),
    ("camt.054.001.08", &["camt.054.001.08.xsd"]),
    ("camt.054.001.02", &["camt.054.001.02.xsd"]),
];

/// Where the schemas are looked for.
fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spec/xsd")
}

/// The schema file for `schema`, if one is there.
fn schema_file(schema: &str) -> Option<PathBuf> {
    let (_, names) = FILES.iter().find(|(name, _)| *name == schema)?;
    names.iter().map(|name| directory().join(name)).find(|path| path.is_file())
}

/// Validates `document` against the schema named `schema`
/// (`pain.001.001.09`). Panics with `xmllint`'s messages if it is not
/// valid; says on standard error why it skipped the check where it did.
pub fn validate(schema: &str, document: &[u8]) {
    let Some(file) = schema_file(schema) else {
        eprintln!("skipped: no XSD for {schema} in {}", directory().display());
        return;
    };
    let child = Command::new("xmllint")
        .args(["--nonet", "--noout", "--schema"])
        .arg(&file)
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        eprintln!("skipped: xmllint is not installed");
        return;
    };
    child.stdin.take().unwrap().write_all(document).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "not valid against {}:\n{}",
        file.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}
