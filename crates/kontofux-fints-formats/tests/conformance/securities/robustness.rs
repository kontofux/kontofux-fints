//! Robustness of the MT 535, MT 536, MT 513 and MT 515 readers against deterministically
//! mutated vectors: no panic, and output within `Limits` (crate
//! principles). The coverage-guided search is the fuzz targets'.

use kontofux_fints_formats::{Limits, mt513, mt515, mt535, mt536};

use crate::support::mutate::{files, mutants};
use crate::support::vectors;

/// Small bounds, so that the mutants reach them.
fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_statements = 2;
    limits.max_entries = 4;
    limits.max_text_len = 64;
    limits.max_diagnostics = 8;
    limits
}

/// Reads every mutant with both readers in every encoding; the number of
/// mutants each reader read.
fn run(seed: u64) -> [usize; 2] {
    let corpus: Vec<Vec<u8>> =
        ["mt535", "mt536"].iter().flat_map(|directory| files(&vectors().join(directory))).collect();
    let limits = limits();
    let mut read = [0; 2];
    for input in mutants(&corpus, seed, 64) {
        for encoding in [mt535::Encoding::Guess, mt535::Encoding::Latin1, mt535::Encoding::Utf8] {
            if let Ok(holdings) = mt535::read_with_encoding(&input, encoding, &limits) {
                assert!(holdings.diagnostics.len() <= limits.max_diagnostics);
                assert!(holdings.value.len() <= limits.max_statements);
                let positions: usize = holdings.value.iter().map(|statement| statement.positions().len()).sum();
                assert!(positions <= limits.max_entries, "positions beyond the limit");
                read[0] += 1;
            }
            if let Ok(transactions) = mt536::read_with_encoding(&input, encoding, &limits) {
                assert!(transactions.diagnostics.len() <= limits.max_diagnostics);
                assert!(transactions.value.len() <= limits.max_statements);
                let count: usize = transactions.value.iter().map(|statement| statement.transactions().count()).sum();
                assert!(count <= limits.max_entries, "transactions beyond the limit");
                read[1] += 1;
            }
        }
    }
    read
}

#[test]
fn mutated_securities_statements_are_read_within_the_limits() {
    let [holdings, transactions] = run(11);
    assert!(holdings > 0 && transactions > 0, "no mutant was read: the test would prove nothing");
}

#[test]
fn mutated_order_confirmations_are_read_within_the_limits() {
    // The confirmation readers count partial fills and amounts as entries
    // (`mt513`, `mt515` module documentation, "Bounds").
    let corpus: Vec<Vec<u8>> =
        ["mt513", "mt515"].iter().flat_map(|directory| files(&vectors().join(directory))).collect();
    let limits = limits();
    let mut read = [0; 2];
    for input in mutants(&corpus, 13, 64) {
        if let Ok(notices) = mt513::read(&input, &limits) {
            assert!(notices.diagnostics.len() <= limits.max_diagnostics);
            assert!(notices.value.len() <= limits.max_statements);
            let fills: usize = notices.value.iter().map(|notice| notice.partial_fills().len()).sum();
            assert!(fills <= limits.max_entries, "partial fills beyond the limit");
            read[0] += 1;
        }
        if let Ok(settlements) = mt515::read(&input, &limits) {
            assert!(settlements.diagnostics.len() <= limits.max_diagnostics);
            assert!(settlements.value.len() <= limits.max_statements);
            let amounts: usize = settlements
                .value
                .iter()
                .flat_map(|settlement| settlement.amounts())
                .map(|block| block.amounts().len())
                .sum();
            assert!(amounts <= limits.max_entries, "amounts beyond the limit");
            read[1] += 1;
        }
    }
    assert!(read[0] > 0 && read[1] > 0, "no mutant was read: the test would prove nothing");
}

#[test]
fn every_prefix_of_a_confirmation_is_read_or_refused_without_panic() {
    let limits = Limits::default();
    for path in ["mt513/partial_fills.sta", "mt515/bond_sale.sta"] {
        let document = crate::support::vector(path);
        for end in 0..=document.len() {
            let _ = mt513::read(&document[..end], &limits);
            let _ = mt515::read(&document[..end], &limits);
        }
    }
}

#[test]
fn every_prefix_of_a_statement_is_read_or_refused_without_panic() {
    let limits = Limits::default();
    for path in ["mt535/statement.sta", "mt536/sales.sta"] {
        let document = crate::support::vector(path);
        for end in 0..=document.len() {
            let _ = mt535::read(&document[..end], &limits);
            let _ = mt536::read(&document[..end], &limits);
        }
    }
}
