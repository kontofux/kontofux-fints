//! The dialog value and what the engine hands back with it.

use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use super::{Authenticated, Operation, Phase};
use crate::compat::{Profile, Subject};
use crate::error::Error;
use crate::feedback::Reply;
use crate::limits::Limits;
use crate::sca::Challenge;
use crate::security::{Sealing, SecurityMethod};
use crate::setup::{AccessId, Setup};
use crate::state::AccessState;
use crate::types::{DialogId, Protocol, SystemId, TanMethodId};

/// What a dialog keeps of the setup it was opened with: the access it
/// belongs to and how the bank's answers are read. Boxed in the dialog,
/// which is moved with every message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DialogContext {
    pub(crate) owner: AccessId,
    /// The system id the dialog was opened with, which every message of it
    /// names (Formals C.8: `0` throughout a synchronisation dialog).
    pub(crate) system_id: Option<SystemId>,
    pub(crate) limits: Limits,
    pub(crate) profile: Profile,
    /// The profile was resolved with what the state knows about the bank
    /// (its name, the observed behaviour), not restored from bytes.
    pub(crate) resolved: bool,
}

impl DialogContext {
    /// The context of a dialog of `setup`, with the compatibility rules
    /// resolved against what `state` knows about the bank.
    pub(crate) fn new(setup: &Setup, state: &AccessState, system_id: Option<SystemId>) -> Self {
        let bank_name = state.bank().map(|bank| bank.name());
        let subject = Subject::new(setup.bank(), bank_name, state.observed());
        Self {
            owner: setup.access().clone(),
            system_id,
            limits: setup.limits().clone(),
            profile: Profile::resolve(setup.quirks(), &subject, setup.conformance()),
            resolved: true,
        }
    }
}

/// An open dialog in phase `P`: the right to send the next message.
///
/// A plain value without secrets. It is consumed by every call that sends a
/// message and handed back by the answer. It is deliberately not `Clone`:
/// there is exactly one right to send the next message of a dialog.
pub struct Dialog<P: Phase> {
    pub(crate) id: DialogId,
    pub(crate) next_message: u16,
    pub(crate) protocol: Protocol,
    /// The security function of the dialog, fixed by its first message
    /// (PINTAN B.1): `999` or the two-step method.
    pub(crate) method: TanMethodId,
    pub(crate) context: Box<DialogContext>,
    /// How the dialog's end is sealed: unsigned after the first submission
    /// of the user's keys and after a lock, with the reserved signature id
    /// in a signature-id synchronisation (HBCI B.6.2.3, B.6.2.4; Formals
    /// C.8). Signed otherwise.
    pub(crate) end_sealing: Sealing,
    /// The bank answers in clear text from now on: after it confirmed a
    /// lock (HBCI B.6.2.4 "nicht chiffriert, aber signiert").
    pub(crate) clear_answers: bool,
    /// The security procedure of the dialog, fixed by its initialisation
    /// (PINTAN B.1; HBCI B.1.1): every later message is sealed with
    /// credentials of the same procedure.
    pub(crate) mechanism: SecurityMethod,
    /// The token of the driver that opened the dialog, which thereby knows
    /// that its access has an open dialog for as long as this value lives.
    /// The engine never looks at it.
    pub(crate) seat: Option<Arc<()>>,
    /// The last request, a transaction sent without `HKTAN`, that the bank
    /// answered with 9075 while the dialog stayed open: what the driver
    /// sends once more with `HKTAN`. Cleared by the next
    /// request.
    pub(crate) again: Option<Box<Again>>,
    pub(crate) phase: PhantomData<fn() -> P>,
}

/// A transaction to send once more with `HKTAN`: its segments as first sent
/// and the segment `HKTAN` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Again {
    pub(crate) authorised: crate::types::SegmentId,
    pub(crate) segments: Vec<crate::v3::wire::SegmentBuf>,
}

/// The dialog names its access: `Debug` shows its place in the protocol.
impl<P: Phase> fmt::Debug for Dialog<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dialog")
            .field("id", &self.id)
            .field("next_message", &self.next_message)
            .field("protocol", &self.protocol)
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

impl<P: Phase> Dialog<P> {
    /// A dialog the bank just opened with `id`: the next message is the
    /// second.
    pub(crate) fn opened(
        id: DialogId,
        protocol: Protocol,
        method: TanMethodId,
        mechanism: SecurityMethod,
        context: Box<DialogContext>,
    ) -> Self {
        Self {
            id,
            next_message: 2,
            protocol,
            method,
            context,
            end_sealing: Sealing::Signed,
            clear_answers: false,
            mechanism,
            seat: None,
            again: None,
            phase: PhantomData,
        }
    }

    /// The dialog identifier the bank assigned.
    pub fn id(&self) -> &DialogId {
        &self.id
    }

