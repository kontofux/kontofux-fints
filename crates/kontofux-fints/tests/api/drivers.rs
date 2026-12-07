//! The drivers through the public API, with a transport that counts what it
//! is asked to send and refuses it as not sent (`Delivery::NotSent`): what
//! fails before any I/O sends nothing, and what would need the bank fails as
//! a retryable transport error that costs nothing (ARCHITECTURE §12.1,
//! §12.2, §15.2). Also: transports and stores chosen at run time, the state
//! in and out, and the store of an access (§11.1).
//!
//! Folded in from the former `tests/drivers.rs`. Its skeleton assertions
//! (an error for the missing implementation, nothing sent) are replaced by
//! the contract they stood in for: a refused transport is tried once and reported as
//! `Error::Transport` with `Delivery::NotSent`, retryable, dialog alive.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use std::collections::HashMap;
use std::sync::Mutex;

use kontofux_fints::Error;
use kontofux_fints::client::{BlockingStore, BoxStore, BoxStoreFuture, BoxTransport, DynStore};
use kontofux_fints::error::{DialogFate, SetupRequired};
use kontofux_fints::sca::Credentials;
use kontofux_fints::setup::AccessId;
use kontofux_fints::setup::{Product, Setup};
use kontofux_fints::state::{AccessState, SetupError};
use kontofux_fints::store::{self, Durability, Generation, Record};
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::types::{BankCode, Pin, ProductId, TanMethodId, UserId};
use kontofux_fints::{blocking, client};
use kontofux_fints_testkit::env::InsecureCountingEntropy;
use kontofux_fints_testkit::executor::block_on;

/// Counts the requests it is given and refuses each one.
#[derive(Clone, Default)]
struct Recorder {
    requests: Arc<AtomicUsize>,
}

impl Recorder {
    fn record(&self) -> transport::Error {
        self.requests.fetch_add(1, Ordering::SeqCst);
        transport::Error::new(Kind::Connect, Delivery::NotSent)
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl blocking::Transport for Recorder {
    fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(self.record())
    }
}

impl client::Transport for Recorder {
    async fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(self.record())
    }
}

fn setup() -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

fn credentials() -> Credentials {
    Credentials::from(Pin::new("12345".to_owned()))
}

/// A request the transport refused: tried once, nothing sent, the same
/// call can be made again (ARCHITECTURE §12.2).
fn not_sent(error: &Error) -> bool {
    matches!(error, Error::Transport(transport) if transport.delivery() == Delivery::NotSent)
        && error.is_retryable()
        && error.dialog() == DialogFate::Alive
}

#[test]
fn the_blocking_driver_tries_once_and_sends_nothing_before_it_may() {
    let recorder = Recorder::default();
    let mut access =
        blocking::Access::builder(setup(), recorder.clone()).entropy(InsecureCountingEntropy::default()).build();

    // Preconditions fail before any I/O.
    let error = access.open(&credentials()).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    let error = access.list_tan_media(&credentials()).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
    assert_eq!(recorder.requests(), 0);

    // What needs the bank goes to the transport once, and a refusal costs nothing.
    assert!(not_sent(&access.fetch_bank_parameters().unwrap_err()));
    assert!(not_sent(&access.synchronize(&credentials()).unwrap_err()));
    assert_eq!(recorder.requests(), 2);
}

#[test]
fn the_async_driver_tries_once_and_sends_nothing_before_it_may() {
    let recorder = Recorder::default();
    let mut access =
        client::Access::builder(setup(), recorder.clone()).entropy(InsecureCountingEntropy::default()).build();

    let error = block_on(access.open(&credentials())).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
    let error = block_on(access.list_tan_media(&credentials())).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
    assert_eq!(recorder.requests(), 0);

    assert!(not_sent(&block_on(access.fetch_bank_parameters()).unwrap_err()));
    assert!(not_sent(&block_on(access.synchronize(&credentials())).unwrap_err()));
    assert_eq!(recorder.requests(), 2);
}

#[test]
fn a_transport_can_be_chosen_at_run_time() {
    // Blocking: the trait is dyn-compatible.
    let recorder = Recorder::default();
    let boxed: Box<dyn blocking::Transport> = Box::new(recorder.clone());
    let mut access = blocking::Access::builder(setup(), boxed).entropy(InsecureCountingEntropy::default()).build();
    assert!(not_sent(&access.synchronize(&credentials()).unwrap_err()));

    // Async: any transport behind `BoxTransport`.
    let boxed = BoxTransport::new(recorder.clone());
    let mut access = client::Access::builder(setup(), boxed).entropy(InsecureCountingEntropy::default()).build();
    assert!(not_sent(&block_on(access.synchronize(&credentials())).unwrap_err()));
    assert_eq!(recorder.requests(), 2, "both reached the transport behind the box");
}

#[test]
fn boxed_async_transports_forward_requests_and_errors() {
    use kontofux_fints::client::Transport;

    let recorder = Recorder::default();
    let mut boxed = BoxTransport::new(recorder.clone());
    let error = block_on(boxed.round_trip(b"request")).unwrap_err();
    assert_eq!((error.kind(), error.delivery()), (Kind::Connect, Delivery::NotSent));
    assert_eq!(recorder.requests(), 1);
}

