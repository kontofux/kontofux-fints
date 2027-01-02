//! A challenge as the engine and the drivers handle it: what a suspended
//! operation needs to go on ([`Suspended`]), a challenge without its
//! operation type ([`Pending`]) and a challenge with the user's reaction
//! ([`Resume`]).

use std::fmt;
use std::marker::PhantomData;

use super::PayeeCheck;
use super::{Challenge, DecoupledChallenge, DecoupledInner, PayeeChallenge, PayeeInner, TanChallenge, TanInner};
use crate::dialog::{Authenticated, Dialog, Next, Operation, OperationKind, OrderIntent, OrderStage};
use crate::error::Error;
use crate::state::StateError;
use crate::types::{DialogId, OrderRef, SegmentId, Tan};

/// What a suspended operation needs to go on: the dialog and how to
/// continue the request in it.
pub(crate) struct Suspended {
    pub(crate) kind: OperationKind,
    /// The request segment of a [`crate::op::Custom`] operation
    /// ([`Operation::SEGMENT`](crate::dialog::Operation::SEGMENT)).
    pub(crate) segment: Option<(SegmentId, u16)>,
    pub(crate) dialog: Dialog<Authenticated>,
    /// How the suspended request goes on.
    pub(crate) next: Next,
    /// The application's reference of the suspended order, if it gave one.
    pub(crate) reference: Option<OrderRef>,
    /// The bank's id of the order the suspended request acts on (a change
    /// or a cancellation), for its result.
    pub(crate) acts_on: Option<String>,
    /// The Verification of Payee result that belongs to the order, for its
    /// receipt [VOP C.10.7.1.1].
    pub(crate) payee: Option<PayeeCheck>,
    /// The dialog belongs to a call that has a dialog of its own (a
    /// synchronisation, the TAN media, a management transaction): the
    /// driver ends it once the suspended operation is done, also after a
    /// restart.
    pub(crate) alone: bool,
    /// Why the last answer to this challenge was not sent, if that happened.
    /// Only in memory: it is not part of the persisted challenge.
    pub(crate) not_sent: Option<Box<Error>>,
}

impl Suspended {
    /// The order of a decoupled approval that is given up unanswered
    /// (cancelled, discarded): in doubt, because the user may have approved
    /// it on the other device already (PINTAN B.4.2.2). Stage
    /// [`OrderStage::Authorisation`] for the dialog's next message, which is
    /// never sent. `None` for a challenge that suspends no order.
    pub(crate) fn approval_in_doubt(&self) -> Option<OrderIntent> {
        let order = self.kind.is_order() && self.next.answer().is_some();
        if !order {
            return None;
        }
        let dialog = &self.dialog;
        let intent = OrderIntent::new(self.kind, OrderStage::Authorisation, dialog.id().clone(), dialog.next_message);
        Some(intent.with_reference(self.reference.clone()))
    }
}

impl fmt::Debug for Suspended {
    /// The continuation names the bank's order reference: not printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Suspended")
            .field("kind", &self.kind)
            .field("segment", &self.segment)
            .field("dialog", self.dialog.id())
            .field("reference", &self.reference)
            .field("not_sent", &self.not_sent.is_some())
            .finish_non_exhaustive()
    }
}

/// A challenge without its operation type: what a [`Resume`] and a request
/// built from it carry, so that an answer that was never sent can become
/// the challenge again.
#[derive(Debug)]
pub(crate) enum Pending {
    Tan(Box<TanInner>),
    Decoupled(Box<DecoupledInner>),
    Payee(Box<PayeeInner>),
}

impl Pending {
    pub(crate) fn suspended(&self) -> &Suspended {
        match self {
            Self::Tan(inner) => &inner.suspended,
            Self::Decoupled(inner) => &inner.suspended,
            Self::Payee(inner) => &inner.suspended,
        }
    }

    pub(crate) fn suspended_mut(&mut self) -> &mut Suspended {
        match self {
            Self::Tan(inner) => &mut inner.suspended,
            Self::Decoupled(inner) => &mut inner.suspended,
            Self::Payee(inner) => &mut inner.suspended,
        }
    }

    pub(crate) fn into_suspended(self) -> Suspended {
        match self {
            Self::Tan(inner) => inner.suspended,
            Self::Decoupled(inner) => inner.suspended,
            Self::Payee(inner) => inner.suspended,
        }
    }

    /// The dialog the suspended operation runs in.
    pub(crate) fn dialog(&self) -> &Dialog<Authenticated> {
        &self.suspended().dialog
    }

    /// The application's reference of the suspended order.
    pub(crate) fn reference(&self) -> Option<&OrderRef> {
        self.suspended().reference.as_ref()
    }

    /// The instructions of a decoupled challenge, kept for the next prompt
    /// when the bank's answer to a status request carries none.
    pub(crate) fn decoupled_text(&self) -> Option<&str> {
        match self {
            Self::Decoupled(inner) => Some(inner.prompt.text()),
            Self::Tan(_) | Self::Payee(_) => None,
        }
    }

    /// The validity of a decoupled challenge, kept for the next prompt like
    /// its instructions.
    pub(crate) fn decoupled_valid_until(&self) -> Option<crate::types::Timestamp> {
        match self {
            Self::Decoupled(inner) => inner.prompt.valid_until,
            Self::Tan(_) | Self::Payee(_) => None,
        }
    }

    /// The challenge again, unanswered, for the operation it suspends.
    pub(crate) fn into_challenge<O: Operation>(self) -> Challenge<O> {
        match self {
            Self::Tan(inner) => Challenge::Tan(TanChallenge { inner, operation: PhantomData }),
            Self::Decoupled(inner) => Challenge::Decoupled(DecoupledChallenge { inner, operation: PhantomData }),
            Self::Payee(inner) => Challenge::Payee(PayeeChallenge { inner, operation: PhantomData }),
        }
    }
}

