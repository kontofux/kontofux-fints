//! The access and its builder. Every call is one line: it hands the
//! machine's computation to `Access::run`, the loop that performs its
//! effects (docs/API.md §7).

use super::Store;
use crate::cancel::CancelToken;
use crate::driver::{DialogState, Machine, MachineBuilder};
use crate::env::{Clock, Entropy, EntropyChoice, Set, Unset};
use crate::error::Error;
use crate::setup::Setup;
use crate::state::{AccessState, SetupError};
use crate::store::MemoryStore;
use crate::trace::{TraceLevel, TraceSink};
use crate::types::{TanMediumName, TanMethodId};

/// One access to a bank: setup, state, transport and store, and the one
/// dialog of the access.
///
/// The access owns its dialog: [`Access::open`] opens it, [`Access::execute`]
/// and [`Access::pages`] work in it, [`Access::end`] ends it. A call that
/// returns a challenge suspends the dialog inside the challenge until
/// [`Access::resume`] answers it, whichever call it came from.
///
/// The access always keeps a record of its orders and its pending challenge
/// ([`crate::store`]): in `S`, or in a [`MemoryStore`] when the application
/// gives no store. The credentials are passed to every call that needs them
/// and are never stored.
pub struct Access<T, S = MemoryStore> {
    pub(super) machine: Machine,
    pub(super) transport: T,
    pub(super) store: S,
}

/// Builds an [`Access`].
///
/// `E` records whether the application chose an entropy source
/// ([`AccessBuilder::entropy`]). Without the feature `getrandom` a builder
/// is finished only with one: forgetting it does not compile.
///
/// ```compile_fail
/// # #[cfg(feature = "getrandom")] compile_error!("with `getrandom` the default is the operating system's");
/// fn finish<T>(builder: kontofux_fints::blocking::AccessBuilder<T>) {
///     let _ = builder.build(); // no `build` without an entropy source
/// }
/// ```
#[must_use]
pub struct AccessBuilder<T, S = MemoryStore, E = Unset> {
    machine: MachineBuilder,
    transport: T,
    store: S,
    entropy: E,
}

impl<T, S, E> AccessBuilder<T, S, E> {
    /// The state to start from: [`AccessState::new`] for a first-time setup
    /// (the default), or a state loaded with [`AccessState::from_bytes`].
    /// With a store that has a record of the access, the record's state
    /// wins.
    pub fn state(mut self, state: AccessState) -> Self {
        self.machine.state(state);
        self
    }

    /// Replaces the system clock, for deterministic tests.
    pub fn clock(mut self, clock: impl Clock + Send + Sync + 'static) -> Self {
        self.machine.clock(clock);
        self
    }

    /// The entropy source: a cryptographically secure generator (the
    /// contract of [`Entropy`]). With the feature `getrandom` the default is
    /// the operating system's; without it this call is required, and a
    /// builder without it cannot be finished.
    pub fn entropy(self, entropy: impl Entropy + Send + 'static) -> AccessBuilder<T, S, Set> {
        AccessBuilder {
            machine: self.machine,
            transport: self.transport,
            store: self.store,
            entropy: Set::new(entropy),
        }
    }

    /// Reports every message sent and received to `sink`, redacted according
    /// to `level`. The sink observes; it cannot influence the protocol.
    pub fn trace(mut self, level: TraceLevel, sink: impl TraceSink + Send + 'static) -> Self {
        self.machine.trace(level, sink);
        self
    }

    /// The token that cancels the calls of the access ([`crate::cancel`]);
    /// without one, a token nobody else holds. Cancelling it, for example from
    /// another thread, interrupts the running call: before its next request,
    /// and in flight where the transport honours it
    /// ([`Transport::round_trip_cancellable`](super::Transport::round_trip_cancellable)).
    pub fn cancel_token(mut self, token: CancelToken) -> Self {
        self.machine.cancel_token(token);
        self
    }

    /// Keeps the record of the access in `store`, durably: the state, a
    /// pending challenge and the orders ([`crate::store`]). Finish with
    /// [`AccessBuilder::load`].
    pub fn store<S2: Store>(self, store: S2) -> AccessBuilder<T, S2, E> {
        AccessBuilder { machine: self.machine, transport: self.transport, store, entropy: self.entropy }
    }
}

