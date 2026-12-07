//! A store in memory that keeps the store contract and can be told to fail.
//!
//! It is the reference for the contract of
//! `kontofux_fints::blocking::Store` and `kontofux_fints::client::Store`
//! (compare-and-swap on the generation, nothing changed on failure) and lets
//! a test produce every store row of the failure matrix
//! (`../kontofux-fints/docs/ARCHITECTURE.md` §11.1): a write that fails, a
//! write that fails although it was applied (row 16), a load that fails, a
//! damaged record or another access's record (row 17).

use std::collections::{HashMap, VecDeque};

use kontofux_fints::setup::AccessId;
use kontofux_fints::store::{self, Durability, Generation, Kind, Record};
use kontofux_fints::{blocking, client};

use crate::shared::Shared;

/// A failure the store produces on its next operation of that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StoreFault {
    /// The next write fails with this kind and changes nothing.
    Write(Kind),
    /// The next write is applied, but reported as failed with this kind: a
    /// file store whose directory flush fails after the rename (§11.1,
    /// row 16).
    WriteApplied(Kind),
    /// The next load fails with this kind.
    Load(Kind),
}

/// A queued fault: it happens after `skip` more operations of its kind
/// have succeeded.
#[derive(Debug)]
struct Queued {
    skip: usize,
    fault: StoreFault,
}

#[derive(Debug, Default)]
struct Records {
    records: HashMap<Vec<u8>, Record>,
    faults: VecDeque<Queued>,
    writes: usize,
    durabilities: Vec<Durability>,
}

impl Records {
    /// The fault for this operation, if the first queued fault of its kind
    /// is due; otherwise that fault comes one operation closer.
    fn take_fault(&mut self, matches: impl Fn(&StoreFault) -> bool) -> Option<StoreFault> {
        let position = self.faults.iter().position(|queued| matches(&queued.fault))?;
        let queued = self.faults.get_mut(position)?;
        if queued.skip > 0 {
            queued.skip -= 1;
            return None;
        }
        self.faults.remove(position).map(|queued| queued.fault)
    }
}

/// Records in memory, shared by all clones: a test keeps one clone to look
/// at the record and to inject faults while an access owns another, and a
/// "restart" builds a second access on another clone.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    records: Shared<Records>,
}

impl MemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues a fault for the next operation it applies to. Faults of one
    /// kind are used in the order they were queued.
    pub fn inject(&self, fault: StoreFault) {
        self.inject_after(0, fault);
    }

    /// Queues a fault that happens after `skip` more operations of its kind
    /// succeeded: `inject_after(1, StoreFault::Write(..))` lets the next
    /// write through and fails the one after it.
    pub fn inject_after(&self, skip: usize, fault: StoreFault) {
        self.records.lock().faults.push_back(Queued { skip, fault });
    }

    /// The generation stored for `access`, if any.
    pub fn generation(&self, access: &AccessId) -> Option<Generation> {
        self.record(access).map(|record| record.generation())
    }

    /// The record stored for `access`, if any.
    pub fn record(&self, access: &AccessId) -> Option<Record> {
        self.records.lock().records.get(&access.to_bytes()).cloned()
    }

    /// Puts `record` under `access`, bypassing the compare-and-swap: a
    /// mixed-up row, a restored backup, a damaged file.
    pub fn put(&self, access: &AccessId, record: Record) {
        self.records.lock().records.insert(access.to_bytes(), record);
    }

    /// Removes the record of `access`.
    pub fn remove(&self, access: &AccessId) -> Option<Record> {
        self.records.lock().records.remove(&access.to_bytes())
    }

    /// How many writes succeeded or were applied.
    pub fn writes(&self) -> usize {
        self.records.lock().writes
    }

    /// The durability every write asked for, in order, including those
    /// that failed.
    pub fn durabilities(&self) -> Vec<Durability> {
        self.records.lock().durabilities.clone()
    }

    fn load_record(&self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        let mut records = self.records.lock();
        if let Some(StoreFault::Load(kind)) = records.take_fault(|fault| matches!(fault, StoreFault::Load(_))) {
            return Err(store::Error::new(kind));
        }
        Ok(records.records.get(&access.to_bytes()).cloned())
    }

    fn replace_record(
        &self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        let mut records = self.records.lock();
        records.durabilities.push(durability);
        let key = access.to_bytes();
        if records.records.get(&key).map(Record::generation) != expected {
            return Err(store::Error::new(Kind::Conflict));
        }
        let fault = records.take_fault(|fault| matches!(fault, StoreFault::Write(_) | StoreFault::WriteApplied(_)));
        match fault {
            Some(StoreFault::Write(kind)) => Err(store::Error::new(kind)),
            Some(StoreFault::WriteApplied(kind)) => {
                records.records.insert(key, record.clone());
                records.writes += 1;
                Err(store::Error::new(kind))
            }
            _ => {
                records.records.insert(key, record.clone());
                records.writes += 1;
                Ok(())
            }
        }
    }
}

