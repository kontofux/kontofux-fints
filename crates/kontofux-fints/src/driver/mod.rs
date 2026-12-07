//! What the async and the blocking driver share: everything except the calls
//! into the transport and into the store (docs/API.md §7).
//!
//! Every call of an access is a sans-IO computation over the [`Machine`]: it
//! returns [`Next`], which is either its result or one effect (send this
//! request, write this record) together with what to do with the effect's
//! result. The two drivers each perform the effects in a loop of a dozen
//! lines, the only code that differs between them; all decisions, the
//! write-ahead record of orders and the ownership of the dialog are here,
//! once, and unit-tested with scripted inputs (`tests`).
//!
//! - [`exchange`]: one request with its persistence points.
//! - `persist`: when the record is written and what a failed write means.
//! - [`slot`]: the one dialog the access owns.
//! - [`calls`]: the calls of an access, built from the above.

pub(crate) mod calls;
mod exchange;
mod flows;
mod next;
mod persist;
mod slot;
#[cfg(test)]
mod tests;

pub(crate) use self::next::{Next, Outbound};
pub use self::slot::DialogState;

use std::sync::Arc;

use self::slot::Slot;
use crate::cancel::CancelToken;
use crate::dialog::{Flow, Progress, Transmit};
use crate::env::{Clock, Entropy, EntropyChoice, Env, SystemClock};
use crate::error::Error;
use crate::feedback::ReturnCode;
use crate::journal::Journal;
use crate::setup::{AccessId, Setup};
use crate::state::AccessState;
use crate::store::{self, Record};
use crate::trace::{Direction, TraceEvent, TraceLevel, TraceSink};
use crate::v3::message::render;

/// Everything an access knows besides its transport and its store: setup,
/// state, the record of orders and the one dialog of the access.
pub(crate) struct Machine {
    pub(crate) setup: Setup,
    pub(crate) state: AccessState,
    clock: Box<dyn Clock + Send + Sync>,
    entropy: Box<dyn Entropy + Send>,
    trace: Option<(TraceLevel, Box<dyn TraceSink + Send>)>,
    /// Held once here and once by the dialog inside a challenge the
    /// application holds: the access knows whether that challenge is still
    /// alive, or was dropped and with it its dialog.
    seat: Arc<()>,
    /// The one dialog of the access.
    slot: Slot,
    /// The record: state, pending challenge, orders. Always there; the
    /// store makes it durable.
    journal: Journal,
    /// The record of the last write the store refused, until one succeeds.
    last_refused: Option<Record>,
    /// The state the access was built with belongs to another access.
    foreign_state: bool,
    /// Checked before every request and handed to a blocking transport
    /// ([`crate::cancel`]).
    pub(crate) cancel: CancelToken,
}

/// Collects the parts of a [`Machine`]; the entropy source is given when it
/// is finished (the drivers' builders keep it in their type, so that a
/// builder without one cannot be finished without the `getrandom` feature).
pub(crate) struct MachineBuilder {
    setup: Setup,
    state: AccessState,
    clock: Box<dyn Clock + Send + Sync>,
    trace: Option<(TraceLevel, Box<dyn TraceSink + Send>)>,
    cancel: CancelToken,
}

impl Machine {
    /// Fills `buffer` from the access's entropy source.
    pub(crate) fn fill_random(&mut self, buffer: &mut [u8]) -> Result<(), crate::env::EntropyError> {
        self.entropy.fill(buffer)
    }
}

impl MachineBuilder {
    pub(crate) fn new(setup: Setup) -> Self {
        Self { setup, state: AccessState::new(), clock: Box::new(SystemClock), trace: None, cancel: CancelToken::new() }
    }

    pub(crate) fn access(&self) -> &AccessId {
        self.setup.access()
    }

    pub(crate) fn state(&mut self, state: AccessState) {
        self.state = state;
    }

    pub(crate) fn clock(&mut self, clock: impl Clock + Send + Sync + 'static) {
        self.clock = Box::new(clock);
    }

    pub(crate) fn trace(&mut self, level: TraceLevel, sink: impl TraceSink + Send + 'static) {
        self.trace = Some((level, Box::new(sink)));
    }

    pub(crate) fn cancel_token(&mut self, token: CancelToken) {
        self.cancel = token;
    }

    fn finish(self, entropy: impl EntropyChoice, state: AccessState, journal: Journal, foreign_state: bool) -> Machine {
        Machine {
            setup: self.setup,
            state,
            clock: self.clock,
            entropy: entropy.into_source(),
            trace: self.trace,
            seat: Arc::new(()),
            slot: Slot::Idle,
            journal,
            last_refused: None,
            foreign_state,
            cancel: self.cancel,
        }
    }

