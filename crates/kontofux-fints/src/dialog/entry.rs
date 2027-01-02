//! The calls that build requests: opening, executing, resuming and ending
//! dialogs. Each refuses before anything is built what cannot be sent.

use super::build::{self, Opening, Reaction as BuiltReaction};
use super::handle::DialogContext;
use super::plan::{Plan, PlanCx, plan_of};
use super::procedure;
use super::segments::{HKIDN, HKTAN, hksyn};
use super::transmit::Origin;
use super::{Anonymous, Authenticated, Dialog, End, Exec, Open, Operation, OrderIntent, OrderStage};
use super::{OperationKind, Synchronize, TanMedia, Transmit};
use crate::compat::Quirk;
use crate::dialog::Next;
use crate::dialog::resubmission::{Resubmission, VopStep};
use crate::dialog::vop;
use crate::env::Env;
use crate::error::{Error, NotOffered, SetupRequired};
use crate::limits::{LimitExceeded, LimitKind};
use crate::sca::{Pending, Reaction, Resume};
use crate::security::{Credentials, SecurityMethod};
use crate::setup::Setup;
use crate::state::AccessState;
use crate::types::TanMethodId;

use super::{Refused, Unanswered};

/// Refuses a state that belongs to another access than `setup` describes.
pub(super) fn check_access(setup: &Setup, state: &AccessState) -> Result<(), Error> {
    if state.belongs_to(setup.access()) { Ok(()) } else { Err(Error::WrongAccess) }
}

/// Checks what every authenticated dialog after the synchronisation needs
/// before any message is built: a system id and a TAN method, or none for a
/// bank without strong customer authentication over FinTS
/// ([`AccessState::uses_one_step`]). Returns the security function.
pub(super) fn check_synchronised(state: &AccessState) -> Result<TanMethodId, Error> {
    if state.system_id().is_none() {
        return Err(Error::Setup(SetupRequired::Synchronization));
    }
    state.dialog_method().ok_or(Error::Setup(SetupRequired::TanMethod))
}

/// Checks what a dialog for business transactions needs in addition: the TAN
/// medium, where the chosen method requires one. Key credentials need
/// neither method nor medium: the signature authenticates every message
/// (HBCI B.1.1); their dialogs use the security function of the one-step
/// method, `999`, which sends no `HKTAN`.
fn check_ready(state: &AccessState, credentials: &Credentials) -> Result<TanMethodId, Error> {
    if credentials.method() == SecurityMethod::Rah {
        return match state.system_id() {
            Some(_) => Ok(TanMethodId::ONE_STEP),
            None => Err(Error::Setup(SetupRequired::Synchronization)),
        };
    }
    let method = check_synchronised(state)?;
    if state.tan_medium_required() {
        return Err(Error::Setup(SetupRequired::TanMedium));
    }
    Ok(method)
}

/// The security function a dialog of `credentials` starts with when it has
/// no system id yet: the chosen TAN method, else the one-step method; key
/// credentials always the one-step function (no `HKTAN`).
pub(super) fn opening_method(state: &AccessState, credentials: &Credentials) -> TanMethodId {
    match credentials.method() {
        SecurityMethod::Rah => TanMethodId::ONE_STEP,
        _ => state.selected_tan_method().map_or(TanMethodId::ONE_STEP, |method| method.id()),
    }
}

impl Dialog<Anonymous> {
    /// Builds the initialisation of an anonymous dialog. Its answer carries
    /// the bank parameter data. Many banks refuse anonymous dialogs; that is
    /// reported as an error with the bank's codes and is not a reason for
    /// concern.
    ///
    /// Refused before anything is built with [`NotOffered::AnonymousDialog`]
    /// where a rule says the bank does not admit one
    /// ([`Quirk::NoAnonymousDialog`]).
    pub fn open(setup: &Setup, state: &AccessState, env: &mut Env<'_>) -> Result<Transmit<Open<Anonymous>>, Error> {
        check_access(setup, state)?;
        let context = super::handle::DialogContext::new(setup, state, None);
        if context.profile.has(&Quirk::NoAnonymousDialog) {
            return Err(Error::NotOffered(NotOffered::AnonymousDialog));
        }
        let built = build::anonymous_init(setup, state, env)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }

    /// Builds the message that ends the dialog.
    pub fn end(self, env: &mut Env<'_>) -> Result<Transmit<End<Anonymous>>, Error> {
        let _ = env;
        let built = build::anonymous_end(&self)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }
}

