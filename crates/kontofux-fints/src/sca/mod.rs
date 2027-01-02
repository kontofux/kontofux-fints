//! Strong customer authentication without callbacks.
//!
//! Any operation that reaches a bank, including opening a dialog, can end in
//! a demand on the user: enter a TAN, approve on another device, decide
//! about a Verification of Payee result. The library returns that demand as
//! a value, a [`Challenge`], and stops. The application answers when and
//! where it likes, even in another process after a restart
//! (docs/ARCHITECTURE.md §10).
//!
//! - The answer methods consume the challenge and return a [`Resume`], so a
//!   TAN cannot be given to a decoupled challenge and a challenge cannot be
//!   answered twice in one process.
//! - While an operation is suspended, the dialog it runs in is *inside* the
//!   challenge. There is always exactly one owner of a dialog.
//! - [`Challenge::to_bytes`] captures everything needed to go on: the dialog
//!   and the access it belongs to, the order reference, the prompt and, for
//!   Verification of Payee, the original order, which must be resubmitted
//!   unchanged. It contains no PIN and no TAN. It does contain payment data:
//!   store it like other banking data. The bytes are parsed as untrusted
//!   input but are not authenticated.
//! - **Stored bytes are a copy the type system cannot see.** Delete them as
//!   soon as the challenge was answered, in whichever process. A stale copy
//!   that is loaded and answered again is sent again; that the order is not
//!   executed twice then rests on the bank, which accepts an order reference
//!   only once.
//! - A continuation is only as durable as the bank makes it. If the dialog
//!   timed out and the bank does not allow continuing across dialogs
//!   (PINTAN B.1), resuming fails with [`crate::Error::DialogGone`] (for a
//!   status request, and for the TAN of a PIN change or a lock,
//!   [`crate::Error::InDoubt`]).
//! - An answer that could not be sent at all (the transport reports
//!   [`Delivery::NotSent`](crate::transport::Delivery::NotSent), or the
//!   store could not record the intent) loses nothing: a driver hands the
//!   same challenge out again, with the reason in [`Challenge::not_sent`];
//!   so does an answer refused while it is built (the bank's limit of
//!   status requests, a reaction that does not fit).
//! - A driver keeps a copy in its record itself: it is written
//!   before the challenge is handed out and removed, together with the
//!   write-ahead intent, when the answer goes out ([`crate::store`]).
//! - Cancelling abandons the order by not authorising it, which needs no
//!   message; the dialog stays open. A decoupled approval that is given up
//!   on any path leaves its order in doubt, because the user may have
//!   approved it already (docs/ARCHITECTURE.md §11.1). (Withdrawing an order at the bank,
//!   where the bank offers that, needs the TAN and is not modelled yet:
//!   PINTAN D, "Auftrag stornieren".)
//!
//! What a challenge shows is the user's own payment data. `Debug` of the
//! prompts and results prints sizes, not texts, names or images.
//!
//! Choosing a TAN method or TAN medium is deliberately *not* a challenge:
//! the method is fixed for a whole dialog in its first message, so the
//! choice is made on the state, between dialogs
//! ([`crate::state::AccessState::select_tan_method`]).
//!
//! The engine issues TAN, decoupled and payee challenges and resumes them,
//! in the process that received them and from their bytes. A payee
//! challenge keeps the order as it was sent, so that confirming it
//! resubmits the identical order [VOP C.10.7.1.2].

use std::marker::PhantomData;

mod embedded;
mod matrix;
mod payee;
mod pending;
mod prompt;
mod stored;

pub use self::embedded::EmbeddedChallenge;
pub use self::matrix::MatrixCode;
pub use self::payee::{PayeeCheck, PayeeStatus};
pub use self::pending::Resume;
pub(crate) use self::pending::{Pending, Reaction, Retry, Suspended};
pub use self::prompt::{DecoupledPrompt, TanPrompt};
pub use self::stored::AnyChallenge;
#[doc(inline)]
pub use crate::security::{Credentials, SecurityMethod};

use crate::dialog::{Authenticated, Dialog, Operation, OperationKind};
use crate::error::Error;
use crate::types::{DialogId, OrderRef, Tan};

