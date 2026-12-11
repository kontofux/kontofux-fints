//! Robustness of every reader against deterministically mutated vectors:
//! MT940/MT942 (DFÜ agreement appendix 3, chapter 8), camt.052/053
//! (chapter 7), pain.002, and format detection. What the crate promises
//! for untrusted input (`lib.rs`, "Principles"): no panic, and output within
//! `Limits` — statements, entries and diagnostics. The coverage-guided
//! search is the fuzz targets' (`fuzz/` at the repository root).

use kontofux_fints_formats::{Limits, Read, ReadError, Statement, detect, mt940};

use crate::support::mutate::{files, mutants};
use crate::support::vectors;

/// Small bounds, so that the mutants reach them.
fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_statements = 4;
    limits.max_entries = 16;
    limits.max_text_len = 128;
    limits.max_depth = 12;
    limits.max_diagnostics = 8;
    limits
}

/// Whether the statements of a read stay within `limits`; `false` for an
/// error, which is always within them.
fn statements_within(result: Result<Read<Vec<Statement>>, ReadError>, limits: &Limits) -> bool {
    let Ok(read) = result else { return false };
    assert!(read.diagnostics.len() <= limits.max_diagnostics, "diagnostics beyond the limit");
    assert!(read.value.len() <= limits.max_statements, "statements beyond the limit");
    let entries: usize = read.value.iter().map(|statement| statement.entries().len()).sum();
    assert!(entries <= limits.max_entries, "entries beyond the limit");
    for statement in &read.value {
        assert!(statement.transactions().count() >= statement.entries().len(), "the flat view drops an entry");
        for unreadable in statement.unreadable() {
            let content = unreadable.content().map_or(0, str::len);
            assert!(content <= limits.max_text_len, "more of an unreadable entry than the limit");
        }
    }
    true
}

/// Runs every reader on `input`; returns which ones read it.
fn read_all(input: &[u8], limits: &Limits) -> [bool; 3] {
    let _ = detect(input);
    // Every encoding is tried, also after one has read the document.
    let mt940 = [mt940::Encoding::Guess, mt940::Encoding::Latin1, mt940::Encoding::Utf8]
        .map(|encoding| statements_within(mt940::read_with_encoding(input, encoding, limits), limits))
        .contains(&true);
    #[cfg(feature = "xml")]
    let (camt, pain002) = {
        let camt = statements_within(kontofux_fints_formats::camt::read(input, limits), limits);
        let pain002 = kontofux_fints_formats::pain002::read(input, limits)
            .map(|read| assert!(read.diagnostics.len() <= limits.max_diagnostics))
            .is_ok();
        (camt, pain002)
    };
    #[cfg(not(feature = "xml"))]
    let (camt, pain002) = (false, false);
    [mt940, camt, pain002]
}

/// Mutants of the vectors in `directories`, all readers on each; the
/// number of mutants each reader read.
fn run(directories: &[&str], seed: u64) -> [usize; 3] {
    let corpus: Vec<Vec<u8>> = directories.iter().flat_map(|directory| files(&vectors().join(directory))).collect();
    let limits = limits();
    let mut accepted = [0; 3];
    for input in mutants(&corpus, seed, 48) {
        for (count, read) in accepted.iter_mut().zip(read_all(&input, &limits)) {
            *count += usize::from(read);
        }
    }
    accepted
}

#[test]
fn mutated_mt940_and_mt942_documents_are_read_within_the_limits() {
    let [mt940, ..] = run(&["mt940", "mt942"], 1);
    assert!(mt940 > 0, "no mutant was read: the test would prove nothing");
}

#[cfg(feature = "xml")]
#[test]
fn mutated_camt_documents_are_read_within_the_limits() {
    let [_, camt, _] = run(&["camt"], 2);
    assert!(camt > 0, "no mutant was read: the test would prove nothing");
}

#[cfg(feature = "xml")]
#[test]
fn mutated_pain_002_reports_are_read_within_the_limits() {
    let [.., pain002] = run(&["pain002"], 3);
    assert!(pain002 > 0, "no mutant was read: the test would prove nothing");
}

#[test]
fn no_reader_panics_on_a_mutant_of_another_format() {
    // Detection and every reader on every format's mutants, including the
    // written pain.001 documents.
    let _ = run(&["mt940", "mt942", "camt", "pain001", "pain002"], 4);
}