/// The user's reaction to a challenge.
pub(crate) enum Reaction {
    Tan(Tan),
    Poll,
    ConfirmPayee,
    Cancel,
}

impl Reaction {
    fn name(&self) -> &'static str {
        match self {
            Self::Tan(_) => "Tan",
            Self::Poll => "Poll",
            Self::ConfirmPayee => "ConfirmPayee",
            Self::Cancel => "Cancel",
        }
    }
}

/// A challenge together with the user's reaction: what the engine or a
/// driver needs to go on with the operation `O`.
///
/// May contain a TAN, which is erased when the value is dropped.
pub struct Resume<O: Operation> {
    pending: Pending,
    reaction: Reaction,
    operation: PhantomData<fn() -> O>,
}

impl<O: Operation> Resume<O> {
    pub(crate) fn new(mut pending: Pending, reaction: Reaction) -> Self {
        // A new answer: whatever kept an earlier one from being sent is history.
        pending.suspended_mut().not_sent = None;
        Self { pending, reaction, operation: PhantomData }
    }

    /// The dialog the suspended operation runs in.
    pub fn dialog(&self) -> &DialogId {
        self.pending.dialog().id()
    }

    /// Whether the application cancelled the challenge.
    pub fn is_cancel(&self) -> bool {
        matches!(self.reaction, Reaction::Cancel)
    }

    /// Whether the challenge suspends a call that has a dialog of its own,
    /// which the driver ends once the operation is done.
    pub(crate) fn alone(&self) -> bool {
        self.pending.suspended().alone
    }

    /// Whether the challenge authenticates the opening of its dialog (a
    /// login, a synchronisation): a dialog that is not authenticated when
    /// the challenge is cancelled.
    pub(crate) fn initialisation(&self) -> bool {
        self.pending.suspended().next.initialisation()
    }

    /// The kind of the suspended operation.
    pub(crate) fn kind(&self) -> OperationKind {
        self.pending.suspended().kind
    }

    /// The challenge and the reaction, for the engine that builds the
    /// request. A TAN is erased when the reaction is dropped.
    pub(crate) fn into_parts(self) -> (Pending, Reaction) {
        (self.pending, self.reaction)
    }

    /// The challenge this value answers, without the reaction.
    #[cfg(test)]
    pub(crate) fn into_pending(self) -> Pending {
        self.pending
    }

    /// Whether the dialog of the continuation holds `seat`, the token of the
    /// driver that opened it.
    pub(crate) fn holds(&self, seat: &std::sync::Arc<()>) -> bool {
        self.pending.dialog().holds(seat)
    }
}

/// A copy of an answer in flight, kept by a driver so that it can give the
/// same answer again in a new dialog when the bank no longer knows the
/// dialog of the challenge (PINTAN B.1, R 17): the challenge in its
/// persisted form and the reaction. Holds a TAN, which is erased when the
/// value is dropped.
pub(crate) struct Retry<O: Operation> {
    challenge: Vec<u8>,
    reaction: Reaction,
    operation: PhantomData<fn() -> O>,
}

impl<O: Operation> Resume<O> {
    /// A copy of this answer for [`Retry`], where the bank allows the steps
    /// of an order in different dialogs for the method of its dialog: a TAN
    /// or a status request, never for the authentication of a dialog
    /// initialisation. A cancel or a payee confirmation is never given
    /// again, and neither is the answer for a PIN change or a lock: the new
    /// dialog would open with a PIN the bank may have replaced or locked
    /// with the first answer ([`OperationKind::spends_pin`]). Nor is one
    /// for lifting a lock, which only a dialog of its own admits: an
    /// ordinary one would use up an attempt with the locked PIN [PINTAN
    /// C.2.3].
    pub(crate) fn retry(&self, state: &crate::state::AccessState) -> Option<Retry<O>> {
        let suspended = self.pending.suspended();
        let method = state.bank().and_then(|bank| bank.method(suspended.dialog.method));
        if suspended.kind.spends_pin()
            || suspended.kind == OperationKind::UnlockPin
            || suspended.next.answer().is_none_or(|continuation| continuation.initialisation)
            || !method.is_some_and(|method| method.cross_dialog)
        {
            return None;
        }
        let reaction = match &self.reaction {
            Reaction::Tan(tan) => Reaction::Tan(Tan::new(tan.expose().to_owned())),
            Reaction::Poll => Reaction::Poll,
            Reaction::ConfirmPayee | Reaction::Cancel => return None,
        };
        Some(Retry { challenge: self.pending.to_bytes(), reaction, operation: PhantomData })
    }
}

impl<O: Operation> Retry<O> {
    /// The answer again, for the challenge as it was before it was sent.
    pub(crate) fn into_resume(self) -> Result<Resume<O>, StateError> {
        let pending = Challenge::<O>::from_bytes(&self.challenge)?.into_pending();
        Ok(Resume::new(pending, self.reaction))
    }
}

impl<O: Operation> Challenge<O> {
    /// The challenge without its operation type.
    pub(crate) fn into_pending(self) -> Pending {
        match self {
            Self::Tan(challenge) => Pending::Tan(challenge.inner),
            Self::Decoupled(challenge) => Pending::Decoupled(challenge.inner),
            Self::Payee(challenge) => Pending::Payee(challenge.inner),
        }
    }
}

impl<O: Operation> fmt::Debug for Retry<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Retry").field("answer", &self.reaction.name()).finish_non_exhaustive()
    }
}

impl<O: Operation> fmt::Debug for Resume<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resume")
            .field("operation", &O::KIND)
            .field("answer", &self.reaction.name())
            .finish_non_exhaustive()
    }
}
