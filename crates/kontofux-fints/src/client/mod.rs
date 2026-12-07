//! Layer (f): the asynchronous driver.
//!
//! [`Access`] combines the sans-IO engine with a [`Transport`] and a
//! [`Store`]. It needs no particular runtime: the only things it awaits are
//! the transport and the store. The blocking twin is [`crate::blocking`];
//! both run the same sans-IO calls of the crate-private `driver` module, so
//! they cannot diverge in behaviour (docs/API.md §7).
//!
//! The application supplies three things and the library knows none of them:
//! storage, user interface (it receives challenges as values) and the
//! transport. An access always keeps a record of its orders and its pending
//! challenge, with the write-ahead intent of every order it is about to
//! send ([`crate::store`]): in the store it is given, or in a
//! [`MemoryStore`] for the life of the process, while the application keeps
//! the bytes itself ([`AccessState::to_bytes`](crate::state::AccessState::to_bytes),
//! [`Challenge::to_bytes`](crate::sca::Challenge::to_bytes)).
//!
//! # `Send` and `Sync`
//!
//! - [`Access<T, S>`] is `Send` if `T` and `S` are. It is not `Sync`: it is
//!   used through `&mut`, one call at a time.
//! - Every challenge, the [`AccessState`](crate::state::AccessState) and the
//!   replies are plain data: `Send` and `Sync`.
//! - The futures returned by the methods of [`Access`] are `Send` if the
//!   transport, the store and the futures of their methods are.
//! - The clock, the entropy source and the trace sink an access is built
//!   with must be `Send` (the clock also `Sync`: the banking facade shares
//!   it). That keeps every access `Send` without a type parameter per
//!   component, so it can move between the threads of a work-stealing
//!   executor. A single-threaded executor or WebAssembly loses nothing:
//!   their ordinary types are `Send`; a component that would hold a
//!   non-`Send` handle (an `Rc`, a JavaScript value) calls the platform
//!   instead of holding it.
//!
//! # Cancellation
//!
//! Dropping a future of this module while a request is in flight abandons
//! the dialog: nothing is left half-updated, the dialog of the access is
//! closed ([`DialogState::Closed`]), and the
//! [`AccessState`](crate::state::AccessState) is as it was after the last
//! answer that was processed. If the request carried an order, the order
//! may or may not have reached the bank: its write-ahead intent is in the
//! record, listed in [`Access::orders_in_doubt`] with
//! [`DoubtReason::Interrupted`](crate::outcome::DoubtReason::Interrupted),
//! now and after a restart. Let the user check the account before
//! submitting again. A future dropped while the store is being written
//! leaves the store with the old or the new record, never with half of one
//! (that is the store's contract). The access cannot know which: if the
//! write did take effect, its later writes fail with
//! [`store::Kind::Conflict`], an order is then not sent ([`Error::Store`](crate::Error::Store)),
//! and the access has to be loaded again. What the store holds in that case
//! is the conservative record (an intent that was written stays written).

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

use std::future::Future;
use std::pin::Pin as PinBox;

use crate::blocking;
use crate::setup::AccessId;
use crate::store::{self, Durability, Generation, MemoryStore, Record};
use crate::transport;

/// Moves one message to the bank and returns the bank's message.
///
/// See [`crate::transport`] for the contract every transport must keep (the
/// request contains the PIN; timeouts; honest [`transport::Delivery`]).
///
/// The returned future carries no `Send` bound, so single-threaded executors
/// and WebAssembly work. This form of trait is not dyn-compatible; for a
/// transport chosen at run time see [`BoxTransport`] and [`DynTransport`].
pub trait Transport {
    /// Sends `request`, a complete FinTS message, and returns the response
    /// message, with the carrier encoding already removed.
    fn round_trip(&mut self, request: &[u8]) -> impl Future<Output = Result<Vec<u8>, transport::Error>>;
}

/// The boxed future of a dynamic transport.
pub type BoxFuture<'a> = PinBox<Box<dyn Future<Output = Result<Vec<u8>, transport::Error>> + Send + 'a>>;