impl<T, E: EntropyChoice> AccessBuilder<T, MemoryStore, E> {
    /// Finishes an access that keeps its record in memory only. No I/O
    /// happens before the first call on it.
    ///
    /// A state that belongs to another access than the setup describes is
    /// not used: every call that would need it fails with
    /// [`Error::WrongAccess`].
    pub fn build(self) -> Access<T, MemoryStore> {
        Access { machine: self.machine.build(self.entropy), transport: self.transport, store: self.store }
    }
}

impl<T, S: Store, E: EntropyChoice> AccessBuilder<T, S, E> {
    /// Loads the record of the access from the store and finishes the
    /// access. Nothing is sent to the bank.
    ///
    /// Afterwards, look at [`Access::orders_in_doubt`],
    /// [`Access::accepted_orders`] and [`Access::pending_challenge`]: a
    /// previous run may have left any of them.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the store cannot be read, [`Error::State`] if the
    /// record cannot be understood, [`Error::WrongAccess`] if the record, or
    /// the state given to the builder, belongs to another access.
    pub fn load(mut self) -> Result<Access<T, S>, Error> {
        let record = self.store.load(self.machine.access()).map_err(Error::Store)?;
        let machine = self.machine.load(record.as_ref(), self.entropy)?;
        Ok(Access { machine, transport: self.transport, store: self.store })
    }
}

impl<T> Access<T, MemoryStore> {
    /// Starts an access from its configuration and a transport.
    pub fn builder(setup: Setup, transport: T) -> AccessBuilder<T, MemoryStore> {
        AccessBuilder { machine: MachineBuilder::new(setup), transport, store: MemoryStore::new(), entropy: Unset }
    }
}

impl<T, S> Access<T, S> {
    /// The configuration.
    pub fn setup(&self) -> &Setup {
        &self.machine.setup
    }

    /// The token that cancels the calls of the access ([`crate::cancel`]).
    pub fn cancel_token(&self) -> &CancelToken {
        &self.machine.cancel
    }

    /// Replaces the token that cancels the calls of the access, for example
    /// after a cancelled call: a token stays cancelled ([`crate::cancel`]).
    pub fn set_cancel_token(&mut self, token: CancelToken) {
        self.machine.cancel = token;
    }

    /// Fills `buffer` from the access's entropy source (the one it was built
    /// with, [`AccessBuilder::entropy`] or the operating system's): for values an
    /// application derives from the access that must not repeat, such as
    /// the message id of a payment document.
    ///
    /// # Errors
    ///
    /// [`EntropyError`](crate::env::EntropyError) if the entropy source failed; `buffer` is then
    /// not to be used.
    pub fn fill_random(&mut self, buffer: &mut [u8]) -> Result<(), crate::env::EntropyError> {
        self.machine.fill_random(buffer)
    }

    /// The current state. Without a store of its own, the application
    /// persists it when [`AccessState::revision`] changed.
    pub fn state(&self) -> &AccessState {
        &self.machine.state
    }

    /// Gives the state, the transport and the store back.
    pub fn into_parts(self) -> (AccessState, T, S) {
        (self.machine.state, self.transport, self.store)
    }

    /// The state of the dialog of the access: none, open, or suspended by a
    /// challenge the application holds.
    pub fn dialog_state(&self) -> DialogState {
        self.machine.dialog_state()
    }

    /// Chooses the TAN method for future dialogs
    /// ([`AccessState::select_tan_method`]). No I/O: the choice is written
    /// at the next persistence point or by [`Access::save`].
    ///
    /// # Errors
    ///
    /// [`SetupError`](crate::state::SetupError) if the access is not synchronised or the method is
    /// not one of [`AccessState::tan_methods`](crate::state::AccessState::tan_methods); nothing
    /// changes then.
    pub fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), SetupError> {
        self.machine.state.select_tan_method(id)
    }

    /// Chooses the TAN medium for future dialogs
    /// ([`AccessState::select_tan_medium`]). No I/O, as for the method.
    ///
    /// # Errors
    ///
    /// [`SetupError`](crate::state::SetupError) if the access is not synchronised or the bank knows
    /// no such medium; nothing changes then.
    pub fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), SetupError> {
        self.machine.state.select_tan_medium(name)
    }

    /// Asks for fresh bank and user parameter data with the next dialog
    /// ([`AccessState::refresh_parameters`]); the system id and the choices
    /// stay. No I/O.
    pub fn refresh_parameters(&mut self) {
        self.machine.state.refresh_parameters();
    }
}

impl<T, S> std::fmt::Debug for Access<T, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Access")
            .field("setup", &self.machine.setup)
            .field("dialog", &self.machine.dialog_state())
            .finish_non_exhaustive()
    }
}
