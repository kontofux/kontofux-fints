//! A request on the wire, and the only way forward from it.

use std::fmt;
use std::marker::PhantomData;

use zeroize::Zeroize;

use super::answer::unreadable;
use super::build::Sent;
use super::{Authenticated, Dialog, Exec, Flow, Operation, OrderIntent, Progress, Unsent};
use crate::env::Env;
use crate::error::Error;
use crate::outcome::{DoubtReason, InDoubt};
use crate::sca::Pending;
use crate::state::AccessState;
use crate::transport::{self, Delivery};
use crate::types::DialogId;
use crate::v3::message::MessageError;

/// What a request was built from, and what it gives back when it never
/// left the machine.
#[derive(Debug)]
pub enum Origin {
    /// The first message of a dialog, or a dialog end: nothing to give back.
    Fresh,
    /// A request in an open dialog.
    Dialog(Dialog<Authenticated>),
    /// The answer to a challenge.
    Answer(Pending),
}

/// What [`Flow::settle`] gets: the request as sent and what it was built
/// from.
#[derive(Debug)]
pub struct Exchange {
    pub(crate) sent: Sent,
    pub(crate) origin: Origin,
}

/// A request is on the wire. The only way forward is [`Transmit::receive`].
///
/// The request bytes contain the PIN of an authenticated dialog. They are
/// erased when this value is dropped and are not part of its `Debug` output.
#[must_use = "a request that is not sent and answered leaves the dialog unusable"]
pub struct Transmit<F: Flow> {
    pub(crate) request: Vec<u8>,
    pub(crate) order: Option<OrderIntent>,
    pub(crate) origin: Origin,
    /// What the engine needs to read the answer; `None` only for the stand-in
    /// requests of the drivers' unit tests.
    pub(crate) sent: Option<Box<Sent>>,
    pub(crate) flow: PhantomData<fn() -> F>,
}

impl<F: Flow> Transmit<F> {
    /// A request built by the engine.
    pub(crate) fn new(request: Vec<u8>, sent: Sent, origin: Origin, order: Option<OrderIntent>) -> Self {
        Self { request, order, origin, sent: Some(Box::new(sent)), flow: PhantomData }
    }

    /// The complete message to send to the bank. **Contains the PIN** of an
    /// authenticated dialog: do not log it.
    pub fn request(&self) -> &[u8] {
        &self.request
    }

    /// Processes the bank's answer.
    ///
    /// `response` is untrusted input. `keys` is what opens it ([`Flow::Keys`]):
    /// `()` in an anonymous dialog, otherwise the credentials the request
    /// was built with, whose security mechanism opens the answer's envelope
    /// (docs/ARCHITECTURE.md §6). Parameter data, the system id and learned
    /// behaviour in the answer update `state`; compare
    /// [`AccessState::revision`] to know whether to persist it.
    ///
    /// An `Err` means the dialog is over or its state is unknown. An error
    /// that arrives in an answer of the open dialog comes back with the
    /// dialog instead ([`Executed::outcome`](super::Executed::outcome)), so
    /// that it can be ended. Every error about an order that does not say it
    /// was certainly not executed is [`Error::InDoubt`].
    pub fn receive(
        mut self,
        response: &[u8],
        keys: F::Keys<'_>,
        state: &mut AccessState,
        env: &mut Env<'_>,
    ) -> Result<Progress<F>, Error> {
        // A stand-in request carries nothing to read an answer with: its
        // answer is unreadable, as one the engine cannot place.
        let Some(sent) = self.sent.take() else {
            let error = unreadable(MessageError::NoHead);
            return Err(match self.order.is_some() {
                true => Error::InDoubt(InDoubt::new(DoubtReason::UnreadableAnswer).with_cause(error)),
                false => error,
            });
        };
        let origin = std::mem::replace(&mut self.origin, Origin::Fresh);
        let mut sent = *sent;
        sent.received_on = Some(env.now.date());
        let exchange = Exchange { sent, origin };
        F::settle(exchange, response, keys, state)
    }

    /// Gives the request up after a transport failure and converts the
    /// failure into the engine's error. If the request may execute an order
    /// ([`Transmit::order`]) and may have been delivered, the result is
    /// [`Error::InDoubt`] ([`DoubtReason::NoAnswer`], or
    /// [`DoubtReason::Interrupted`] for a request the application cancelled
    /// in flight): the caller must not send the order again blindly.
    ///
    /// After [`Delivery::NotSent`] nothing has to be given up: keep the
    /// request and send it again, or take back what it was built from with
    /// [`Transmit::unsent`].
    pub fn transport_failed(self, error: transport::Error) -> Error {
        match &self.order {
            Some(order) if error.delivery() == Delivery::Unknown => {
                let reason = match error.kind() {
                    transport::Kind::Cancelled => DoubtReason::Interrupted,
                    _ => DoubtReason::NoAnswer,
                };
                let doubt = InDoubt::new(reason).with_reference(order.reference().cloned());
                Error::InDoubt(doubt.with_cause(Error::Transport(error)))
            }
            _ => Error::Transport(error),
        }
    }

    /// Set when the arrival of this request can execute an order: the order
    /// itself, the TAN that authorises it, or the status request of a
    /// decoupled approval. Record it durably *before* sending and clear the
    /// record when the outcome is definite; the drivers do that when they
    /// have a store (docs/ARCHITECTURE.md §11.1). The status request of an
    /// approval that is recorded already needs no durable write of its own:
    /// the recorded approval stands for the order until then.
    pub fn order(&self) -> Option<&OrderIntent> {
        self.order.as_ref()
    }

    /// Whether the request answers a challenge (a TAN, a status request, a
    /// payee decision).
    pub(crate) fn answers(&self) -> bool {
        matches!(self.origin, Origin::Answer(_))
    }

    /// The dialog the request belongs to; `None` for the message that opens
    /// one.
    pub fn dialog(&self) -> Option<&DialogId> {
        match &self.origin {
            Origin::Fresh => None,
            Origin::Dialog(dialog) => Some(dialog.id()),
            Origin::Answer(pending) => Some(pending.dialog().id()),
        }
    }
}

impl<O: Operation> Transmit<Exec<O>> {
    /// Takes back what the request was built from. **Only for a request of
    /// which nothing left the machine** (the transport reported
    /// [`Delivery::NotSent`], or it was never handed to one): the message
    /// number is not consumed and the dialog is as it was.
    pub fn unsent(mut self) -> Unsent<O> {
        match std::mem::replace(&mut self.origin, Origin::Fresh) {
            Origin::Fresh => Unsent::Nothing,
            Origin::Dialog(dialog) => Unsent::Dialog(dialog),
            Origin::Answer(pending) => Unsent::Challenge(pending.into_challenge()),
        }
    }
}

impl<F: Flow> Drop for Transmit<F> {
    fn drop(&mut self) {
        self.request.zeroize();
    }
}

impl<F: Flow> fmt::Debug for Transmit<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transmit").field("len", &self.request.len()).field("order", &self.order).finish_non_exhaustive()
    }
}
