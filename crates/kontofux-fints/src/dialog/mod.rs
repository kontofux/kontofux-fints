//! Layer (d): the sans-IO dialog engine.
//!
//! **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
//!
//! FinTS is strictly lock-step: one customer message, one bank message
//! (Formals C). The engine models exactly that with ownership instead of
//! runtime checks. It performs no I/O and has no clock, no randomness and no
//! state of its own: bytes, the [`AccessState`], the credentials and an [`Env`](crate::env::Env) are
//! passed into every call (docs/ARCHITECTURE.md §7). The engine stores nothing
//! either; what a store needs to know about a request is on the request
//! ([`Transmit::order`]).
//!
//! ```text
//! Dialog::open ─► Transmit<Open<P>> ─ receive ─► Opened<P> { dialog, reply }
//!                                             └► Challenge<Login>      (login needs SCA)
//! dialog.execute(op) ─► Transmit<Exec<O>> ─ receive ─► Executed<O> { dialog, outcome }
//!                                                   └► Challenge<O>    (dialog is inside)
//! Dialog::resume(Resume<O>) ─► Transmit<Exec<O>> ─ …
//! dialog.end() ─► Transmit<End<P>> ─ receive ─► Reply<()>
//! ```
//!
//! What the types guarantee at compile time:
//!
//! - no business order in an anonymous dialog, none before a dialog is open
//!   or after it ended ([`Dialog::end`] consumes the dialog);
//! - no second request while one is outstanding ([`Dialog::execute`] consumes
//!   the dialog, and only [`Transmit::receive`] gives it back);
//! - a challenge can only be answered with the continuation that issued it;
//! - the flows that open a dialog of their own ([`Login`], [`Synchronize`])
//!   cannot be executed inside an open dialog: they have no values.
//!
//! What they say about failure: an `Err` from [`Transmit::receive`] means the
//! dialog is gone or its state is unknown, and the dialog value is consumed
//! with it. A bank that merely declines an order leaves the dialog usable, so
//! that case is the [`Rejection`](crate::feedback::Rejection) inside [`Executed`], not an `Err`. A request
//! that is not sent at all hands the dialog back in a [`Refused`], and a
//! request that was built but never left the machine gives back what it was
//! built from ([`Transmit::unsent`]): the message number is not consumed.
//!
//! A dialog remembers the access (bank, user, customer) it was opened for and
//! builds its messages from that, never from a setup passed in later. The one
//! call that takes a setup for an existing dialog, [`Dialog::resume`], checks
//! it and refuses a continuation of another access with
//! [`Error::WrongAccess`]. The calls that open a dialog refuse a state that
//! belongs to another access in the same way.
//!
//! # Modules
//!
//! | Module | Content |
//! |---|---|
//! | `operation` | [`Operation`], [`OperationKind`], [`OrderIntent`] |
//! | `flows` | the dialog's own operations: [`Login`], [`Synchronize`], [`TanMedia`] |
//! | `keys` | key management with RAH-10: [`FetchKeys`], [`KeyFlow`] (HBCI B.6.2) |
//! | `handle` | [`Dialog`], [`Opened`], [`Executed`], [`Refused`], [`Unsent`] |
//! | `entry` | the calls that build requests |
//! | `isolated` | the dialog of one PIN/TAN management transaction ([`Dialog::open_for`]) |
//! | `transmit` | [`Transmit`]: a request on the wire |
//! | `plan` | the engine's interface to an operation (crate-private) |
//! | `build`, `segments`, `answer`, `settle` | writing requests and the dialog's own segments, reading answers, what an answer means |
//! | `decision`, `demand` | the decision table "answer → executed / rejected / challenge / payee step / in doubt", and the challenge it finds |
//! | `continuation` | what a challenge holds for the engine, and its persisted form |
//! | `resubmission`, `vop` | Verification of Payee: the order kept for its confirmation, and what the bank's result means |
//!
//! A business transaction plugs in by implementing the hidden methods of
//! [`Operation`] in its module under [`crate::op`]; strong customer
//! authentication (TAN, decoupled approval), numbering, security and return
//! codes are the engine's, the same for every operation.

use std::convert::Infallible;
use std::marker::PhantomData;

mod again;
mod answer;
mod build;
mod continuation;
mod decision;
mod demand;
mod entry;
mod flows;
mod handle;
mod isolated;
mod keys;
mod operation;
pub(crate) mod plan;
mod procedure;
mod resubmission;
mod segments;
mod settle;
mod transmit;
mod vop;

#[cfg(test)]
mod tests;

pub(crate) use self::answer::new_login_data;
pub use self::flows::{Login, SyncSummary, Synchronize, TanMedia, TanMedium};
pub(crate) use self::handle::{Again, DialogContext};
pub use self::handle::{Dialog, Executed, Opened, Refused, Unanswered, Unsent};
pub(crate) use self::keys::adopt_announced;
pub use self::keys::{
    ChangeKeys, FetchKeys, KeyDone, KeyFlow, KeyManagement, KeysFetched, LockKeys, ProbeKeyChange, SubmitKeys,
    SyncSignatureId,
};
pub use self::operation::{Operation, OperationKind, OrderIntent, OrderStage, Paged};
pub use self::transmit::Transmit;