/// The dyn-compatible form of [`Transport`], for transports chosen at run
/// time whose futures must be `Send` (multi-threaded executors).
///
/// Implement it by hand, boxing the future, and use `Box<dyn DynTransport +
/// Send>` as the transport of an [`Access`]:
///
/// ```
/// use kontofux_fints::client::{BoxFuture, DynTransport, Transport};
/// use kontofux_fints::transport::{Delivery, Error, Kind};
///
/// struct Offline;
///
/// impl DynTransport for Offline {
///     fn round_trip_dyn<'a>(&'a mut self, _request: &'a [u8]) -> BoxFuture<'a> {
///         Box::pin(async { Err(Error::new(Kind::Connect, Delivery::NotSent)) })
///     }
/// }
///
/// fn usable_as_transport(_: impl Transport + Send) {}
/// let boxed: Box<dyn DynTransport + Send> = Box::new(Offline);
/// usable_as_transport(boxed);
/// ```
pub trait DynTransport {
    /// Like [`Transport::round_trip`], with a boxed, `Send` future.
    fn round_trip_dyn<'a>(&'a mut self, request: &'a [u8]) -> BoxFuture<'a>;
}

impl<D: DynTransport + ?Sized> Transport for Box<D> {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        (**self).round_trip_dyn(request).await
    }
}

type LocalFuture<'a> = PinBox<Box<dyn Future<Output = Result<Vec<u8>, transport::Error>> + 'a>>;

trait ErasedTransport {
    fn round_trip_erased<'a>(&'a mut self, request: &'a [u8]) -> LocalFuture<'a>;
}

impl<T: Transport> ErasedTransport for T {
    fn round_trip_erased<'a>(&'a mut self, request: &'a [u8]) -> LocalFuture<'a> {
        Box::pin(self.round_trip(request))
    }
}

/// Any [`Transport`] behind a box, for choosing the transport at run time.
///
/// Works with every transport, at the price of one allocation per request.
/// It is not `Send`, because the future of an arbitrary transport need not
/// be; where `Send` is required, implement [`DynTransport`] instead.
pub struct BoxTransport<'t> {
    inner: Box<dyn ErasedTransport + 't>,
}

impl<'t> BoxTransport<'t> {
    /// Boxes `transport`.
    pub fn new(transport: impl Transport + 't) -> Self {
        Self { inner: Box::new(transport) }
    }
}

impl std::fmt::Debug for BoxTransport<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BoxTransport")
    }
}

impl Transport for BoxTransport<'_> {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.inner.round_trip_erased(request).await
    }
}

/// Keeps the record of each access: a compare-and-swap register.
///
/// Without one an access keeps its record in a [`MemoryStore`], for the
/// life of the process. See [`crate::store`] for what a driver does with a
/// store and for the contract every store must keep (atomic and durable
/// replacement, conflict detection, no silent failure).
///
/// The returned futures carry no `Send` bound. This form of trait is not
/// dyn-compatible; for a store chosen at run time see [`BoxStore`] and
/// [`DynStore`]. A store that only exists in blocking form (such as a file
/// store) can be wrapped in [`BlockingStore`].
pub trait Store {
    /// The record last stored for `access`, with its generation; `None` if
    /// the store has none.
    fn load(&mut self, access: &AccessId) -> impl Future<Output = Result<Option<Record>, store::Error>>;

    /// Replaces the record of `access` by `record`, **only if** the store
    /// holds generation `expected` (`None`: no record yet). Otherwise fails
    /// with [`store::Kind::Conflict`] and changes nothing.
    ///
    /// Atomic, and durable as `durability` asks: on `Ok` a
    /// [`store::Durability::Required`] record
    /// survives a crash; on any failure, and when the future is dropped
    /// half-way, the old or the new record is there, complete. See
    /// [`crate::store`] for which writes need what.
    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> impl Future<Output = Result<(), store::Error>>;
}

impl Store for MemoryStore {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.get(access))
    }

    async fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), store::Error> {
        self.put(access, expected, record)
    }
}

impl<T: Transport> Transport for &mut T {
    fn round_trip(&mut self, request: &[u8]) -> impl Future<Output = Result<Vec<u8>, transport::Error>> {
        (**self).round_trip(request)
    }
}

