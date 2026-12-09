//! The binary as a maintainer runs it, on the synthetic fixture, writing
//! into a directory below the build's own temporary directory.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TOOL: &str = env!("CARGO_BIN_EXE_kontofux-fints-banks-import");

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/institutes.csv")
}

/// An empty directory of its own for one test.
fn directory(name: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("banks-import").join(name);
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn run(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(TOOL).args(args).env_clear().output().unwrap()
}

#[test]
fn the_tool_writes_the_data_file_and_reports_what_it_did() {
    let output = directory("writes").join("banks.tsv");

    let result = run(&["--institutes".as_ref(), fixture().as_os_str(), "--output".as_ref(), output.as_os_str()]);

    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(fs::read_to_string(&output).unwrap(), include_str!("data/institutes.expected.tsv"));
    let report = String::from_utf8(result.stderr).unwrap();
    assert!(report.contains("banks: 5 from 6 rows"), "{report}");
    assert!(report.contains("skipped: 4 empty rows"), "{report}");
    assert!(report.contains("\"http://fints.unsicher.invalid/\""), "{report}");
    // No temporary file is left behind.
    assert_eq!(fs::read_dir(output.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn a_given_date_is_written() {
    let output = directory("dated").join("banks.tsv");

    let result = run(&[
        "--date".as_ref(),
        "2026-12-01".as_ref(),
        "--institutes".as_ref(),
        fixture().as_os_str(),
        "--output".as_ref(),
        output.as_os_str(),
    ]);

    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(fs::read_to_string(&output).unwrap().contains("\ndate\t2026-12-01\n"));
}

#[test]
fn a_list_that_is_refused_leaves_the_existing_output_alone() {
    let directory = directory("refused");
    let list = directory.join("list.csv");
    let output = directory.join("banks.tsv");
    fs::write(&list, "Bankleitzahl;Name\r\n00000001;Bank\r\n").unwrap();
    fs::write(&output, "kept").unwrap();

    let result = run(&["--institutes".as_ref(), list.as_os_str(), "--output".as_ref(), output.as_os_str()]);

    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("unknown layout"));
    assert_eq!(fs::read_to_string(&output).unwrap(), "kept");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
}

#[test]
fn wrong_arguments_and_missing_files_are_errors() {
    let directory = directory("arguments");
    let output = directory.join("banks.tsv");
    let fixture = fixture();
    for args in [
        vec!["--output".as_ref(), output.as_os_str()],
        vec!["--institutes".as_ref(), fixture.as_os_str()],
        vec!["--institutes".as_ref()],
        vec!["--unknown".as_ref()],
        vec!["--date".as_ref(), "12.10.2026".as_ref()],
    ] {
        assert_eq!(run(&args).status.code(), Some(2), "{args:?}");
    }
    let missing = directory.join("missing.csv");
    let result = run(&["--institutes".as_ref(), missing.as_os_str(), "--output".as_ref(), output.as_os_str()]);
    assert_eq!(result.status.code(), Some(1));
    assert!(!output.exists());

    let help = run(&["--help".as_ref()]);
    assert!(help.status.success() && String::from_utf8_lossy(&help.stdout).starts_with("usage:"));
}
