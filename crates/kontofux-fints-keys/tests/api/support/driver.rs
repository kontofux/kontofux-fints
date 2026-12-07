//! One interface over both drivers. Each method forwards to the method of
//! the same name of the driver, unchanged; for the async driver through the
//! testkit's runtime-free `block_on`.

use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{Login, Operation, SyncSummary, Synchronize};
use kontofux_fints::rah::{FetchedBankKeys, KeysChanged, KeysLocked, KeysSubmitted, LockReason, SignatureId};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::Step;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints::{Error, blocking, client};
use kontofux_fints_testkit::bank::MockBank;
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::executor::block_on;

/// The result of a call that may need the user (never, with RAH-10).
pub type Stepped<T, O> = Result<Step<T, O>, Error>;

/// The calls of an access a key-file application uses.
pub trait KeyDriver {
    fn state(&self) -> &AccessState;
    fn fetch_bank_keys(&mut self) -> Result<Reply<FetchedBankKeys>, Error>;
    fn submit_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysSubmitted>, Error>;
    fn synchronize(&mut self, credentials: &Credentials) -> Stepped<Reply<SyncSummary>, Synchronize>;
    fn synchronize_signature_id(&mut self, credentials: &Credentials) -> Result<Reply<Option<SignatureId>>, Error>;
    fn change_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysChanged>, Error>;
    fn lock_keys(&mut self, credentials: &Credentials, reason: LockReason) -> Result<Reply<KeysLocked>, Error>;
    fn open(&mut self, credentials: &Credentials) -> Stepped<Reply<()>, Login>;
    fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O>;
    fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error>;
    fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O>;
}

/// One of the two drivers.
pub trait Flavour {
    /// The driver's access, talking to a mock bank.
    type Access: KeyDriver;

    /// An access with a fixed clock and counting entropy.
    fn build(setup: Setup, bank: &MockBank, state: AccessState) -> Self::Access;
}

/// `kontofux_fints::blocking`.
pub struct Blocking;

/// `kontofux_fints::client`, run without a runtime.
pub struct Async;

impl Flavour for Blocking {
    type Access = blocking::Access<MockBank, MemoryStore>;

    fn build(setup: Setup, bank: &MockBank, state: AccessState) -> Self::Access {
        blocking::Access::builder(setup, bank.clone())
            .state(state)
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .build()
    }
}

impl Flavour for Async {
    type Access = client::Access<MockBank, MemoryStore>;

    fn build(setup: Setup, bank: &MockBank, state: AccessState) -> Self::Access {
        client::Access::builder(setup, bank.clone())
            .state(state)
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .build()
    }
}

impl KeyDriver for blocking::Access<MockBank, MemoryStore> {
    fn state(&self) -> &AccessState {
        self.state()
    }

    fn fetch_bank_keys(&mut self) -> Result<Reply<FetchedBankKeys>, Error> {
        self.fetch_bank_keys()
    }

    fn submit_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysSubmitted>, Error> {
        self.submit_keys(credentials)
    }

    fn synchronize(&mut self, credentials: &Credentials) -> Stepped<Reply<SyncSummary>, Synchronize> {
        self.synchronize(credentials)
    }

    fn synchronize_signature_id(&mut self, credentials: &Credentials) -> Result<Reply<Option<SignatureId>>, Error> {
        self.synchronize_signature_id(credentials)
    }

    fn change_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysChanged>, Error> {
        self.change_keys(credentials)
    }

    fn lock_keys(&mut self, credentials: &Credentials, reason: LockReason) -> Result<Reply<KeysLocked>, Error> {
        self.lock_keys(credentials, reason)
    }

    fn open(&mut self, credentials: &Credentials) -> Stepped<Reply<()>, Login> {
        self.open(credentials)
    }

    fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        self.execute(credentials, op)
    }

    fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        self.end(credentials)
    }

    fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        self.manage(credentials, op)
    }
}

impl KeyDriver for client::Access<MockBank, MemoryStore> {
    fn state(&self) -> &AccessState {
        self.state()
    }

    fn fetch_bank_keys(&mut self) -> Result<Reply<FetchedBankKeys>, Error> {
        block_on(self.fetch_bank_keys())
    }

    fn submit_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysSubmitted>, Error> {
        block_on(self.submit_keys(credentials))
    }

    fn synchronize(&mut self, credentials: &Credentials) -> Stepped<Reply<SyncSummary>, Synchronize> {
        block_on(self.synchronize(credentials))
    }

    fn synchronize_signature_id(&mut self, credentials: &Credentials) -> Result<Reply<Option<SignatureId>>, Error> {
        block_on(self.synchronize_signature_id(credentials))
    }

    fn change_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysChanged>, Error> {
        block_on(self.change_keys(credentials))
    }

    fn lock_keys(&mut self, credentials: &Credentials, reason: LockReason) -> Result<Reply<KeysLocked>, Error> {
        block_on(self.lock_keys(credentials, reason))
    }

    fn open(&mut self, credentials: &Credentials) -> Stepped<Reply<()>, Login> {
        block_on(self.open(credentials))
    }

    fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        block_on(self.execute(credentials, op))
    }

    fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        block_on(self.end(credentials))
    }

    fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        block_on(self.manage(credentials, op))
    }
}