/// The outcome of a call that may need the user: finished, or suspended.
///
/// This enum is complete by definition and will not grow: new kinds of user
/// involvement become new variants of [`Challenge`].
#[derive(Debug)]
#[must_use = "a challenge that is dropped abandons the operation it suspends"]
pub enum Step<D, O: Operation> {
    /// The call is finished.
    Done(D),
    /// The user must act before the operation `O` can go on.
    Challenge(Challenge<O>),
}

impl<D, O: Operation> Step<D, O> {
    /// Converts the finished value and leaves a challenge untouched.
    pub fn map_done<E>(self, convert: impl FnOnce(D) -> E) -> Step<E, O> {
        match self {
            Self::Done(done) => Step::Done(convert(done)),
            Self::Challenge(challenge) => Step::Challenge(challenge),
        }
    }

    /// The finished value, or the challenge as the error. Nothing is lost:
    /// the challenge can still be answered or stored.
    ///
    /// # Errors
    ///
    /// The challenge, unchanged, if the call is suspended: it is not lost.
    pub fn into_done(self) -> Result<D, Challenge<O>> {
        match self {
            Self::Done(done) => Ok(done),
            Self::Challenge(challenge) => Err(challenge),
        }
    }
}

/// A demand on the user that suspends the operation `O`.
///
/// Match on it, show the prompt, and turn the user's reaction into a
/// [`Resume`]. The enum can grow: keep a wildcard arm that calls
/// [`Challenge::cancel`] or stores the challenge for a newer version of the
/// application.
#[derive(Debug)]
#[non_exhaustive]
pub enum Challenge<O: Operation> {
    /// The user must enter a TAN (two-step procedure, PINTAN B.4).
    Tan(TanChallenge<O>),
    /// The user must approve the order on another device (PINTAN B.4.2.2).
    Decoupled(DecoupledChallenge<O>),
    /// A Verification of Payee needs a decision, or its result is still
    /// being computed (VOP C.10.7).
    Payee(PayeeChallenge<O>),
}

/// The user must enter a TAN.
#[derive(Debug)]
pub struct TanChallenge<O: Operation> {
    pub(crate) inner: Box<TanInner>,
    pub(crate) operation: PhantomData<fn() -> O>,
}

#[derive(Debug)]
pub(crate) struct TanInner {
    pub(crate) prompt: TanPrompt,
    pub(crate) suspended: Suspended,
}

/// The user must approve the order on another device.
#[derive(Debug)]
pub struct DecoupledChallenge<O: Operation> {
    pub(crate) inner: Box<DecoupledInner>,
    pub(crate) operation: PhantomData<fn() -> O>,
}

#[derive(Debug)]
pub(crate) struct DecoupledInner {
    pub(crate) prompt: DecoupledPrompt,
    pub(crate) suspended: Suspended,
}

/// A Verification of Payee needs a decision or more time.
#[derive(Debug)]
pub struct PayeeChallenge<O: Operation> {
    pub(crate) inner: Box<PayeeInner>,
    pub(crate) operation: PhantomData<fn() -> O>,
}

#[derive(Debug)]
pub(crate) struct PayeeInner {
    pub(crate) check: PayeeCheck,
    pub(crate) suspended: Suspended,
}

impl<O: Operation> TanChallenge<O> {
    /// What to show the user.
    pub fn prompt(&self) -> &TanPrompt {
        &self.inner.prompt
    }

    /// Answers with the TAN the user entered.
    pub fn answer(self, tan: Tan) -> Resume<O> {
        Resume::new(Pending::Tan(self.inner), Reaction::Tan(tan))
    }

    /// Abandons the order.
    pub fn cancel(self) -> Resume<O> {
        Resume::new(Pending::Tan(self.inner), Reaction::Cancel)
    }

    /// The challenge in its persistent form (see [`Challenge::to_bytes`]).
    pub fn to_bytes(&self) -> Vec<u8> {
        stored::tan_bytes(&self.inner)
    }
}

impl<O: Operation> DecoupledChallenge<O> {
    /// What to show the user, and the bank's polling rules.
    pub fn prompt(&self) -> &DecoupledPrompt {
        &self.inner.prompt
    }

    /// Asks the bank whether the user approved. The result is the finished
    /// operation or this challenge again.
    pub fn poll(self) -> Resume<O> {
        Resume::new(Pending::Decoupled(self.inner), Reaction::Poll)
    }

