//! What every contract test needs: both drivers behind one interface, a
//! mock bank per test, and the application code of `docs/GUIDE.md` that
//! answers challenges.

pub mod driver;
pub mod flow;
pub mod ui;

use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints::{Error, blocking, client};
use kontofux_fints_testkit::bank::MockBank;
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::executor::block_on;

pub use self::driver::Driver;

/// A store both drivers accept: the testkit's `MemoryStore` (with faults),
/// or the library's own.
pub trait TestStore: blocking::Store + client::Store {}

impl<S: blocking::Store + client::Store> TestStore for S {}

/// One of the two drivers. Every contract test is generic over it and runs
/// once with each ([`both_drivers!`]).
pub trait Flavour {
    /// The driver's access, talking to a mock bank.
    type Access<S: TestStore>: Driver;

    /// An access with its record in memory, a fixed clock and counting
    /// entropy.
    fn build(setup: Setup, bank: &MockBank, state: AccessState) -> Self::Access<MemoryStore>;

    /// An access with a store, loaded from it.
    fn load<S: TestStore>(setup: Setup, bank: &MockBank, store: S) -> Result<Self::Access<S>, Error>;
}

/// `kontofux_fints::blocking`.
pub struct Blocking;

/// `kontofux_fints::client`, run without a runtime.
pub struct Async;

impl Flavour for Blocking {
    type Access<S: TestStore> = blocking::Access<MockBank, S>;

    fn build(setup: Setup, bank: &MockBank, state: AccessState) -> Self::Access<MemoryStore> {
        blocking::Access::builder(setup, bank.clone())
            .state(state)
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .build()
    }

    fn load<S: TestStore>(setup: Setup, bank: &MockBank, store: S) -> Result<Self::Access<S>, Error> {
        blocking::Access::builder(setup, bank.clone())
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .store(store)
            .load()
    }
}

impl Flavour for Async {
    type Access<S: TestStore> = client::Access<MockBank, S>;

    fn build(setup: Setup, bank: &MockBank, state: AccessState) -> Self::Access<MemoryStore> {
        client::Access::builder(setup, bank.clone())
            .state(state)
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .build()
    }

    fn load<S: TestStore>(setup: Setup, bank: &MockBank, store: S) -> Result<Self::Access<S>, Error> {
        block_on(
            client::Access::builder(setup, bank.clone())
                .clock(FixedClock::default())
                .entropy(InsecureCountingEntropy::default())
                .store(store)
                .load(),
        )
    }
}

/// Runs each named generic test `fn name<F: Flavour>()` once per driver,
/// as `name::blocking` and `name::client`.
macro_rules! both_drivers {
    ($($test:ident),+ $(,)?) => {
        $(
            mod $test {
                #[test]
                fn blocking() {
                    super::$test::<$crate::support::Blocking>();
                }

                #[test]
                fn client() {
                    super::$test::<$crate::support::Async>();
                }
            }
        )+
    };
}