    /// The number the next customer message of this dialog will carry.
    pub fn next_message_number(&self) -> u16 {
        self.next_message
    }

    /// The protocol version of the dialog.
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// Whether the dialog was opened for the access that `setup` describes:
    /// the same bank, user and customer.
    pub fn belongs_to(&self, setup: &Setup) -> bool {
        self.context.owner == *setup.access()
    }

    /// The same dialog after one of its messages was answered.
    pub(crate) fn advanced(mut self) -> Self {
        self.next_message = self.next_message.saturating_add(1);
        self
    }

    /// Marks the dialog as the open dialog of the driver that owns `seat`.
    pub(crate) fn occupy(&mut self, seat: &Arc<()>) {
        self.seat = Some(Arc::clone(seat));
    }

    /// Whether the dialog is the open dialog of the driver that owns `seat`.
    pub(crate) fn holds(&self, seat: &Arc<()>) -> bool {
        self.seat.as_ref().is_some_and(|held| Arc::ptr_eq(held, seat))
    }
}

/// The result of a completed dialog initialisation.
#[derive(Debug)]
#[non_exhaustive]
pub struct Opened<P: Phase> {
    /// The open dialog.
    pub dialog: Dialog<P>,
    /// What the bank said in its answer to the initialisation.
    pub reply: Reply<()>,
}

/// The result of a completed operation.
#[derive(Debug)]
#[non_exhaustive]
pub struct Executed<O: Operation> {
    /// The dialog, still open at the bank.
    pub dialog: Dialog<Authenticated>,
    /// The typed result, or why there is none. With an error whose
    /// [`Error::dialog`] is [`DialogFate::Alive`](crate::error::DialogFate::Alive)
    /// (a declined order or TAN) the dialog can be used on; after any other
    /// error end it ([`Dialog::end`]) and do not use it otherwise
    /// [Formals C.4].
    pub outcome: Result<Reply<O::Output>, Error>,
}

/// A request that was not sent: it was refused before sending, or the
/// application withdrew it. The dialog is handed back together with the
/// reason and can be used again.
///
/// Converting a `Refused` into an [`Error`] (as `?` does) drops the dialog
/// and leaves it for the bank to time out.
#[derive(Debug)]
pub struct Refused<D> {
    pub(crate) dialog: D,
    pub(crate) error: Box<Error>,
}

impl<D> Refused<D> {
    /// `dialog`, not used because of `error`.
    pub(crate) fn new(dialog: D, error: Error) -> Self {
        Self { dialog, error: Box::new(error) }
    }

    /// The reason.
    pub fn error(&self) -> &Error {
        &self.error
    }

    /// The dialog that is handed back.
    pub fn dialog(&self) -> &D {
        &self.dialog
    }

    /// The untouched dialog and the reason.
    pub fn into_parts(self) -> (D, Error) {
        (self.dialog, *self.error)
    }
}

/// Why the answer to a challenge was not built ([`Dialog::resume`]):
/// nothing was sent.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unanswered<O: Operation> {
    /// The application cancelled the challenge. The dialog is handed back;
    /// the order of a TAN or payee challenge was not authorised and is not
    /// executed. `in_doubt` is the order of a cancelled decoupled approval,
    /// which the user may have given on the other device already
    /// (PINTAN B.4.2.2): record it as an order in doubt.
    Cancelled {
        /// The dialog of the challenge, usable again.
        dialog: Dialog<Authenticated>,
        /// The order a cancelled decoupled approval leaves in doubt.
        in_doubt: Option<super::OrderIntent>,
    },
    /// The answer cannot be built or does not fit the challenge (another
    /// access, the bank's limit of status requests, a reaction the
    /// challenge does not take, a failing entropy source). The challenge
    /// comes back unanswered with its dialog inside, the reason in
    /// [`Challenge::not_sent`]: nothing is lost.
    Refused(Challenge<O>),
}

impl<D> From<Refused<D>> for Error {
    fn from(refused: Refused<D>) -> Self {
        *refused.error
    }
}

impl<D> fmt::Display for Refused<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl<D: fmt::Debug> std::error::Error for Refused<D> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.error)
    }
}

/// What a request that was never sent gives back ([`super::Transmit::unsent`]).
#[derive(Debug)]
#[non_exhaustive]
pub enum Unsent<O: Operation> {
    /// The request was built by [`Dialog::execute`]: the dialog as it was
    /// before. The message number is not consumed; execute the operation
    /// again.
    Dialog(Dialog<Authenticated>),
    /// The request was built by [`Dialog::resume`]: the challenge,
    /// unanswered again, with the dialog inside. Answer it again.
    Challenge(Challenge<O>),
    /// The request would have opened a dialog: there is nothing to give
    /// back. Make the call again.
    Nothing,
}