    /// Abandons the order: no status request is sent for it any more.
    ///
    /// Only for an approval the user has **not** given. Whether a bank
    /// executes an approved order without the status request is not
    /// verified (docs/RESEARCH.md §3); after an approval, [`Self::poll`].
    /// Because the user may have approved all the same, the order of a
    /// cancelled approval is in doubt: the drivers list it in
    /// `orders_in_doubt` (docs/ARCHITECTURE.md §11.1, row 13a).
    pub fn cancel(self) -> Resume<O> {
        Resume::new(Pending::Decoupled(self.inner), Reaction::Cancel)
    }

    /// The challenge in its persistent form (see [`Challenge::to_bytes`]).
    pub fn to_bytes(&self) -> Vec<u8> {
        stored::decoupled_bytes(&self.inner)
    }
}

impl<O: Operation> PayeeChallenge<O> {
    /// The result to show the user, with the bank's notice.
    pub fn check(&self) -> &PayeeCheck {
        &self.inner.check
    }

    /// The user wants the order executed despite the result. The library
    /// resubmits the identical order with the execution request (`HKVPA`);
    /// the next step is usually a TAN or decoupled challenge.
    pub fn confirm(self) -> Resume<O> {
        Resume::new(Pending::Payee(self.inner), Reaction::ConfirmPayee)
    }

    /// Asks the bank again for a result that was [`PayeeStatus::Pending`].
    pub fn poll(self) -> Resume<O> {
        Resume::new(Pending::Payee(self.inner), Reaction::Poll)
    }

    /// Abandons the order, for example to correct the payee's name. A
    /// corrected order is a new order and is checked again.
    pub fn cancel(self) -> Resume<O> {
        Resume::new(Pending::Payee(self.inner), Reaction::Cancel)
    }

    /// The challenge in its persistent form (see [`Challenge::to_bytes`]).
    pub fn to_bytes(&self) -> Vec<u8> {
        stored::payee_bytes(&self.inner)
    }
}

impl<O: Operation> Challenge<O> {
    /// A TAN challenge, as the engine issues it.
    pub(crate) fn tan(suspended: Suspended, prompt: TanPrompt) -> Self {
        Self::Tan(TanChallenge { inner: Box::new(TanInner { prompt, suspended }), operation: PhantomData })
    }

    /// A decoupled challenge, as the engine issues it.
    pub(crate) fn decoupled(suspended: Suspended, prompt: DecoupledPrompt) -> Self {
        Self::Decoupled(DecoupledChallenge {
            inner: Box::new(DecoupledInner { prompt, suspended }),
            operation: PhantomData,
        })
    }

    /// A payee challenge, as the engine issues it.
    pub(crate) fn payee(suspended: Suspended, check: PayeeCheck) -> Self {
        Self::Payee(PayeeChallenge { inner: Box::new(PayeeInner { check, suspended }), operation: PhantomData })
    }

    pub(crate) fn suspended(&self) -> &Suspended {
        match self {
            Self::Tan(challenge) => &challenge.inner.suspended,
            Self::Decoupled(challenge) => &challenge.inner.suspended,
            Self::Payee(challenge) => &challenge.inner.suspended,
        }
    }

    pub(crate) fn suspended_mut(&mut self) -> &mut Suspended {
        match self {
            Self::Tan(challenge) => &mut challenge.inner.suspended,
            Self::Decoupled(challenge) => &mut challenge.inner.suspended,
            Self::Payee(challenge) => &mut challenge.inner.suspended,
        }
    }

    /// The dialog the suspended operation runs in.
    pub fn dialog(&self) -> &DialogId {
        self.suspended().dialog.id()
    }

    /// Set on a challenge that a driver hands out *again* because the
    /// answer to it did not leave the machine: the reason, which is
    /// [`Error::Transport`] (the transport reported
    /// [`Delivery::NotSent`](crate::transport::Delivery::NotSent)),
    /// [`Error::Store`] (the intent could not be written) or
    /// [`Error::Limit`]. Nothing was sent and nothing is lost: tell the user
    /// and answer the challenge again, with the same TAN or another poll.
    ///
    /// `None` for a challenge that comes from the bank.
    pub fn not_sent(&self) -> Option<&Error> {
        self.suspended().not_sent.as_deref()
    }

