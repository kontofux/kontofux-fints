//! What every contract test needs: both facades behind one interface, a
//! mock bank per test with an access that is set up, and the application
//! code of `docs/GUIDE.md` that answers challenges.

pub mod documents;
pub mod facade;
pub mod flow;

use kontofux_fints::sca::Step;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints::{blocking, client};
use kontofux_fints_banking::statement::Limits;
use kontofux_fints_testkit::bank::MockBank;
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::executor::block_on;
use kontofux_fints_testkit::fixtures;

pub use self::facade::Facade;

/// A store both facades accept: the testkit's `MemoryStore`, or none.
pub trait TestStore: blocking::Store + client::Store {}

impl<S: blocking::Store + client::Store> TestStore for S {}

/// One of the two facades. Every contract test is generic over it and runs
/// once with each ([`both_facades!`]).
pub trait Flavour {
    /// The facade's `Bank`, talking to a mock bank.
    type Bank<S: TestStore>: Facade;

    /// A facade with `setup` and `state` talking to `mock`, without a
    /// store, with a fixed clock, counting entropy and the document bounds
    /// `limits`.
    fn built(setup: Setup, mock: &MockBank, state: AccessState, limits: Limits) -> Self::Bank<MemoryStore>;

    /// [`Flavour::built`] with the mock bank's own setup.
    fn bank(mock: &MockBank, state: AccessState) -> Self::Bank<MemoryStore> {
        Self::built(mock.setup(), mock, state, Limits::default())
    }

    /// As [`Flavour::bank`], with `store` holding the access's record.
    fn stored<S: TestStore>(
        mock: &MockBank,
        state: AccessState,
        store: S,
    ) -> Result<Self::Bank<S>, kontofux_fints_banking::Error>;
}

/// `kontofux_fints_banking::blocking`.
pub struct Blocking;

/// `kontofux_fints_banking::client`, run without a runtime.
pub struct Async;

impl Flavour for Blocking {
    type Bank<S: TestStore> = kontofux_fints_banking::blocking::Bank<MockBank, S>;

    fn built(setup: Setup, mock: &MockBank, state: AccessState, limits: Limits) -> Self::Bank<MemoryStore> {
        kontofux_fints_banking::blocking::Bank::builder(setup, mock.clone())
            .state(&state.to_bytes())
            .expect("the state")
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .document_limits(limits)
            .build()
    }

    fn stored<S: TestStore>(
        mock: &MockBank,
        state: AccessState,
        store: S,
    ) -> Result<Self::Bank<S>, kontofux_fints_banking::Error> {
        let builder = kontofux_fints_banking::blocking::Bank::builder(mock.setup(), mock.clone())
            .state(&state.to_bytes())
            .expect("the state")
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .store(store);
        builder.load()
    }
}

impl Flavour for Async {
    type Bank<S: TestStore> = kontofux_fints_banking::client::Bank<MockBank, S>;

    fn built(setup: Setup, mock: &MockBank, state: AccessState, limits: Limits) -> Self::Bank<MemoryStore> {
        kontofux_fints_banking::client::Bank::builder(setup, mock.clone())
            .state(&state.to_bytes())
            .expect("the state")
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .document_limits(limits)
            .build()
    }

    fn stored<S: TestStore>(
        mock: &MockBank,
        state: AccessState,
        store: S,
    ) -> Result<Self::Bank<S>, kontofux_fints_banking::Error> {
        let builder = kontofux_fints_banking::client::Bank::builder(mock.setup(), mock.clone())
            .state(&state.to_bytes())
            .expect("the state")
            .clock(FixedClock::default())
            .entropy(InsecureCountingEntropy::default())
            .store(store);
        block_on(builder.load())
    }
}

/// The state of an access to `mock` after the first-time setup
/// (GUIDE, "Setup"): synchronised, the first TAN method chosen. Done with
/// the protocol library's blocking access, so that the tests of the facade
/// start from a known state.
pub fn prepared(mock: &MockBank) -> AccessState {
    let credentials = fixtures::credentials();
    let mut access = blocking::Access::builder(mock.setup(), mock.clone())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .build();
    if let Step::Challenge(mut challenge) = access.synchronize(&credentials).expect("synchronize") {
        loop {
            match access.resume(&credentials, flow::answer(challenge)).expect("synchronize with a challenge") {
                // The synchronisation ends its dialog itself.
                Step::Done(_) => break,
                Step::Challenge(next) => challenge = next,
            }
        }
    }
    let method = access.state().tan_methods().first().expect("a TAN method").id();
    access.select_tan_method(method).expect("select the TAN method");
    access.into_parts().0
}

/// Runs each named generic test `fn name<F: Flavour>()` once per facade,
/// as `name::blocking` and `name::client`.
macro_rules! both_facades {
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
