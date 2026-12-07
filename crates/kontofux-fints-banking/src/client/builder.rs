//! The async twin of [`crate::blocking`]'s builder: the same calls with `async`.

use kontofux_fints::cancel::CancelToken;
use kontofux_fints::client::AccessBuilder;
use kontofux_fints::env::{Clock, Entropy, EntropyChoice, Set, Unset};
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints::trace::{TraceLevel, TraceSink};
use kontofux_fints_formats::Limits;

use super::{Bank, Store};
use crate::error::Error;
use crate::plan::{Facade, SharedClock};

/// Builds a [`Bank`]: [`Bank::builder`]; the twin of
/// [`blocking::BankBuilder`](crate::blocking::BankBuilder).
#[must_use]
pub struct BankBuilder<T, S = MemoryStore, E = Unset> {
    pub(super) access: AccessBuilder<T, S, E>,
    pub(super) clock: SharedClock,
    pub(super) limits: Limits,
}

impl<T, S, E> BankBuilder<T, S, E> {
    /// The async twin of [`blocking::BankBuilder::state`](crate::blocking::BankBuilder::state).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn state(mut self, saved: &[u8]) -> Result<Self, Error> {
        let state = AccessState::from_bytes(saved).map_err(Error::State)?;
        self.access = self.access.state(state);
        Ok(self)
    }

    /// The async twin of [`blocking::BankBuilder::clock`](crate::blocking::BankBuilder::clock).
    pub fn clock(mut self, clock: impl Clock + Send + Sync + 'static) -> Self {
        self.clock = SharedClock::new(clock);
        self.access = self.access.clock(self.clock.clone());
        self
    }

    /// The async twin of [`blocking::BankBuilder::entropy`](crate::blocking::BankBuilder::entropy).
    pub fn entropy(self, entropy: impl Entropy + Send + 'static) -> BankBuilder<T, S, Set> {
        BankBuilder { access: self.access.entropy(entropy), clock: self.clock, limits: self.limits }
    }

    /// The async twin of [`blocking::BankBuilder::trace`](crate::blocking::BankBuilder::trace).
    pub fn trace(mut self, level: TraceLevel, sink: impl TraceSink + Send + 'static) -> Self {
        self.access = self.access.trace(level, sink);
        self
    }

    /// The async twin of [`blocking::BankBuilder::cancel_token`](crate::blocking::BankBuilder::cancel_token):
    /// checked before every request; a request in flight is interrupted by
    /// dropping the call's future.
    pub fn cancel_token(mut self, token: CancelToken) -> Self {
        self.access = self.access.cancel_token(token);
        self
    }

    /// The async twin of [`blocking::BankBuilder::document_limits`](crate::blocking::BankBuilder::document_limits).
    pub fn document_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The async twin of [`blocking::BankBuilder::store`](crate::blocking::BankBuilder::store).
    pub fn store<S2: Store>(self, store: S2) -> BankBuilder<T, S2, E> {
        BankBuilder { access: self.access.store(store), clock: self.clock, limits: self.limits }
    }
}

impl<T, E: EntropyChoice> BankBuilder<T, MemoryStore, E> {
    /// The async twin of [`blocking::BankBuilder::build`](crate::blocking::BankBuilder::build).
    pub fn build(self) -> Bank<T, MemoryStore> {
        Bank { access: self.access.build(), facade: Facade::new(self.clock, self.limits) }
    }
}

impl<T, S: Store, E: EntropyChoice> BankBuilder<T, S, E> {
    /// The async twin of [`blocking::BankBuilder::load`](crate::blocking::BankBuilder::load).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn load(self) -> Result<Bank<T, S>, Error> {
        let access = self.access.load().await?;
        Ok(Bank { access, facade: Facade::new(self.clock, self.limits) })
    }
}