    /// Records why the answer to this challenge did not leave the machine,
    /// on a challenge that is handed out again.
    pub(crate) fn set_not_sent(&mut self, error: Error) {
        self.suspended_mut().not_sent = Some(Box::new(error));
    }

    /// The dialog inside the challenge, for the driver that marks it as the
    /// open dialog of its access.
    pub(crate) fn dialog_mut(&mut self) -> &mut Dialog<Authenticated> {
        &mut self.suspended_mut().dialog
    }

    /// The kind of the suspended operation, as recorded when the challenge
    /// was issued.
    pub(crate) fn kind(&self) -> OperationKind {
        self.suspended().kind
    }

    /// The application's own reference of the suspended order
    /// ([`Operation::reference`]): which
    /// of the application's payments this challenge is about. Part of the
    /// persisted challenge, so it answers that question after a restart
    /// too. `None` for an operation that was given none.
    pub fn reference(&self) -> Option<&OrderRef> {
        self.suspended().reference.as_ref()
    }

    /// Abandons the order, whatever the kind of challenge; no message is
    /// needed for that. A TAN or payee challenge's order is not authorised
    /// and therefore not executed. A decoupled approval may have been given
    /// on the other device all the same: see [`DecoupledChallenge::cancel`].
    /// Resuming with the result hands the dialog back and reports
    /// [`crate::Error::Cancelled`], or [`crate::Error::InDoubt`] for a
    /// decoupled approval of an order.
    pub fn cancel(self) -> Resume<O> {
        match self {
            Self::Tan(challenge) => challenge.cancel(),
            Self::Decoupled(challenge) => challenge.cancel(),
            Self::Payee(challenge) => challenge.cancel(),
        }
    }
}

#[cfg(feature = "serde")]
impl<O: Operation> serde::Serialize for Challenge<O> {
    /// Serialises the challenge as the bytes of [`Challenge::to_bytes`].
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.to_bytes())
    }
}

#[cfg(feature = "serde")]
impl<'de, O: Operation> serde::Deserialize<'de> for Challenge<O> {
    /// Deserialises the bytes of [`Challenge::to_bytes`].
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = crate::persist::serde_bytes::deserialize(deserializer)?;
        Self::from_bytes(&bytes).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
impl<O: Operation> Challenge<O> {
    /// A TAN challenge that suspends `O` in `dialog`, as the engine would
    /// issue it.
    pub(crate) fn tan_for_test(dialog: Dialog<Authenticated>) -> Self {
        let prompt = TanPrompt {
            text: "TAN für Anmeldung".to_owned(),
            hhd_uc: None,
            medium: None,
            payee: None,
            valid_until: None,
        };
        let continuation = crate::dialog::Continuation {
            order_reference: "DE89370400440532013000".to_owned(),
            authorised: crate::types::SegmentId::from_static("HKCCS"),
            hktan_version: 7,
            initialisation: false,
            polls: 0,
            max_polls: None,
            confirm: None,
        };
        let suspended = Suspended {
            kind: O::KIND,
            segment: O::SEGMENT,
            dialog,
            next: crate::dialog::Next::Answer(continuation),
            reference: None,
            acts_on: None,
            payee: None,
            alone: false,
            not_sent: None,
        };
        Self::tan(suspended, prompt)
    }

    /// A decoupled challenge that suspends `O` in `dialog`.
    pub(crate) fn decoupled_for_test(dialog: Dialog<Authenticated>) -> Self {
        let prompt = DecoupledPrompt {
            text: "Bitte in der App freigeben".to_owned(),
            wait: std::time::Duration::from_secs(2),
            polls_left: None,
            wait_for_push: false,
            automatic_polling: true,
            payee: None,
            valid_until: None,
        };
        Self::decoupled(Self::tan_for_test(dialog).into_pending().into_suspended(), prompt)
    }

    /// The same challenge for an order the application calls `reference`.
    pub(crate) fn referring_for_test(mut self, reference: &str) -> Self {
        self.suspended_mut().reference = OrderRef::new(reference).ok();
        self
    }
}

#[cfg(test)]
mod tests;