#[test]
fn the_state_goes_in_and_comes_out() {
    let state = AccessState::from_bytes(&AccessState::new().to_bytes()).unwrap();
    let mut access = blocking::Access::builder(setup(), Recorder::default())
        .entropy(InsecureCountingEntropy::default())
        .state(state)
        .build();
    assert_eq!(access.setup().bank().code(), "10010010");
    assert_eq!(access.state().revision(), 0);

    // Choices are decisions on the state: validated without I/O.
    let id = TanMethodId::new(912).unwrap();
    assert_eq!(access.select_tan_method(id), Err(SetupError::UnknownTanMethod(id)));

    let (state, recorder, _store) = access.into_parts();
    // The state now belongs to the access it was built into, and to no other.
    assert_eq!(state.access(), Some(setup().access()));
    assert_eq!(state.revision(), 0);
    assert_eq!(recorder.requests(), 0);
}

/// A store in memory, shared between the accesses of a test.
#[derive(Clone, Default)]
struct Memory {
    records: Arc<Mutex<HashMap<Vec<u8>, Record>>>,
}

impl Memory {
    fn generation(&self, access: &AccessId) -> Option<Generation> {
        self.records.lock().unwrap().get(&access.to_bytes()).map(Record::generation)
    }
}

impl blocking::Store for Memory {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.records.lock().unwrap().get(&access.to_bytes()).cloned())
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), store::Error> {
        if self.generation(access) != expected {
            return Err(store::Error::new(store::Kind::Conflict));
        }
        self.records.lock().unwrap().insert(access.to_bytes(), record.clone());
        Ok(())
    }
}

impl DynStore for Memory {
    fn load_dyn<'a>(&'a mut self, access: &'a AccessId) -> BoxStoreFuture<'a, Option<Record>> {
        Box::pin(async move { blocking::Store::load(self, access) })
    }

    fn replace_dyn<'a>(
        &'a mut self,
        access: &'a AccessId,
        expected: Option<Generation>,
        record: &'a Record,
        durability: Durability,
    ) -> BoxStoreFuture<'a, ()> {
        Box::pin(async move { blocking::Store::replace(self, access, expected, record, durability) })
    }
}

#[test]
fn an_access_with_a_store_keeps_its_record_there() {
    let memory = Memory::default();
    let mut access = blocking::Access::builder(setup(), Recorder::default())
        .entropy(InsecureCountingEntropy::default())
        .store(memory.clone())
        .load()
        .unwrap();
    assert!(access.orders_in_doubt().is_empty() && access.pending_challenge().is_none());
    assert!(memory.generation(setup().access()).is_none(), "loading writes nothing");

    // A call whose request was not sent is no persistence point.
    assert!(not_sent(&access.synchronize(&credentials()).unwrap_err()));
    assert!(memory.generation(setup().access()).is_none());
    // Saving creates the record of the access; saving again changes nothing.
    access.save().unwrap();
    assert_eq!(memory.generation(setup().access()), Some(Generation::FIRST));
    access.save().unwrap();
    assert_eq!(memory.generation(setup().access()), Some(Generation::FIRST));
    assert!(access.unsaved().is_none());

    // The next process starts from the store. Its state is the stored one,
    // bound to this access.
    let restarted = blocking::Access::builder(setup(), Recorder::default())
        .entropy(InsecureCountingEntropy::default())
        .store(memory.clone())
        .load()
        .unwrap();
    assert_eq!(restarted.state().access(), Some(setup().access()));

    // The record is refused for another user.
    let other = Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("other").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap();
    let record = memory.records.lock().unwrap().get(&setup().access().to_bytes()).cloned().unwrap();
    memory.records.lock().unwrap().insert(other.access().to_bytes(), record);
    let error = blocking::Access::builder(other, Recorder::default())
        .entropy(InsecureCountingEntropy::default())
        .store(memory)
        .load()
        .err()
        .unwrap();
    assert!(matches!(error, Error::WrongAccess), "{error}");
}

#[test]
fn the_async_driver_takes_blocking_boxed_and_dynamic_stores() {
    let memory = Memory::default();
    let builder = client::Access::builder(setup(), Recorder::default())
        .entropy(InsecureCountingEntropy::default())
        .store(BlockingStore(memory.clone()));
    let mut access = block_on(builder.load()).unwrap();
    block_on(access.save()).unwrap();
    assert_eq!(memory.generation(setup().access()), Some(Generation::FIRST));

    // Chosen at run time, without and with `Send` futures.
    let boxed = BoxStore::new(BlockingStore(memory.clone()));
    let mut second = block_on(
        client::Access::builder(setup(), Recorder::default())
            .entropy(InsecureCountingEntropy::default())
            .store(boxed)
            .load(),
    )
    .unwrap();
    let dynamic: Box<dyn DynStore + Send> = Box::new(memory.clone());
    let mut third = block_on(
        client::Access::builder(setup(), Recorder::default())
            .entropy(InsecureCountingEntropy::default())
            .store(dynamic)
            .load(),
    )
    .unwrap();
    assert!(not_sent(&block_on(second.synchronize(&credentials())).unwrap_err()));
    block_on(second.save()).unwrap();
    assert!(not_sent(&block_on(third.synchronize(&credentials())).unwrap_err()));
    block_on(third.save()).unwrap();
    assert_eq!(memory.generation(setup().access()), Some(Generation::FIRST), "nothing had changed");
}