impl blocking::Store for MemoryStore {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        self.load_record(access)
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        self.replace_record(access, expected, record, durability)
    }
}

impl client::Store for MemoryStore {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        self.load_record(access)
    }

    async fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        self.replace_record(access, expected, record, durability)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use kontofux_fints::blocking::Store;

    fn access() -> AccessId {
        fixtures::setup().access().clone()
    }

    fn record(generation: u64) -> Record {
        Record::new(Generation::new(generation), vec![1, 2, 3])
    }

    #[test]
    fn replaces_only_the_expected_generation() {
        let mut store = MemoryStore::new();
        store.replace(&access(), None, &record(1), Durability::Required).unwrap();
        let error = store.replace(&access(), None, &record(2), Durability::Required).unwrap_err();
        assert_eq!(error.kind(), Kind::Conflict);
        store.replace(&access(), Some(Generation::FIRST), &record(2), Durability::Required).unwrap();
        assert_eq!(store.generation(&access()), Some(Generation::new(2)));
        assert_eq!(store.writes(), 2);
    }

    #[test]
    fn an_injected_write_fault_changes_nothing() {
        let mut store = MemoryStore::new();
        store.inject(StoreFault::Write(Kind::Io));
        assert_eq!(store.replace(&access(), None, &record(1), Durability::Required).unwrap_err().kind(), Kind::Io);
        assert_eq!(store.generation(&access()), None);
        store.replace(&access(), None, &record(1), Durability::Required).unwrap();
    }

    #[test]
    fn an_applied_write_reports_failure_but_is_stored() {
        let mut store = MemoryStore::new();
        store.inject(StoreFault::WriteApplied(Kind::Io));
        assert!(store.replace(&access(), None, &record(1), Durability::Required).is_err());
        assert_eq!(store.generation(&access()), Some(Generation::FIRST));
        // The writer still believes in "no record": its next write conflicts.
        assert_eq!(
            store.replace(&access(), None, &record(1), Durability::Required).unwrap_err().kind(),
            Kind::Conflict
        );
    }

    #[test]
    fn a_delayed_fault_lets_the_operations_before_it_through() {
        let mut store = MemoryStore::new();
        store.inject_after(1, StoreFault::Write(Kind::Io));
        store.replace(&access(), None, &record(1), Durability::Required).unwrap();
        let error = store.replace(&access(), Some(Generation::FIRST), &record(2), Durability::Required).unwrap_err();
        assert_eq!(error.kind(), Kind::Io);
        store.replace(&access(), Some(Generation::FIRST), &record(2), Durability::Required).unwrap();
    }

    #[test]
    fn a_load_fault_is_used_once() {
        let mut store = MemoryStore::new();
        store.inject(StoreFault::Load(Kind::Busy));
        assert_eq!(Store::load(&mut store, &access()).unwrap_err().kind(), Kind::Busy);
        assert_eq!(Store::load(&mut store, &access()).unwrap(), None);
    }

    #[test]
    fn clones_share_the_records() {
        let store = MemoryStore::new();
        let mut clone = store.clone();
        clone.replace(&access(), None, &record(1), Durability::Required).unwrap();
        assert!(store.record(&access()).is_some());
        assert!(store.remove(&access()).is_some());
        assert!(clone.record(&access()).is_none());
    }
}