impl<S: Store> Store for &mut S {
    fn load(&mut self, access: &AccessId) -> impl Future<Output = Result<Option<Record>, store::Error>> {
        (**self).load(access)
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> impl Future<Output = Result<(), store::Error>> {
        (**self).replace(access, expected, record, durability)
    }
}

/// A boxed, `Send` future of a dynamic store.
pub type BoxStoreFuture<'a, T> = PinBox<Box<dyn Future<Output = Result<T, store::Error>> + Send + 'a>>;

/// The dyn-compatible form of [`Store`], for stores chosen at run time whose
/// futures must be `Send`. Implement it by hand, boxing the futures, and use
/// `Box<dyn DynStore + Send>` as the store of an [`Access`].
pub trait DynStore {
    /// Like [`Store::load`], with a boxed, `Send` future.
    fn load_dyn<'a>(&'a mut self, access: &'a AccessId) -> BoxStoreFuture<'a, Option<Record>>;

    /// Like [`Store::replace`], with a boxed, `Send` future.
    fn replace_dyn<'a>(
        &'a mut self,
        access: &'a AccessId,
        expected: Option<Generation>,
        record: &'a Record,
        durability: Durability,
    ) -> BoxStoreFuture<'a, ()>;
}

impl<D: DynStore + ?Sized> Store for Box<D> {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        (**self).load_dyn(access).await
    }

    async fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        (**self).replace_dyn(access, expected, record, durability).await
    }
}

type LocalStoreFuture<'a, T> = PinBox<Box<dyn Future<Output = Result<T, store::Error>> + 'a>>;

trait ErasedStore {
    fn load_erased<'a>(&'a mut self, access: &'a AccessId) -> LocalStoreFuture<'a, Option<Record>>;

    fn replace_erased<'a>(
        &'a mut self,
        access: &'a AccessId,
        expected: Option<Generation>,
        record: &'a Record,
        durability: Durability,
    ) -> LocalStoreFuture<'a, ()>;
}

impl<S: Store> ErasedStore for S {
    fn load_erased<'a>(&'a mut self, access: &'a AccessId) -> LocalStoreFuture<'a, Option<Record>> {
        Box::pin(self.load(access))
    }

    fn replace_erased<'a>(
        &'a mut self,
        access: &'a AccessId,
        expected: Option<Generation>,
        record: &'a Record,
        durability: Durability,
    ) -> LocalStoreFuture<'a, ()> {
        Box::pin(self.replace(access, expected, record, durability))
    }
}

/// Any [`Store`] behind a box, for choosing the store at run time.
///
/// Works with every store, at the price of one allocation per call. It is
/// not `Send`, because the futures of an arbitrary store need not be; where
/// `Send` is required, implement [`DynStore`] instead.
pub struct BoxStore<'s> {
    inner: Box<dyn ErasedStore + 's>,
}

impl<'s> BoxStore<'s> {
    /// Boxes `store`.
    pub fn new(store: impl Store + 's) -> Self {
        Self { inner: Box::new(store) }
    }
}

impl std::fmt::Debug for BoxStore<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BoxStore")
    }
}

impl Store for BoxStore<'_> {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        self.inner.load_erased(access).await
    }

    async fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        self.inner.replace_erased(access, expected, record, durability).await
    }
}

/// A [`blocking::Store`] used from the async driver: each call runs the
/// blocking store to completion on the task that awaits it.
///
/// **This blocks the executor thread** for the duration of the store's I/O
/// (for a file store: a write and its `fsync`). That is acceptable on a
/// thread of its own or for a command-line tool; it is not on a user
/// interface thread or a shared runtime worker. There, implement [`Store`]
/// with the runtime's own means of running blocking work instead.
///
/// How often it blocks: once per persistence point (docs/ARCHITECTURE.md
/// §11.1). A status request for the decoupled approval of an order costs two writes, the
/// write-ahead before it (the answered challenge turns into an order in
/// doubt) and the new pending challenge after it; neither can be left out
/// without losing the order if the process dies in between.
#[derive(Debug, Clone)]
pub struct BlockingStore<S>(pub S);

impl<S: blocking::Store> Store for BlockingStore<S> {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        self.0.load(access)
    }

    async fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        self.0.replace(access, expected, record, durability)
    }
}
