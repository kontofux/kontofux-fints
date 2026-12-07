//! The family's store contract (`kontofux_fints_testkit::contract`), on
//! real files in a temporary directory.

use kontofux_fints_store_fs::FileStore;
use kontofux_fints_testkit::contract::store_contract;

use crate::support::TempDir;

#[test]
fn the_file_store_keeps_the_store_contract() {
    let temp = TempDir::new();
    assert_eq!(store_contract(|| FileStore::open(temp.path()).unwrap()), Ok(()));
}

#[test]
fn a_file_store_with_a_small_bound_refuses_honestly() {
    // The large record of the contract is refused with `TooLarge`, and the
    // record before it stays.
    let temp = TempDir::new();
    assert_eq!(store_contract(|| FileStore::open(temp.path()).unwrap().with_max_record_len(4096)), Ok(()));
}
