//! Layer (f): the blocking driver.
//!
//! The same [`Access`] as in [`crate::client`], without `async`: every call
//! returns when the bank answered. Both drivers run the same sans-IO calls
//! of the crate-private `driver` module and differ only in whether a call
//! into the transport or the store is awaited, so they cannot diverge in
//! behaviour (docs/API.md §7). The types that carry no I/O ([`DialogState`],
//! the challenges, [`Intent`](crate::outcome::Intent)) are the very same
//! types.
//!
//! [`Access<T, S>`] is `Send` if `T` and `S` are, and not `Sync`; see
//! [`crate::client`] for the properties of the other types.

mod access;
mod calls;
// Tier 2 (docs/API.md §2): exempt from the documentation lints of the
// stable API.
#[cfg(feature = "unstable-rah")]
#[allow(clippy::missing_errors_doc)]
mod keys;
mod pages;
mod record;

pub use self::access::{Access, AccessBuilder};
pub use self::pages::Pages;
pub use crate::driver::DialogState;

use crate::cancel::CancelToken;
use crate::setup::AccessId;
use crate::store::{self, Durability, Generation, MemoryStore, Record};
use crate::transport;

/// Moves one message to the bank and returns the bank's message, blocking
/// the calling thread.
///
/// See [`crate::transport`] for the contract every transport must keep (the
/// request contains the PIN; timeouts; honest [`transport::Delivery`]).
///
/// The trait is dyn-compatible: `Box<dyn Transport>` is a transport.
pub trait Transport {
    /// Sends `request`, a complete FinTS message, and returns the response
    /// message, with the carrier encoding already removed.
    ///
    /// # Errors
    ///
    /// A [`transport::Error`] that says whether the request reached the bank
    /// ([`Delivery`](crate::transport::Delivery)); the contract in [`crate::transport`] says which
    /// delivery to report when.
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error>;

    /// [`Transport::round_trip`], given up as soon as `cancel` is cancelled
    /// ([`crate::cancel`]). The driver calls this one.
    ///
    /// The default sends nothing if `cancel` is already cancelled and
    /// otherwise runs [`Transport::round_trip`] to its end. A transport that
    /// can be interrupted (connecting, writing, waiting for the answer)
    /// overrides it and reports [`Kind::Cancelled`](crate::transport::Kind::Cancelled)
    /// with the delivery the contract in [`crate::transport`] asks for.
    ///
    /// # Errors
    ///
    /// As [`Transport::round_trip`]; [`Kind::Cancelled`](crate::transport::Kind::Cancelled)
    /// when cancelled.
    fn round_trip_cancellable(&mut self, request: &[u8], cancel: &CancelToken) -> Result<Vec<u8>, transport::Error> {
        if cancel.is_cancelled() {
            return Err(crate::cancel::refused());
        }
        self.round_trip(request)
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        (**self).round_trip(request)
    }

    fn round_trip_cancellable(&mut self, request: &[u8], cancel: &CancelToken) -> Result<Vec<u8>, transport::Error> {
        (**self).round_trip_cancellable(request, cancel)
    }
}

impl<T: Transport + ?Sized> Transport for &mut T {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        (**self).round_trip(request)
    }

    fn round_trip_cancellable(&mut self, request: &[u8], cancel: &CancelToken) -> Result<Vec<u8>, transport::Error> {
        (**self).round_trip_cancellable(request, cancel)
    }
}

/// Keeps the record of each access: a compare-and-swap register, blocking
/// the calling thread.
///
/// Without one an access keeps its record in a [`MemoryStore`], for the
/// life of the process. See [`crate::store`] for what a driver does with a
/// store and for the contract every store must keep (atomic and durable
/// replacement, conflict detection, no silent failure).
///
/// The trait is dyn-compatible: `Box<dyn Store>` is a store.
pub trait Store {
    /// The record last stored for `access`, with its generation; `None` if
    /// the store has none.
    ///
    /// # Errors
    ///
    /// A [`store::Error`] if the storage cannot be read; a record that is not there is `Ok(None)`,
    /// not an error.
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error>;

    /// Replaces the record of `access` by `record`, **only if** the store
    /// holds generation `expected` (`None`: no record yet). Otherwise fails
    /// with [`store::Kind::Conflict`] and changes nothing.
    ///
    /// Atomic, and durable as `durability` asks: on `Ok` a
    /// [`store::Durability::Required`] record
    /// survives a crash; on any failure the old one is still there,
    /// complete. See [`crate::store`] for which writes need what.
    ///
    /// # Errors
    ///
    /// [`store::Kind::Conflict`] if the stored generation is not
    /// `expected` (nothing is written); another [`store::Error`] if the write failed. The contract
    /// in [`crate::store`] says what a failed write may leave behind.
    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error>;
}

impl<S: Store + ?Sized> Store for Box<S> {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        (**self).load(access)
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        (**self).replace(access, expected, record, durability)
    }
}

impl<S: Store + ?Sized> Store for &mut S {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        (**self).load(access)
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        (**self).replace(access, expected, record, durability)
    }
}

impl Store for MemoryStore {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.get(access))
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), store::Error> {
        self.put(access, expected, record)
    }
}
