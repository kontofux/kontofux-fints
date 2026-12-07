//! Optional storage: what a driver needs from a store, without being one.
//!
//! The engine never stores anything. A driver always keeps a record of its
//! access: in the store it is given ([`crate::client::Store`],
//! [`crate::blocking::Store`]), or in a [`MemoryStore`] for the life of the
//! process, while the application keeps the bytes that must survive a
//! restart itself ([`AccessState::to_bytes`](crate::state::AccessState::to_bytes),
//! [`Challenge::to_bytes`](crate::sca::Challenge::to_bytes)). It writes the
//! record at the moments where it matters (docs/ARCHITECTURE.md §11.1):
//!
//! - the state after every answer of the bank that changed it, and before a
//!   call returns;
//! - a pending challenge before it is handed to the application;
//! - a write-ahead *intent* before a request that may execute an order is
//!   transmitted. It is cleared when the outcome is definite. An intent that
//!   is still there afterwards, also after a crash and a restart, is an
//!   order that **may or may not have been executed**
//!   (`Access::orders_in_doubt`);
//! - the fact that the bank accepted an order, in the write that clears its
//!   intent, until the application says it has taken note
//!   (`Access::accepted_orders`, `Access::acknowledge`). Without it, a crash
//!   between the bank's answer and the application's own bookkeeping would
//!   leave an executed order that nobody knows of.
//!
//! An intent names no payee and no amount. The application recognises its
//! order by the reference it gave the operation
//! ([`OrderRef`](crate::types::OrderRef)), which the record keeps.
//!
//! # One record per access
//!
//! A store keeps exactly one value per access: the *record*, an opaque byte
//! string that contains the state, the pending challenge and the open
//! intents together. The three can therefore never disagree with each other:
//! every change replaces the whole record in one step. The record names the
//! access it belongs to ([`AccessId`]); a record that
//! a store returns for another access is refused with
//! [`Error::WrongAccess`](crate::Error::WrongAccess).
//!
//! # Contract for implementors
//!
//! A store is a compare-and-swap register per access, nothing more:
//!
//! - `load` returns the record last stored for the access together with its
//!   [`Generation`], or `None`.
//! - `replace` stores a new record **only if** the generation in the store
//!   equals `expected` (`None`: no record exists yet), and fails with
//!   [`Kind::Conflict`] otherwise without changing anything. A second writer
//!   with an outdated copy thus fails instead of overwriting.
//! - `replace` is atomic: when it fails or the process dies in the middle,
//!   the old record or the new one is there, complete.
//! - `replace` is durable as its [`Durability`] asks: on `Ok` a
//!   [`Durability::Required`] write survives a crash; a
//!   [`Durability::BestEffort`] write may still be lost in a crash, together
//!   with the best-effort writes before it, but never partly, and never
//!   once a later `Required` write returned `Ok`. A store that makes every
//!   write durable keeps the contract.
//! - If a store cannot tell whether a replacement took effect, it reports
//!   the failure. Never the other way round: the driver stays on the safe
//!   side after a failure (it does not send the order), but it trusts an
//!   `Ok`. The price of such a failure is that the driver no longer knows
//!   the generation in the store: its later writes fail with
//!   [`Kind::Conflict`] until the access is loaded again.
//! - A record that is deleted and created again starts with the first
//!   generation again. A writer that still holds a generation of the old
//!   record is then not detected: delete the record of an access only when
//!   nothing uses it.
//! - The record contains no secrets (no PIN, no TAN, no keys). It does
//!   contain personal and payment data: protect it like other banking data
//!   and encrypt it where the application's other data is encrypted.
//! - Bound what is read, and report a failure honestly: the driver decides
//!   from it whether an order may be sent.
//!
//! # Which writes must be durable
//!
//! Each write names its [`Durability`]: `Required` for the write-ahead
//! intent before a request that may execute an order, and for the changes
//! the application asks for (`save`, `acknowledge`, `resolve`, discarding a
//! challenge); `BestEffort` for every other write (the state after an
//! answer, a pending challenge, the outcome of an order, and the intent
//! before the status request of a decoupled approval the record holds,
//! because the approval in the store already stands for its order). Losing a
//! best-effort write in a crash leaves the record on the safe side: an
//! intent that was not cleared shows the order as in doubt, never as not
//! sent, and state or a challenge of a reading call is fetched again. A
//! store may therefore make only the `Required` writes durable at once (for
//! example flush its database only for them), which is cheaper.
//!
//! # When the store fails
//!
//! - *Before a request that may execute an order*: the intent could not be
//!   written, so the request is **not sent**. The call fails with
//!   [`Error::Store`](crate::Error::Store) and the dialog stays usable.
//! - *After an answer of the bank arrived*: the answer is never dropped. The
//!   call returns its result; the failure is kept (`Access::unsaved`), noted
//!   on the reply ([`Diagnostic::NotSaved`](crate::feedback::Diagnostic::NotSaved))
//!   and the write is tried again at the next persistence point and by
//!   `Access::save`. What the store still holds is the conservative side: an
//!   intent that was not cleared shows up as an order in doubt.
//!
//! # Capacity
//!
//! The record never drops an order. Accepted orders stay until the
//! application acknowledges them, orders in doubt until it resolves them;
//! once there are [`Limits::max_order_records`](crate::limits::Limits::max_order_records)
//! of them together, a new order is refused before anything is sent
//! ([`Error::OrdersUnsettled`](crate::Error::OrdersUnsettled)).

