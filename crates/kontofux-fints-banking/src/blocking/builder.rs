//! Building a [`Bank`]: configuration, then the saved state or a store.

use kontofux_fints::blocking::AccessBuilder;
use kontofux_fints::cancel::CancelToken;
use kontofux_fints::env::{Clock, Entropy, EntropyChoice, Set, Unset};
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints::trace::{TraceLevel, TraceSink};
use kontofux_fints_formats::Limits;

use super::{Bank, Store};
use crate::error::Error;
use crate::plan::{Facade, SharedClock};

/// Builds a [`Bank`]: [`Bank::builder`].
#[must_use]
pub struct BankBuilder<T, S = MemoryStore, E = Unset> {
    pub(super) access: AccessBuilder<T, S, E>,
    pub(super) clock: SharedClock,
    pub(super) limits: Limits,
}

impl<T, S, E> BankBuilder<T, S, E> {
    /// The state saved before ([`Bank::state_bytes`]). With a store that
    /// has a record of the access, the record's state wins.
    ///
    /// # Errors
    ///
    /// [`Error::State`] if the bytes are no saved state of this version.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let saved = bank.state_bytes();
    /// let restored = Bank::builder(mock.setup(), mock.clone()).state(&saved)?.build();
    /// assert_eq!(restored.tan_methods().len(), bank.tan_methods().len());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn state(mut self, saved: &[u8]) -> Result<Self, Error> {
        let state = AccessState::from_bytes(saved).map_err(Error::State)?;
        self.access = self.access.state(state);
        Ok(self)
    }

    /// Replaces the system clock, for deterministic tests. The access and
    /// the facade (dates of documents, execution dates) share it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let fixed = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn clock(mut self, clock: impl Clock + Send + Sync + 'static) -> Self {
        self.clock = SharedClock::new(clock);
        self.access = self.access.clock(self.clock.clone());
        self
    }

    /// Replaces the operating system's randomness by another
    /// cryptographically secure generator (the contract of [`Entropy`]).
    /// Tests use a deterministic one; never outside tests.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_testkit::env::InsecureCountingEntropy;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let counted = Bank::builder(mock.setup(), mock.clone()).entropy(InsecureCountingEntropy::default()).build();
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn entropy(self, entropy: impl Entropy + Send + 'static) -> BankBuilder<T, S, Set> {
        BankBuilder { access: self.access.entropy(entropy), clock: self.clock, limits: self.limits }
    }

    /// Traces the messages at `level` into `sink` (redacted).
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::env::{TraceLevel, TraceSink};
    /// struct Log;
    /// impl TraceSink for Log {
    ///     fn record(&mut self, _event: &kontofux_fints_banking::env::TraceEvent<'_>) {}
    /// }
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let traced = Bank::builder(mock.setup(), mock.clone()).trace(TraceLevel::Redacted, Log).build();
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn trace(mut self, level: TraceLevel, sink: impl TraceSink + Send + 'static) -> Self {
        self.access = self.access.trace(level, sink);
        self
    }

    /// The token that cancels the calls of the bank, from another thread
    /// ([`CancelToken`], [`Bank::set_cancel_token`]). A cancelled call sends
    /// nothing more; a request in flight is given up where the transport
    /// honours the token (`kontofux-fints-http` does). An order whose request
    /// may have left is then [`Error::InDoubt`](crate::Error::InDoubt), one
    /// cancelled before it left is not executed
    /// ([`Error::Transport`](crate::Error::Transport) of kind
    /// [`Cancelled`](crate::transport::Kind::Cancelled), not sent).
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::CancelToken;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// let cancel = CancelToken::new();
    /// let bank = Bank::builder(mock.setup(), mock.clone()).cancel_token(cancel.clone()).build();
    /// // On another thread, when the user presses "Cancel":
    /// cancel.cancel();
    /// assert!(bank.cancel_token().is_cancelled());
    /// ```
    pub fn cancel_token(mut self, token: CancelToken) -> Self {
        self.access = self.access.cancel_token(token);
        self
    }

    /// Bounds the documents the facade collects and reads (statements,
    /// depot statements, status reports). Default: `Limits::default()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::statement::Limits;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let mut limits = Limits::default();
    /// limits.max_len = 4 << 20;
    /// let bounded = Bank::builder(mock.setup(), mock.clone()).document_limits(limits).build();
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn document_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Keeps the record of the access (state, orders, pending challenge) in
    /// `store` (the file store of `kontofux-fints-store-fs`, or the
    /// application's own); finish with [`BankBuilder::load`].
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_testkit::store::MemoryStore;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// // A real application: `FileStore::open(app_data_dir)?` (kontofux-fints-store-fs).
    /// let stored = Bank::builder(mock.setup(), mock.clone()).store(MemoryStore::new()).load()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn store<S2: Store>(self, store: S2) -> BankBuilder<T, S2, E> {
        BankBuilder { access: self.access.store(store), clock: self.clock, limits: self.limits }
    }
}

impl<T, E: EntropyChoice> BankBuilder<T, MemoryStore, E> {
    /// Finishes the bank access, without a store of the application's.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let built = Bank::builder(mock.setup(), mock.clone()).build();
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn build(self) -> Bank<T, MemoryStore> {
        Bank { access: self.access.build(), facade: Facade::new(self.clock, self.limits) }
    }
}

impl<T, S: Store, E: EntropyChoice> BankBuilder<T, S, E> {
    /// Loads the record from the store and finishes the bank access.
    /// Nothing is sent to the bank. Afterwards look at
    /// [`Bank::orders_in_doubt`], [`Bank::accepted_orders`] and
    /// [`Bank::pending_challenge`]: a previous run may have left any of them.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the store cannot be read, [`Error::State`] if the
    /// record cannot be understood, [`Error::Other`] if it belongs to
    /// another access.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_testkit::store::MemoryStore;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let loaded = Bank::builder(mock.setup(), mock.clone()).store(MemoryStore::new()).load()?;
    /// assert!(loaded.orders_in_doubt().is_empty() && loaded.pending_challenge().is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn load(self) -> Result<Bank<T, S>, Error> {
        let access = self.access.load()?;
        Ok(Bank { access, facade: Facade::new(self.clock, self.limits) })
    }
}