impl Dialog<Authenticated> {
    /// Builds the initialisation of an authenticated dialog with the TAN
    /// method chosen in `state`.
    ///
    /// Fails before any I/O with [`Error::Setup`] if the access was never
    /// synchronised or a required TAN method or TAN medium is not chosen. A
    /// missing TAN medium is found out with [`Dialog::list_tan_media`].
    pub fn open(
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Open<Authenticated>>, Error> {
        check_access(setup, state)?;
        let method = check_ready(state, credentials)?;
        let opening = Opening::new(setup, state, method, state.system_id().cloned());
        let built = build::signed_init(&opening, &Plan::new(HKIDN), state, credentials, env)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }

    /// Builds the initialisation of a synchronisation dialog (Formals C.8).
    /// It needs no prior state: this is how an access is set up.
    ///
    /// The dialog uses the chosen TAN method if there is one, the one-step
    /// function 999 otherwise, which asks the bank for the methods allowed
    /// for the user (return code 3920, PINTAN B.4.3.1). A bank that demands
    /// strong authentication refuses the latter (9075); the only allowed
    /// method is then chosen from its answer, and synchronising again uses
    /// it.
    ///
    /// A chosen method that needs a TAN medium needs a chosen medium too:
    /// fails before any I/O with [`Error::Setup`]
    /// ([`SetupRequired::TanMedium`]) otherwise. The bank ignores the
    /// filler only in the dialog that lists the media [PINTAN B.4.3.1.3];
    /// Sparkassen refuse it here with 9955. List the media
    /// with [`Dialog::list_tan_media`] first, which needs no system id.
    pub fn synchronize(
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Exec<Synchronize>>, Error> {
        check_access(setup, state)?;
        let method = opening_method(state, credentials);
        let opening = Opening::new(setup, state, method, None);
        let plan = Plan::new(HKIDN).segment(hksyn());
        let built = build::signed_init(&opening, &plan, state, credentials, env)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }

    /// Builds the initialisation of a dialog that only lists the user's TAN
    /// media, for an access whose TAN method needs a medium that is not
    /// chosen yet (PINTAN B.4.3.1.3). The standard asks to end this dialog
    /// once the list arrived.
    ///
    /// It needs no system id: the standard runs it "beim Erstzugang mit
    /// einem neuen TAN-Verfahren", before the synchronisation that needs
    /// the medium; the system id is sent where there is
    /// one. Fails before any I/O with [`Error::Setup`] if no TAN method is
    /// chosen or no parameter data are known.
    pub fn list_tan_media(
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Exec<TanMedia>>, Error> {
        check_access(setup, state)?;
        procedure::check_operation(OperationKind::TanMedia, credentials)?;
        if state.bank().is_none() {
            return Err(Error::Setup(SetupRequired::Synchronization));
        }
        let method = state.dialog_method().ok_or(Error::Setup(SetupRequired::TanMethod))?;
        let mut opening = Opening::new(setup, state, method, state.system_id().cloned());
        opening.medium_filler = true;
        let plan = plan_of(&TanMedia::all(), &PlanCx { state, profile: &opening.context.profile, answered: None })?;
        let built = build::signed_init(&opening, &plan, state, credentials, env)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }

    /// Builds the message for `op`.
    ///
    /// For an order, the request names it ([`Transmit::order`]) with the
    /// reference the application gave the operation
    /// ([`Operation::reference`]).
    ///
    /// If the request is refused before sending (not offered by the bank,
    /// not permitted for the account, not representable), the dialog is
    /// handed back in the error and can be used again.
    pub fn execute<O: Operation>(
        mut self,
        op: O,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Exec<O>>, Refused<Self>> {
        self.again = None;
        let fits =
            procedure::check_dialog(&self, credentials).and_then(|()| procedure::check_operation(O::KIND, credentials));
        if let Err(error) = fits {
            return Err(Refused::new(self, error));
        }
        let answered = Some((&self.id, self.next_message.saturating_sub(1)));
        let plan = plan_of(&op, &PlanCx { state, profile: &self.context.profile, answered }).and_then(|mut plan| {
            plan.vop = vop::request(&plan, state, &self.context.profile)?;
            Ok(plan)
        });
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => return Err(Refused::new(self, error)),
        };
        let mut built = match build::execute(&self, &plan, state, credentials, env) {
            Ok(built) => built,
            Err(error) => return Err(Refused::new(self, error)),
        };
        let reference = op.reference().cloned();
        let order = plan.order.then(|| {
            OrderIntent::new(O::KIND, OrderStage::Submission, self.id.clone(), self.next_message)
                .with_reference(reference.clone())
        });
        built.sent.reference = reference;
        built.sent.acts_on = plan.acts_on;
        Ok(Transmit::new(built.request, built.sent, Origin::Dialog(self), order))
    }

    /// Builds the message that continues a suspended operation: the TAN or a
    /// status request (PINTAN B.4.2).
    ///
    /// Works in the process that received the challenge and in a later one.
    /// If the bank no longer knows the dialog, the answer yields
    /// [`Error::DialogGone`], or [`Error::InDoubt`] for a status request and
    /// for the TAN of a PIN change or a lock.
    ///
    /// Nothing is sent ([`Unanswered`]) when the application cancelled the
    /// challenge, which hands the dialog back (a pending order is abandoned
    /// by not authorising it, which needs no message), and when the answer
    /// cannot be sent: the continuation belongs to another access than
    /// `setup` describes ([`Error::WrongAccess`]), the bank's limit of status
    /// requests is reached ([`LimitKind::Polls`]), or the request cannot be
    /// built. Then the challenge comes back, unanswered.
    pub fn resume<O: Operation>(
        resume: Resume<O>,
        setup: &Setup,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Exec<O>>, Unanswered<O>> {
        let (mut pending, reaction) = resume.into_parts();
        if !pending.dialog().belongs_to(setup) {
            return refuse(pending, Error::WrongAccess);
        }
        pending.suspended_mut().dialog.read_as(setup);
        answer::<O>(pending, reaction, credentials, env)
    }

    /// Builds, in this new dialog, the answer to a challenge whose own
    /// dialog the bank no longer knows: the TAN or the status request,
    /// linked to the order by the bank's order reference alone. The bank
    /// allows that where its `HITANS` say "TAN zeitversetzt /
    /// dialogübergreifend erlaubt" (PINTAN B.1, B.4.2.1; "TAN Zeit- und
    /// Dialogbezug" 2 or 3); never for the authentication of a dialog
    /// initialisation.
    ///
    /// The dialog of the challenge is given up. Nothing is sent, and this
    /// dialog is handed back, when the challenge belongs to another access
    /// ([`Error::WrongAccess`]), the bank does not allow it or the dialog
    /// uses another TAN method ([`NotOffered::NotAllowed`]), and for the
    /// reasons of [`Dialog::resume`].
    pub fn continue_in<O: Operation>(
        self,
        resume: Resume<O>,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Exec<O>>, Refused<Self>> {
        let (mut pending, reaction) = resume.into_parts();
        if pending.dialog().context.owner != self.context.owner {
            return Err(Refused::new(self, Error::WrongAccess));
        }
        let permitted =
            state.bank().and_then(|bank| bank.method(self.method)).is_some_and(|method| method.cross_dialog);
        let answered = pending.suspended().next.answer().is_some();
        if !permitted
            || !answered
            || pending.dialog().method != self.method
            || pending.suspended().next.initialisation()
        {
            let what = "the answer to a challenge in another dialog";
            return Err(Refused::new(self, Error::NotOffered(NotOffered::NotAllowed { segment: HKTAN, what })));
        }
        drop(std::mem::replace(&mut pending.suspended_mut().dialog, self));
        answer::<O>(pending, reaction, credentials, env).map_err(|unanswered| match unanswered {
            // A cancelled approval of an order is in doubt;
            // the dialog is handed back.
            Unanswered::Cancelled { dialog, in_doubt } => {
                let error = in_doubt.map_or(Error::Cancelled, |order| {
                    Error::InDoubt(crate::outcome::InDoubt::approval_dropped(&order, true))
                });
                Refused::new(dialog, error)
            }
            Unanswered::Refused(challenge) => {
                let mut suspended = challenge.into_pending().into_suspended();
                let error = suspended.not_sent.take().map_or(Error::Cancelled, |error| *error);
                Refused::new(suspended.dialog, error)
            }
        })
    }

    /// Builds the message that ends the dialog. It is signed like every
    /// message of an authenticated dialog.
    pub fn end(self, credentials: &Credentials, env: &mut Env<'_>) -> Result<Transmit<End<Authenticated>>, Error> {
        let built = build::signed_end(&self, credentials, env)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }
}

/// Builds the answer to the challenge `pending` in its dialog: `HKTAN`
/// process 2 with the TAN or process S (PINTAN B.4.2), or for a payee
/// challenge the order again with `HKVPA` or `HKVPP` alone (VOP E.8.1).
/// A cancel hands the dialog back; a reaction that does not fit the
/// challenge, a status request beyond the bank's maximum or a request that
/// cannot be built hands the challenge back.
fn answer<O: Operation>(
    pending: Pending,
    reaction: Reaction,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Transmit<Exec<O>>, Unanswered<O>> {
    if matches!(reaction, Reaction::Cancel) {
        let in_doubt = match &pending {
            Pending::Decoupled(inner) => inner.suspended.approval_in_doubt(),
            Pending::Tan(_) | Pending::Payee(_) => None,
        };
        return Err(Unanswered::Cancelled { dialog: pending.into_suspended().dialog, in_doubt });
    }
    if let Pending::Payee(inner) = &pending {
        let fits = matches!(
            (&reaction, &inner.suspended.next),
            (Reaction::ConfirmPayee, Next::Payee(Resubmission { step: VopStep::Confirm { .. }, .. }))
                | (Reaction::Poll, Next::Payee(Resubmission { step: VopStep::Poll { .. }, .. }))
        );
        return match fits {
            true => payee::<O>(pending, credentials, env),
            false => refuse(pending, mismatch()),
        };
    }
    let Some(continuation) = pending.suspended().next.answer() else { return refuse(pending, mismatch()) };
    // The bound of status requests, once they are used up.
    let exhausted = continuation.max_polls.filter(|_| continuation.polls_left() == Some(0));
    let (answer, stage) = match (&reaction, exhausted) {
        (Reaction::Tan(tan), _) => (BuiltReaction::Tan(tan), OrderStage::Authorisation),
        (Reaction::Poll, Some(max)) => {
            return refuse(pending, Error::Limit(LimitExceeded::new(LimitKind::Polls, u64::from(max))));
        }
        (Reaction::Poll, None) => (BuiltReaction::Poll, OrderStage::StatusRequest),
        (Reaction::Cancel | Reaction::ConfirmPayee, _) => return refuse(pending, mismatch()),
    };
    let suspended = pending.suspended();
    let mut built = match build::answer(&suspended.dialog, continuation, &answer, credentials, env) {
        Ok(built) => built,
        Err(error) => return refuse(pending, error),
    };
    let order = suspended.kind.is_order().then(|| intent::<O>(&pending, stage));
    built.sent.order = order.is_some();
    built.sent.reference = pending.reference().cloned();
    built.sent.prompt_text = pending.decoupled_text().map(str::to_owned);
    built.sent.prompt_valid_until = pending.decoupled_valid_until();
    built.sent.payee = suspended.payee.clone();
    Ok(Transmit::new(built.request, built.sent, Origin::Answer(pending), order))
}

/// Builds the next request of a payee challenge: the order confirmed with
/// `HKVPA` (an order message, [VOP E.8.1 (4)]), or `HKVPP` alone asking
/// again for the result, which executes nothing.
fn payee<O: Operation>(
    pending: Pending,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Transmit<Exec<O>>, Unanswered<O>> {
    let Pending::Payee(inner) = &pending else { return refuse(pending, mismatch()) };
    let Next::Payee(resubmission) = &inner.suspended.next else { return refuse(pending, mismatch()) };
    let mut built = match build::resubmit(&inner.suspended.dialog, resubmission, credentials, env) {
        Ok(built) => built,
        Err(error) => return refuse(pending, error),
    };
    built.sent.reference = pending.reference().cloned();
    built.sent.payee = Some(inner.check.clone());
    let order = built.sent.order.then(|| intent::<O>(&pending, OrderStage::Submission));
    Ok(Transmit::new(built.request, built.sent, Origin::Answer(pending), order))
}

/// The intent of a request that continues `pending` at `stage`.
fn intent<O: Operation>(pending: &Pending, stage: OrderStage) -> OrderIntent {
    let dialog = pending.dialog();
    OrderIntent::new(O::KIND, stage, dialog.id.clone(), dialog.next_message)
        .with_reference(pending.reference().cloned())
}

/// Hands the challenge `pending` back, unanswered, with `error` as the
/// reason it was not sent; nothing is sent.
fn refuse<O: Operation, T>(pending: Pending, error: Error) -> Result<T, Unanswered<O>> {
    let mut challenge = pending.into_challenge::<O>();
    challenge.set_not_sent(error);
    Err(Unanswered::Refused(challenge))
}

/// A reaction that does not fit the challenge, such as polling for a payee
/// result that is complete.
fn mismatch() -> Error {
    Error::NotOffered(NotOffered::NotAllowed { segment: HKTAN, what: "this answer to the challenge" })
}

impl<'a> Opening<'a> {
    pub(super) fn new(
        setup: &'a Setup,
        state: &AccessState,
        method: TanMethodId,
        system_id: Option<crate::types::SystemId>,
    ) -> Self {
        let context = Box::new(DialogContext::new(setup, state, system_id));
        Self { setup, method, context, medium_filler: false, sealing: crate::security::Sealing::Signed }
    }
}