pub(crate) use self::continuation::{Continuation, Next};
pub(crate) use self::resubmission::Resubmission;

use self::transmit::Exchange;
use crate::error::Error;
use crate::feedback::Reply;
use crate::sca::Challenge;
use crate::sealed;
use crate::security::Credentials;
use crate::state::AccessState;

/// The phase of a dialog, as a type. Sealed.
pub trait Phase: sealed::Sealed {
    /// What reading an answer in a dialog of this phase needs besides the
    /// answer ([`Transmit::receive`]): `()` in an anonymous dialog, whose
    /// messages are neither signed nor encrypted (Formals C.5), the
    /// [`Credentials`] in an authenticated one, whose answers the mechanism
    /// of the credentials opens (docs/ARCHITECTURE.md §6).
    type Keys<'k>: Copy;

    /// The credentials in `keys`, if the phase has any.
    #[doc(hidden)]
    fn credentials<'k>(keys: Self::Keys<'k>) -> Option<&'k Credentials>;
}

/// An anonymous dialog (Formals C.5): no user, no signature, only what a
/// bank offers to everyone, such as its parameter data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anonymous {}

/// An authenticated dialog: every message is signed with the user's
/// credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authenticated {}

impl sealed::Sealed for Anonymous {}
impl sealed::Sealed for Authenticated {}
impl Phase for Anonymous {
    type Keys<'k> = ();

    fn credentials<'k>(_keys: Self::Keys<'k>) -> Option<&'k Credentials> {
        None
    }
}

impl Phase for Authenticated {
    type Keys<'k> = &'k Credentials;

    fn credentials<'k>(keys: Self::Keys<'k>) -> Option<&'k Credentials> {
        Some(keys)
    }
}

/// What a request on the wire will become when its answer arrives. Sealed.
pub trait Flow: sealed::Sealed {
    /// How the flow can suspend: a [`Challenge`] of its operation, or
    /// [`Infallible`] for flows that never need the user.
    type Challenge;
    /// What the flow yields when it completes.
    type Done;
    /// What reading the answer needs besides the answer: those of the
    /// dialog's [`Phase::Keys`], `&Credentials` for every flow of an
    /// authenticated dialog.
    type Keys<'k>: Copy;

    /// Reads the answer to a request of this flow.
    ///
    /// The engine's side of the flow; not callable from outside.
    #[doc(hidden)]
    fn settle(
        exchange: Exchange,
        response: &[u8],
        keys: Self::Keys<'_>,
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error>
    where
        Self: Sized;
}

/// The flow of a dialog initialisation in phase `P`.
#[derive(Debug)]
pub struct Open<P: Phase> {
    phase: PhantomData<fn() -> P>,
}

/// The flow of the operation `O` in an open dialog.
#[derive(Debug)]
pub struct Exec<O: Operation> {
    operation: PhantomData<fn() -> O>,
}

/// The flow of a dialog end in phase `P` (Formals C.4).
#[derive(Debug)]
pub struct End<P: Phase> {
    phase: PhantomData<fn() -> P>,
}

impl<P: Phase> sealed::Sealed for Open<P> {}
impl<O: Operation> sealed::Sealed for Exec<O> {}
impl<P: Phase> sealed::Sealed for End<P> {}

impl Flow for Open<Anonymous> {
    type Challenge = Infallible;
    type Done = Opened<Anonymous>;
    type Keys<'k> = ();

    fn settle(
        exchange: Exchange,
        response: &[u8],
        _keys: (),
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error> {
        settle::anonymous(exchange, response, state).map(Progress::Done)
    }
}

impl Flow for Open<Authenticated> {
    type Challenge = Challenge<Login>;
    type Done = Opened<Authenticated>;
    type Keys<'k> = &'k Credentials;

    fn settle(
        exchange: Exchange,
        response: &[u8],
        credentials: &Credentials,
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error> {
        settle::login(exchange, response, credentials, state)
    }
}

impl<O: Operation> Flow for Exec<O> {
    type Challenge = Challenge<O>;
    type Done = Executed<O>;
    type Keys<'k> = &'k Credentials;

    fn settle(
        exchange: Exchange,
        response: &[u8],
        credentials: &Credentials,
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error> {
        settle::execute(exchange, response, credentials, state)
    }
}

impl<P: Phase> Flow for End<P> {
    type Challenge = Infallible;
    type Done = Reply<()>;
    type Keys<'k> = P::Keys<'k>;

    fn settle(
        exchange: Exchange,
        response: &[u8],
        keys: P::Keys<'_>,
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error> {
        settle::end(exchange, response, P::credentials(keys), state).map(Progress::Done)
    }
}

/// What the engine needs after an answer was processed.
#[must_use]
pub enum Progress<F: Flow> {
    /// The user must act. The dialog is inside the challenge.
    Challenge(F::Challenge),
    /// The flow is complete.
    Done(F::Done),
}

impl<F: Flow> std::fmt::Debug for Progress<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Challenge(_) => "Progress::Challenge",
            Self::Done(_) => "Progress::Done",
        })
    }
}