    /// An access whose store has no record yet, without I/O. A state that
    /// was never used is bound to the access; a state of another access
    /// makes every call that would use it fail with [`Error::WrongAccess`].
    pub(crate) fn build(mut self, entropy: impl EntropyChoice) -> Machine {
        let mut state = std::mem::take(&mut self.state);
        let foreign_state = !state.bind(self.setup.access());
        let journal = Journal::new(self.setup.access().clone());
        self.finish(entropy, state, journal, foreign_state)
    }

    /// An access whose store returned `record` for it. The state in the
    /// record wins over the one given to the builder, which only seeds an
    /// access the store does not know yet.
    pub(crate) fn load(mut self, record: Option<&Record>, entropy: impl EntropyChoice) -> Result<Machine, Error> {
        let access = self.setup.access().clone();
        let (journal, stored) = match record {
            Some(record) => Journal::decode(&access, record, self.clock.now(), self.setup.limits())?,
            None => (Journal::new(access.clone()), None),
        };
        let mut state = stored.unwrap_or_else(|| std::mem::take(&mut self.state));
        if !state.bind(&access) {
            return Err(Error::WrongAccess);
        }
        Ok(self.finish(entropy, state, journal, false))
    }
}

impl Machine {
    /// The access the record belongs to, for the store.
    pub(crate) fn access(&self) -> &AccessId {
        self.setup.access()
    }

    /// Reports one message to the trace sink, if there is one, at its
    /// level (docs/ARCHITECTURE.md §15.3): the size only, or the message
    /// rendered through the segment schema with secrets removed and personal
    /// fields replaced.
    pub(crate) fn trace(&mut self, direction: Direction, message: &[u8]) {
        let Some((level, sink)) = &mut self.trace else { return };
        let mut rendering = match *level {
            TraceLevel::Off => return,
            TraceLevel::Structure => None,
            TraceLevel::Redacted => Some(render(message, self.setup.limits())),
            #[cfg(feature = "unredacted-trace")]
            TraceLevel::Full => Some(unredacted(message)),
        };
        sink.record(&TraceEvent::new(direction, message.len(), rendering.as_deref()));
        // The full rendering holds the PIN and TANs.
        if let Some(text) = rendering.as_mut() {
            zeroize::Zeroize::zeroize(text);
        }
    }

    /// Runs `build` with the time and the entropy of the access.
    pub(crate) fn with_env<T>(&mut self, build: impl FnOnce(&Setup, &AccessState, &mut Env<'_>) -> T) -> T {
        let mut env = Env::new(self.clock.now(), &mut *self.entropy);
        build(&self.setup, &self.state, &mut env)
    }

    /// Whether a synchronisation that `error` ended is to be made again: the
    /// bank refused the one-step login for missing strong authentication
    /// (9075, Codes B.4), and its answer allowed exactly one method, which
    /// is chosen now (PINTAN B.4.3.1). `weak` says the failed attempt was
    /// one-step.
    pub(crate) fn synchronize_again<T>(&self, weak: bool, result: &Result<T, Error>) -> bool {
        // Never after a refused PIN: every attempt counts towards the lock.
        let sca_missing = |error: &Error| {
            !matches!(error, Error::WrongPin(_) | Error::AccessLocked(_))
                && error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::SCA_MISSING))
        };
        weak && self.state.selected_tan_method().is_some() && result.as_ref().err().is_some_and(sca_missing)
    }

    /// Refuses to work with a state of another access.
    pub(crate) fn ready(&self) -> Result<(), Error> {
        if self.foreign_state { Err(Error::WrongAccess) } else { Ok(()) }
    }

    /// Feeds one bank answer into the engine, opened with `keys`.
    pub(crate) fn receive<F: Flow>(
        &mut self,
        transmit: Transmit<F>,
        response: &[u8],
        keys: F::Keys<'_>,
    ) -> Result<Progress<F>, Error> {
        self.trace(Direction::Received, response);
        let mut env = Env::new(self.clock.now(), &mut *self.entropy);
        transmit.receive(response, keys, &mut self.state, &mut env)
    }

    /// Why the store is behind what the access knows, if it is.
    pub(crate) fn unsaved(&self) -> Option<&store::Error> {
        self.journal.failure()
    }
}

/// The message as sent, read as ISO 8859-1, in one allocation that never
/// grows (every byte is at most two bytes of UTF-8), so that the copy of the
/// PIN it holds is erased with it.
#[cfg(feature = "unredacted-trace")]
fn unredacted(message: &[u8]) -> String {
    let mut text = String::with_capacity(message.len().saturating_mul(2));
    text.extend(message.iter().map(|byte| char::from(*byte)));
    text
}