use std::fmt;

use crate::setup::AccessId;

/// The version of the record a store holds for one access. Each successful
/// replacement stores the next generation, so a writer that still holds an
/// older one is detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Generation(u64);

impl Generation {
    /// The generation of the first record of an access.
    pub const FIRST: Self = Self(1);

    /// A generation read back from a store.
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number to store.
    pub fn get(self) -> u64 {
        self.0
    }

    /// The generation after this one.
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl fmt::Display for Generation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// How durable a write must be when [`replace`](crate::blocking::Store::replace)
/// returns `Ok` (see [Which writes must be durable](self#which-writes-must-be-durable)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Durability {
    /// The write must survive a crash: the driver sends an order next, or
    /// the application asked for it.
    Required,
    /// The write may be lost in a crash, completely, until a later
    /// `Required` write: losing it leaves the record on the safe side.
    BestEffort,
}

/// What a store holds for one access: the record and its generation.
///
/// The bytes are the library's own, versioned format and hold personal and
/// payment data: `Debug` prints generation and length only.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    generation: Generation,
    bytes: Vec<u8>,
}

impl Record {
    /// A record as read from, or to be written to, a store.
    pub fn new(generation: Generation, bytes: Vec<u8>) -> Self {
        Self { generation, bytes }
    }

    /// The generation of this record.
    pub fn generation(&self) -> Generation {
        self.generation
    }

    /// The record. Opaque to a store.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The record, without copying.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record").field("generation", &self.generation).field("len", &self.bytes.len()).finish()
    }
}

/// A store failure.
#[derive(Debug)]
pub struct Error {
    kind: Kind,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

/// What went wrong in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// The record in the store is not the generation the writer expected:
    /// another writer replaced it. Nothing was changed. The copy in memory
    /// is outdated; load the access again.
    Conflict,
    /// Another process holds the store's lock.
    Busy,
    /// What the store holds is damaged or is not a record.
    Corrupt,
    /// The record is larger than the store accepts.
    TooLarge,
    /// Reading or writing failed.
    Io,
    /// Anything else.
    Other,
}

impl Error {
    /// A failure of `kind`.
    pub fn new(kind: Kind) -> Self {
        Self { kind, source: None }
    }

