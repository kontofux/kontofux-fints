//! Both drivers are the same driver: everything but the calls into
//! transport and store lives in the shared sans-IO calls (API.md §7), so
//! with the same clock and entropy they send the same bytes, request for
//! request, and write the same records, write for write, through the same
//! flow, also when it fails.

use std::sync::{Arc, Mutex};

use kontofux_fints::setup::AccessId;
use kontofux_fints::store::{self, Durability, Generation, MemoryStore, Record};
use kontofux_fints::transport::Delivery;
use kontofux_fints::{blocking, client};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockTanMethod, PayeeOutcome, Sca, Scenario, Transaction};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::executor::block_on;
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::record::{Recorder, Recording};

use crate::support::Driver;
use crate::support::flow::{self, transfer};

/// A bank that needs every kind of challenge on the way: a login TAN, a
/// payee check to confirm, and a decoupled approval after one poll.
fn eventful() -> Scenario {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    Scenario::new()
        .tan_method(method)
        .login_sca(kontofux_fints_testkit::bank::Sca::Required)
        .payee_check(PayeeOutcome::NoMatch)
}

/// Set up, log in, transfer, log out: the application of the guide.
fn flow_with<D: Driver>(access: &mut D) {
    flow::set_up(access);
    flow::login(access);
    flow::run(access, transfer(1)).unwrap();
    access.end(&fixtures::credentials()).unwrap();
}

/// One write: the generation the writer expected and the record.
type Written = (Option<Generation>, Vec<u8>);

/// A store that keeps every write.
#[derive(Clone, Default)]
struct Writes(Arc<Mutex<(MemoryStore, Vec<Written>)>>);

impl Writes {
    fn take(&self) -> Vec<Written> {
        std::mem::take(&mut self.0.lock().unwrap().1)
    }

    fn put(&self, access: &AccessId, expected: Option<Generation>, record: &Record) -> Result<(), store::Error> {
        let mut inner = self.0.lock().unwrap();
        inner.1.push((expected, record.bytes().to_vec()));
        inner.0.put(access, expected, record)
    }
}

impl blocking::Store for Writes {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.0.lock().unwrap().0.get(access))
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

impl client::Store for Writes {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.0.lock().unwrap().0.get(access))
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

/// What a run of the flow sent and wrote.
type Run = (Recording, Vec<Written>);

fn blocking_run(scenario: fn() -> Scenario) -> Run {
    let recorder = Recorder::new(MockBank::new(scenario()));
    let handle = recorder.handle();
    let writes = Writes::default();
    let mut access = blocking::Access::builder(MockBank::new(scenario()).setup(), recorder)
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .store(writes.clone())
        .load()
        .unwrap();
    flow_with(&mut access);
    (handle.recording(), writes.take())
}

fn async_run(scenario: fn() -> Scenario) -> Run {
    let recorder = Recorder::new(MockBank::new(scenario()));
    let handle = recorder.handle();
    let writes = Writes::default();
    let builder = client::Access::builder(MockBank::new(scenario()).setup(), recorder);
    let mut access = block_on(
        builder.clock(FixedClock::default()).entropy(InsecureCountingEntropy::default()).store(writes.clone()).load(),
    )
    .unwrap();
    flow_with(&mut access);
    (handle.recording(), writes.take())
}

fn requests(recording: &Recording) -> Vec<Vec<u8>> {
    recording.exchanges().iter().map(|exchange| exchange.request().to_vec()).collect()
}

#[test]
fn both_drivers_send_the_same_bytes_and_write_the_same_records_through_every_kind_of_challenge() {
    let ((blocking, blocking_writes), (async_, async_writes)) = (blocking_run(eventful), async_run(eventful));

    assert!(blocking.exchanges().len() >= 6, "the flow went through: {}", blocking.exchanges().len());
    assert!(requests(&blocking) == requests(&async_), "the drivers sent different requests");
    assert!(blocking_writes.len() >= 6, "the record was written: {}", blocking_writes.len());
    assert!(blocking_writes == async_writes, "the drivers wrote different records");
}

/// The transfer's answer is lost: the order is in doubt, the dialog gone.
fn failing() -> Scenario {
    Scenario::new()
        .sca(Transaction::CreditTransfer, Sca::Exempt)
        .fault(At::Transaction(Transaction::CreditTransfer), Fault::ConnectionLost(Delivery::Unknown))
}

/// Set up, log in, a transfer whose answer is lost, log in again.
fn failing_flow<D: Driver>(access: &mut D) {
    flow::set_up(access);
    flow::login(access);
    flow::run(access, transfer(1)).unwrap_err();
    flow::login(access);
    access.end(&fixtures::credentials()).unwrap();
}

#[test]
fn both_drivers_record_a_failure_alike() {
    let (blocking_writes, async_writes) = (Writes::default(), Writes::default());
    let setup = MockBank::new(failing()).setup();

    let builder = blocking::Access::builder(setup.clone(), MockBank::new(failing()));
    let blocking = builder.clock(FixedClock::default()).entropy(InsecureCountingEntropy::default());
    failing_flow(&mut blocking.store(blocking_writes.clone()).load().unwrap());
    let builder = client::Access::builder(setup, MockBank::new(failing()));
    let async_ = builder.clock(FixedClock::default()).entropy(InsecureCountingEntropy::default());
    failing_flow(&mut block_on(async_.store(async_writes.clone()).load()).unwrap());

    let (blocking, async_) = (blocking_writes.take(), async_writes.take());
    assert!(!blocking.is_empty() && blocking == async_, "the drivers wrote different records");
}
