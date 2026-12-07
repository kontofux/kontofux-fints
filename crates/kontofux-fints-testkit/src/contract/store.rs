//! The store contract (`kontofux_fints::store`, "Contract for
//! implementors"): a compare-and-swap register per access, durable and
//! honest about failures.

use kontofux_fints::blocking;
use kontofux_fints::client::{self, BlockingStore};
use kontofux_fints::setup::AccessId;
use kontofux_fints::store::{self, Durability, Generation, Kind, Record};
use kontofux_fints::types::{BankCode, UserId};

use super::Violation;
use crate::executor::block_on;

/// The length of the large record of the check: a record of the library
/// with generous parameter data stays below it.
const LARGE_RECORD_LEN: usize = 1 << 20;

/// Checks that the stores `open` returns keep the store contract.
///
/// Every call of `open` must reach the **same backing storage** (the same
/// directory, database or shared memory) and find it as the last value
/// left it; the first one finds it empty. The check covers: an empty load;
/// a first record; a conflict, with nothing changed, on a stale generation
/// and on `None` over an existing record; the generation read back as
/// written; the record surviving a reopen; isolation of the records of two
/// accesses; a large record (1 MiB) either kept whole or refused with
/// `Kind::TooLarge`, changing nothing. Atomicity under a crash cannot be
/// observed from here: test it with the store's own means.
///
/// # Errors
///
/// The first rule the store breaks.
pub fn store_contract<S: blocking::Store>(mut open: impl FnMut() -> S) -> Result<(), Violation> {
    block_on(store_contract_async(|| BlockingStore(open())))
}

/// [`store_contract`] for an async store: await it in the store's runtime.
///
/// # Errors
///
/// The first rule the store breaks.
pub async fn store_contract_async<S: client::Store>(mut open: impl FnMut() -> S) -> Result<(), Violation> {
    let (one, two) = (access("contract-one")?, access("contract-two")?);
    let first = Record::new(Generation::FIRST, pattern(1, 64));
    let second = Record::new(Generation::FIRST.next(), pattern(2, 80));
    let mut store = open();
    expect_held(&mut store, &one, None, "a new store holds no record").await?;
    expect_replaced(&mut store, &one, None, &first, "a first record is stored").await?;
    expect_held(&mut store, &one, Some(&first), "a record loads back as written, generation included").await?;
    expect_conflict(&mut store, &one, None, &second, "`None` over an existing record").await?;
    expect_conflict(&mut store, &one, Some(Generation::new(9)), &second, "a generation the store does not hold")
        .await?;
    expect_held(&mut store, &one, Some(&first), "a conflict changes nothing").await?;
    expect_replaced(&mut store, &one, Some(Generation::FIRST), &second, "the held generation replaces").await?;
    let third = Record::new(Generation::new(3), pattern(3, 16));
    expect_conflict(&mut store, &one, Some(Generation::FIRST), &third, "a stale generation").await?;
    drop(store);
    let mut store = open();
    expect_held(&mut store, &one, Some(&second), "a record survives a reopen").await?;
    expect_held(&mut store, &two, None, "records of two accesses are isolated").await?;
    expect_replaced(&mut store, &two, None, &first, "a second access gets its own record").await?;
    expect_held(&mut store, &one, Some(&second), "a write for another access changes nothing").await?;
    expect_large(&mut store, &one, &second).await
}

/// The access `user` at a synthetic bank.
fn access(user: &str) -> Result<AccessId, Violation> {
    let bank = BankCode::germany("00000000").map_err(|error| Violation::new("test set-up", error.to_string()))?;
    let user = UserId::new(user).map_err(|error| Violation::new("test set-up", error.to_string()))?;
    Ok(AccessId::new(bank, user, None))
}

/// `len` bytes that start at `seed` and run through every byte value.
fn pattern(seed: u8, len: usize) -> Vec<u8> {
    (0..len).scan(seed, |next, _| Some(std::mem::replace(next, next.wrapping_add(37)))).collect()
}