    /// Attaches the underlying error.
    pub fn with_source(mut self, source: impl Into<Box<dyn std::error::Error + Send + Sync + 'static>>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// What went wrong.
    pub fn kind(&self) -> Kind {
        self.kind
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Conflict => "the stored record was replaced by another writer",
            Self::Busy => "the store is locked by another process",
            Self::Corrupt => "the stored record is damaged",
            Self::TooLarge => "the record is too large for the store",
            Self::Io => "reading or writing the store failed",
            Self::Other => "store failure",
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_deref().map(|source| source as &(dyn std::error::Error + 'static))
    }
}

/// The store of an access that is given none: the record in memory, for
/// the life of the process.
///
/// With it the access keeps its orders and its pending challenge as with
/// any store (`Access::orders_in_doubt`, `Access::accepted_orders`,
/// `Access::pending_challenge`), and the application keeps what must
/// survive a restart itself: the state
/// ([`AccessState::to_bytes`](crate::state::AccessState::to_bytes)) and a
/// pending challenge ([`Challenge::to_bytes`](crate::sca::Challenge::to_bytes)).
/// Keeps the contract of a store (compare-and-swap per access) and never
/// fails. A clone is another store with the same content.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    records: Vec<(AccessId, Record)>,
}

impl MemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// The record of `access`, if there is one.
    pub fn get(&self, access: &AccessId) -> Option<Record> {
        self.records.iter().find(|(owner, _)| owner == access).map(|(_, record)| record.clone())
    }

    /// Replaces the record of `access` if the store holds generation
    /// `expected` (`None`: none yet), as [`crate::blocking::Store::replace`]
    /// describes.
    ///
    /// # Errors
    ///
    /// [`Kind::Conflict`] if the store holds another generation; nothing
    /// changed then.
    pub fn put(&mut self, access: &AccessId, expected: Option<Generation>, record: &Record) -> Result<(), Error> {
        let position = self.records.iter().position(|(owner, _)| owner == access);
        let held = position.and_then(|index| self.records.get(index)).map(|(_, record)| record.generation());
        if held != expected {
            return Err(Error::new(Kind::Conflict));
        }
        let entry = (access.clone(), record.clone());
        match position.and_then(|index| self.records.get_mut(index)) {
            Some(slot) => *slot = entry,
            None => self.records.push(entry),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generations_count_up() {
        assert_eq!(Generation::FIRST.next(), Generation::new(2));
        assert_eq!(Generation::new(u64::MAX).next().get(), u64::MAX);
        assert!(Generation::FIRST < Generation::FIRST.next());
        assert_eq!(Generation::new(7).to_string(), "7");
    }

    #[test]
    fn a_record_is_not_printed() {
        let record = Record::new(Generation::FIRST, b"IBAN DE89".to_vec());
        assert_eq!(format!("{record:?}"), "Record { generation: Generation(1), len: 9 }");
        assert_eq!(record.bytes(), b"IBAN DE89");
        assert_eq!(record.generation(), Generation::FIRST);
        assert_eq!(record.into_bytes(), b"IBAN DE89");
    }

    #[test]
    fn a_failure_keeps_its_kind_and_source() {
        let error = Error::new(Kind::Io).with_source("disk full");
        assert_eq!(error.kind(), Kind::Io);
        assert_eq!(error.to_string(), "reading or writing the store failed");
        assert_eq!(std::error::Error::source(&error).unwrap().to_string(), "disk full");
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;
    use crate::types::{BankCode, UserId};

    fn access(user: &str) -> AccessId {
        AccessId::new(BankCode::germany("10010010").unwrap(), UserId::new(user).unwrap(), None)
    }

    #[test]
    fn the_memory_store_is_a_compare_and_swap_register_per_access() {
        let mut store = MemoryStore::new();
        let first = Record::new(Generation::FIRST, b"one".to_vec());
        store.put(&access("a"), None, &first).unwrap();
        assert_eq!(store.put(&access("a"), None, &first).unwrap_err().kind(), Kind::Conflict);
        let second = Record::new(Generation::FIRST.next(), b"two".to_vec());
        store.put(&access("a"), Some(Generation::FIRST), &second).unwrap();
        assert_eq!(store.get(&access("a")), Some(second));
        assert_eq!(store.get(&access("b")), None);
    }
}
