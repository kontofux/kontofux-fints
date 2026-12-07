//! The steps of a call: its result, or one effect for the driver to perform
//! and what to do with the effect's result (docs/API.md §7).
//!
//! A call is written as plain functions that return [`Next`]. Each effect
//! carries its continuation, which takes the [`Machine`] and the effect's
//! result and returns the next step; a call is therefore never in a state
//! it cannot go on from. Both drivers run the same loop:
//!
//! ```text
//! loop {
//!     next = match next {
//!         Next::Ready(value) => return value,
//!         Next::Send(request, then) => { let answer = transport.round_trip(request.bytes()) [.await]; then(machine, request, answer) }
//!         Next::Persist(write, then) => { let done = store.replace(…, write.expected(), write.record()) [.await]; then(machine, write, done) }
//!     }
//! }
//! ```
//!
//! A future of the async driver that is dropped between two steps drops the
//! continuation with everything it holds (the request, the dialog). What the
//! machine recorded before the effect stays: the dialog slot says a request
//! was in flight, and an order's write-ahead intent says
//! [`DoubtReason::Interrupted`](crate::outcome::DoubtReason::Interrupted).

use zeroize::Zeroizing;

use super::Machine;
use crate::journal::Write;
use crate::store;
use crate::transport;

/// A request on its way to the transport: a copy of the message, erased
/// when it is dropped (it holds the PIN).
pub(crate) struct Outbound(Zeroizing<Vec<u8>>);

impl Outbound {
    pub(crate) fn new(request: &[u8]) -> Self {
        Self(Zeroizing::new(request.to_vec()))
    }

    /// The message to send.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }
}

/// What to do with the transport's result.
pub(crate) type OnSent<'a, T> =
    Box<dyn FnOnce(&mut Machine, Outbound, Result<Vec<u8>, transport::Error>) -> Next<'a, T> + Send + 'a>;

/// What to do with the store's result.
pub(crate) type OnPersisted<'a, T> =
    Box<dyn FnOnce(&mut Machine, Write, Result<(), store::Error>) -> Next<'a, T> + Send + 'a>;

/// The next step of a call that yields `T`.
#[must_use = "a call does nothing until its effects are performed"]
pub(crate) enum Next<'a, T> {
    /// The call is done.
    Ready(T),
    /// Send the request and hand the result to the continuation.
    Send(Outbound, OnSent<'a, T>),
    /// Write the record and hand the result to the continuation.
    Persist(Write, OnPersisted<'a, T>),
}

impl<'a, T: 'a> Next<'a, T> {
    /// Goes on with `then` once this step chain has its result: the
    /// sequencing of two parts of a call.
    pub(crate) fn then<U: 'a>(
        self,
        m: &mut Machine,
        then: impl FnOnce(&mut Machine, T) -> Next<'a, U> + Send + 'a,
    ) -> Next<'a, U> {
        match self {
            Self::Ready(value) => then(m, value),
            Self::Send(request, first) => {
                Next::Send(request, Box::new(move |m, request, answer| first(m, request, answer).then(m, then)))
            }
            Self::Persist(write, first) => {
                Next::Persist(write, Box::new(move |m, write, done| first(m, write, done).then(m, then)))
            }
        }
    }

    /// The result converted by `convert`, once there is one.
    pub(crate) fn map<U: 'a>(self, m: &mut Machine, convert: impl FnOnce(T) -> U + Send + 'a) -> Next<'a, U> {
        self.then(m, move |_, value| Next::Ready(convert(value)))
    }
}