async fn expect_held<S: client::Store>(
    store: &mut S,
    access: &AccessId,
    expected: Option<&Record>,
    rule: &'static str,
) -> Result<(), Violation> {
    match store.load(access).await {
        Ok(held) if held.as_ref() == expected => Ok(()),
        Ok(held) => Err(Violation::new(rule, format!("held {held:?} instead of {expected:?}"))),
        Err(error) => Err(Violation::new(rule, format!("loading failed: {error}"))),
    }
}

async fn expect_replaced<S: client::Store>(
    store: &mut S,
    access: &AccessId,
    expected: Option<Generation>,
    record: &Record,
    rule: &'static str,
) -> Result<(), Violation> {
    store
        .replace(access, expected, record, Durability::Required)
        .await
        .map_err(|error| Violation::new(rule, format!("failed: {error}")))
}

async fn expect_conflict<S: client::Store>(
    store: &mut S,
    access: &AccessId,
    expected: Option<Generation>,
    record: &Record,
    rule: &'static str,
) -> Result<(), Violation> {
    match store.replace(access, expected, record, Durability::Required).await {
        Err(error) if error.kind() == Kind::Conflict => Ok(()),
        Err(error) => Err(Violation::new(rule, format!("failed with {:?}, not with a conflict", error.kind()))),
        Ok(()) => Err(Violation::new(rule, "replaced instead of failing with a conflict")),
    }
}

/// A large record is kept whole, or refused with `TooLarge` and nothing
/// changed.
async fn expect_large<S: client::Store>(store: &mut S, access: &AccessId, held: &Record) -> Result<(), Violation> {
    const RULE: &str = "a large record is kept whole or refused with `TooLarge`, changing nothing";
    let large = Record::new(held.generation().next(), pattern(4, LARGE_RECORD_LEN));
    match store.replace(access, Some(held.generation()), &large, Durability::Required).await {
        Ok(()) => expect_held(store, access, Some(&large), RULE).await,
        Err(error) if error.kind() == store::Kind::TooLarge => expect_held(store, access, Some(held), RULE).await,
        Err(error) => Err(Violation::new(RULE, format!("failed with {:?}", error.kind()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemoryStore;

    /// A store that overwrites whatever it holds: no compare-and-swap.
    #[derive(Default)]
    struct Overwriting(MemoryStore);

    impl blocking::Store for Overwriting {
        fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
            blocking::Store::load(&mut self.0, access)
        }

        fn replace(
            &mut self,
            access: &AccessId,
            _: Option<Generation>,
            record: &Record,
            durability: Durability,
        ) -> Result<(), store::Error> {
            let held = blocking::Store::load(&mut self.0, access)?.map(|record| record.generation());
            blocking::Store::replace(&mut self.0, access, held, record, durability)
        }
    }

    #[test]
    fn the_memory_store_keeps_the_contract() {
        let shared = MemoryStore::new();
        assert_eq!(store_contract(|| shared.clone()), Ok(()));
    }

    #[test]
    fn a_store_without_compare_and_swap_is_caught() {
        let shared = MemoryStore::new();
        let violation = store_contract(|| Overwriting(shared.clone())).unwrap_err();
        assert_eq!(violation.rule(), "`None` over an existing record");
    }

    #[test]
    fn a_store_that_forgets_on_reopen_is_caught() {
        let violation = store_contract(MemoryStore::new).unwrap_err();
        assert_eq!(violation.rule(), "a record survives a reopen");
    }

    #[test]
    fn a_store_that_refuses_large_records_wrongly_is_caught() {
        let shared = MemoryStore::new();
        // The fourth write that passes the generation check is the large
        // record.
        shared.inject_after(3, crate::store::StoreFault::Write(Kind::Io));
        let violation = store_contract(|| shared.clone()).unwrap_err();
        assert!(violation.rule().starts_with("a large record"), "{violation}");
        assert!(violation.found().contains("Io"), "{violation}");
    }
}
