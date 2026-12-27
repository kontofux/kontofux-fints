//! What an answer means for each flow: an open dialog, a challenge, the
//! result of an operation or why there is none (Formals C, PINTAN B.4).
//! The meaning of the codes comes from one decision table
//! ([`super::decision`]); this module carries it out.

mod order;

pub(super) use self::order::Order;

use self::order::Stake;
use super::again::Untanned;
use super::answer::{self, Answer, Read};
use super::build::{Sent, Step};
use super::continuation::{Continuation, Next};
use super::decision::{self, Decision, Facts, Payee};
use super::demand::{demand, reference_of};
use super::plan::AnswerCx;
use super::transmit::{Exchange, Origin};
use super::vop::{self, VopFlow};
use super::{
    Anonymous, Authenticated, Dialog, Exec, Executed, Login, Open, Opened, Operation, OperationKind, Progress,
};
use crate::error::{Error, ProtocolError, TanRefusal};
use crate::feedback::{Rejection, Reply, ReturnCode};
use crate::outcome::{DoubtReason, InDoubt};
use crate::sca::Challenge;
use crate::security::Credentials;
use crate::state::AccessState;
use crate::types::DialogId;

/// The answer to an anonymous initialisation: the open dialog.
pub(crate) fn anonymous(
    exchange: Exchange,
    response: &[u8],
    state: &mut AccessState,
) -> Result<Opened<Anonymous>, Error> {
    let sent = exchange.sent;
    let received = answer::receive(response, &sent, None)?;
    let answer = answer::read(&received, &sent, state)?;
    let reply = answer.reply((), &sent, &[]);
    Ok(Opened { dialog: opened(&answer, &sent), reply })
}

/// The answer to a dialog end, opened with the dialog's credentials if it
/// has any.
pub(crate) fn end(
    exchange: Exchange,
    response: &[u8],
    credentials: Option<&Credentials>,
    state: &mut AccessState,
) -> Result<Reply<()>, Error> {
    let received = answer::receive(response, &exchange.sent, credentials)?;
    let answer = answer::read(&received, &exchange.sent, state)?;
    Ok(answer.reply((), &exchange.sent, &[]))
}

/// The answer to the initialisation of an authenticated dialog: the open
/// dialog, or a challenge if the bank demands strong customer
/// authentication for the login (PINTAN B.4.3.3, B.4.3.4). An answer with
/// 3072 "Neue Anmeldedaten" opens the dialog all the same: the caller ends
/// it and reports the new login data (`answer::new_login_data`).
pub(crate) fn login(
    exchange: Exchange,
    response: &[u8],
    credentials: &Credentials,
    state: &mut AccessState,
) -> Result<Progress<Open<Authenticated>>, Error> {
    let sent = exchange.sent;
    let received = answer::receive(response, &sent, Some(credentials))?;
    let answer = answer::read(&received, &sent, state)?;
    super::adopt_announced(&answer, &sent, credentials);
    let facts = facts(&answer, &sent, state, &[], Payee::Continue)?;
    let reply = answer.reply((), &sent, &[]);
    let dialog = opened(&answer, &sent);
    Ok(match decision::decide(&facts) {
        Decision::Challenge(demanded) => {
            let demand = demand(&answer, &sent, state, None, demanded)?;
            let order = Order { reference: None, acts_on: None, payee: None, confirm: None, fresh: None };
            Progress::Challenge(demand.challenge::<Login>(dialog, order))
        }
        _ => Progress::Done(Opened { dialog, reply }),
    })
}

/// The answer to an operation, to the initialisation of a dialog of its own
/// (synchronisation, TAN media), or to the answer to a challenge.
///
/// An error after the answer proved to belong to the open dialog comes back
/// with the dialog ([`Executed::outcome`]), so that the caller can end it
/// (docs/API.md §4.1); every error about an order is settled by [`Stake`].
pub(crate) fn execute<O: Operation>(
    mut exchange: Exchange,
    response: &[u8],
    credentials: &Credentials,
    state: &mut AccessState,
) -> Result<Progress<Exec<O>>, Error> {
    let stake = Stake::of(&exchange.sent);
    let untanned = Untanned::of(&mut exchange.sent);
    match answered::<O>(exchange, response, credentials, state) {
        Ok(Progress::Done(Executed { mut dialog, outcome: Err(error) })) => {
            if let Some(untanned) = untanned {
                untanned.settle(&error, Some(&mut dialog), state);
            }
            Ok(Progress::Done(Executed { dialog, outcome: Err(stake.settle(error)) }))
        }
        Ok(progress) => Ok(progress),
        Err(error) => {
            if let Some(untanned) = untanned {
                untanned.settle(&error, None, state);
            }
            Err(stake.settle(error))
        }
    }
}

fn answered<O: Operation>(
    exchange: Exchange,
    response: &[u8],
    credentials: &Credentials,
    state: &mut AccessState,
) -> Result<Progress<Exec<O>>, Error> {
    let Exchange { sent, origin } = exchange;
    let received = answer::receive(response, &sent, Some(credentials))?;
    let mut answer = match answer::read_in_dialog(&received, &sent, state) {
        Ok(Read::Answer(answer)) => answer,
        Ok(Read::Refused(error)) => return in_dialog(origin, error),
        Err(error) => return Err(refused::<O>(error, state)),
    };
    if sent.step == Step::Init {
        super::adopt_announced(&answer, &sent, credentials);
    }
    let (dialog, order, continuation) = carried(origin, &answer, &sent);
    if sent.step == Step::Init {
        if let Some(error) = answer::new_login_data(&answer.feedback) {
            return Ok(failed(dialog, error));
        }
    }
    let read = Reading { order, continuation };
    match decided::<O>(&mut answer, &sent, state, dialog, read) {
        Ok(progress) => Ok(progress),
        Err(Failed { dialog, error }) => Ok(failed(dialog, error)),
    }
}

/// The dialog of a request whose message the bank refused while keeping
/// the dialog, with the refusal: the caller ends the dialog.
fn in_dialog<O: Operation>(origin: Origin, error: Error) -> Result<Progress<Exec<O>>, Error> {
    let dialog = match origin {
        Origin::Fresh => return Err(error),
        Origin::Dialog(dialog) => dialog.advanced(),
        Origin::Answer(pending) => pending.into_suspended().dialog.advanced(),
    };
    Ok(failed(dialog, error))
}

fn failed<O: Operation>(dialog: Dialog<Authenticated>, error: Error) -> Progress<Exec<O>> {
    Progress::Done(Executed { dialog, outcome: Err(error) })
}

/// An error after the answer proved to belong to the dialog, with the
/// dialog.
struct Failed {
    dialog: Dialog<Authenticated>,
    error: Error,
}

/// What an answer is read with besides the request: the order as it goes
/// on and the continuation of the challenge the request answered.
struct Reading {
    order: Order,
    continuation: Option<Continuation>,
}

/// Carries out the decision of the table for an answer that belongs to the
/// dialog.
fn decided<O: Operation>(
    answer: &mut Answer<'_>,
    sent: &Sent,
    state: &mut AccessState,
    dialog: Dialog<Authenticated>,
    read: Reading,
) -> Result<Progress<Exec<O>>, Failed> {
    let Reading { mut order, continuation } = read;
    let (vop, payee, payee_settled) = match vop::flow(answer, sent, state) {
        Ok(VopFlow::Continue { check, confirm }) => {
            let settled = vop::settled(answer, sent, confirm.is_some());
            order.learn(check, confirm);
            (None, Payee::Continue, settled)
        }
        Ok(VopFlow::Decide(check, step)) => (Some((check, step)), Payee::Decide, false),
        Err(error) => return Err(Failed { dialog, error }),
    };
    let segments = order_segments(sent);
    let facts = match facts(answer, sent, state, &segments, payee) {
        Ok(facts) => Facts { payee_settled, ..facts },
        Err(error) => return Err(Failed { dialog, error }),
    };
    let feedback = || answer.feedback.clone();
    let deviations = || answer.deviations.as_slice().to_vec();
    let error = match decision::decide(&facts) {
        Decision::Executed => return executed::<O>(answer, sent, state, dialog, order, &refers_to(sent)),
        Decision::Payee => match vop.map(|(check, step)| vop::resubmission(sent, step).map(|next| (check, next))) {
            Some(Ok((check, next))) => {
                let suspended = order.suspend::<O>(dialog, Next::Payee(next), None);
                return Ok(Progress::Challenge(Challenge::payee(suspended, check)));
            }
            Some(Err(error)) => error,
            None => Error::Protocol(ProtocolError::Undecided(feedback())),
        },
        Decision::Challenge(demanded) => match demand(answer, sent, state, continuation.as_ref(), demanded) {
            Ok(demand) => return Ok(Progress::Challenge(demand.challenge::<O>(dialog, order))),
            Err(error) => error,
        },
        Decision::Rejected => Error::Rejected(Rejection::new(feedback(), deviations())),
        Decision::WrongTan(problem) => Error::WrongTan(TanRefusal::new(problem, feedback(), false)),
        Decision::InDoubt(reason) => doubt(reason, answer, sent),
        Decision::Undecided => Error::Protocol(ProtocolError::Undecided(feedback())),
    };
    Err(Failed { dialog, error })
}

fn doubt(reason: DoubtReason, answer: &Answer<'_>, sent: &Sent) -> Error {
    let doubt = InDoubt::new(reason).with_answer(answer.feedback.clone(), answer.deviations.as_slice().to_vec());
    Error::InDoubt(doubt.with_reference(sent.reference.clone()))
}

/// The facts the decision table looks at.
fn facts<'a>(
    answer: &'a Answer<'_>,
    sent: &Sent,
    state: &AccessState,
    segments: &'a [u16],
    payee: Payee,
) -> Result<Facts<'a>, Error> {
    let method = state.bank().and_then(|bank| bank.method(sent.method));
    Ok(Facts {
        feedback: &answer.feedback,
        asked: answer::asked(sent),
        segments,
        hktan: sent.hktan.map(|tan| tan.number),
        payee_segment: sent.vop.as_ref().map(|vop| vop.number),
        hitan: reference_of(answer, sent)?,
        payee,
        payee_settled: sent.vop.is_none(),
        decoupled_method: method.is_some_and(|method| method.decoupled()),
        result: has_result(answer, sent),
    })
}

/// Whether the answer carries the operation's own response segment: the
/// `HI…` segment of its `HK…` request [Formals B.7.1 "Kundenauftrag" and
/// "Kreditinstitutsrückmeldung"]. Other data segments (`HIKIM`, parameter
/// data) are no result of the order.
fn has_result(answer: &Answer<'_>, sent: &Sent) -> bool {
    let Some(kind) = sent.authorised.as_str().strip_prefix("HK") else { return false };
    answer.incoming.segments().any(|segment| segment.head().id.as_str().strip_prefix("HI") == Some(kind))
}

/// The dialog an answer continues and the order as it goes on: fresh from
/// the request, or carried over from the challenge the request answered,
/// with that challenge's continuation.
fn carried(origin: Origin, answer: &Answer<'_>, sent: &Sent) -> (Dialog<Authenticated>, Order, Option<Continuation>) {
    let (dialog, previous) = match origin {
        Origin::Fresh => (opened(answer, sent), None),
        Origin::Dialog(dialog) => (dialog.advanced(), None),
        Origin::Answer(pending) => {
            let suspended = pending.into_suspended();
            let carried = (suspended.reference, suspended.acts_on);
            (suspended.dialog.advanced(), Some((suspended.next, carried, suspended.payee)))
        }
    };
    let (continuation, (reference, acts_on), payee) = match previous {
        Some((next, carried, payee)) => (next.answer().cloned(), carried, payee.or_else(|| sent.payee.clone())),
        None => (None, (sent.reference.clone(), sent.acts_on.clone()), sent.payee.clone()),
    };
    (dialog, Order { reference, acts_on, payee, confirm: None, fresh: None }, continuation)
}

/// The operation's result from an answer the decision table found
/// executed.
fn executed<O: Operation>(
    answer: &mut Answer<'_>,
    sent: &Sent,
    state: &mut AccessState,
    dialog: Dialog<Authenticated>,
    order: Order,
    refers_to: &[u16],
) -> Result<Progress<Exec<O>>, Failed> {
    // RAH has no TAN method to choose (HBCI B.1.1).
    let pin_tan = sent.mechanism == crate::security::SecurityMethod::Pin;
    let method_selected = O::KIND == OperationKind::Synchronize && pin_tan && state.select_only_method();
    let read = Output { refers_to, method_selected, payee: order.payee, acts_on: order.acts_on, dialog: dialog.id() };
    match output::<O>(answer, sent, state, read) {
        Ok(value) => {
            let reply = answer.reply(value, sent, refers_to);
            Ok(Progress::Done(Executed { dialog, outcome: Ok(reply) }))
        }
        Err(error) => {
            let error = unavailable(error, answer, sent, refers_to);
            Err(Failed { dialog, error })
        }
    }
}

/// An answer to a request without an order that lacks the operation's
/// result segment, in which the bank says that the information is not
/// available ("Nicht verfügbar", 3010 for one of the operation's segments
/// [Codes B.3]; "Es liegen keine Einträge vor" [Messages C.2.1.2]), is the
/// bank declining to deliver, not a broken dialog: the dialog stays open
/// and the application gets the bank's return codes as a [`Rejection`].
/// An order is never settled this way, because a rejection says it was not
/// executed. Any other `error` is returned as it is.
fn unavailable(error: Error, answer: &Answer<'_>, sent: &Sent, segments: &[u16]) -> Error {
    let said = |number: &u16| answer.feedback.for_segment(*number).any(|item| item.code() == ReturnCode::NO_ENTRIES);
    let not_available = !sent.order && segments.iter().any(said);
    match error {
        Error::Protocol(ProtocolError::MissingSegment(_)) if not_available => {
            Error::Rejected(Rejection::new(answer.feedback.clone(), answer.deviations.as_slice().to_vec()))
        }
        error => error,
    }
}

/// The numbers of the request segments that carry the operation: its own
/// segments, or for the answer to a challenge the `HKTAN` (the answer to
/// process 2 or S refers to it). The payee check segment is not the order:
/// its codes only refuse it (`Facts::payee_segment`).
fn order_segments(sent: &Sent) -> Vec<u16> {
    match sent.step {
        Step::Answer => sent.hktan.map(|tan| vec![tan.number]).unwrap_or_default(),
        _ => sent.parts.clone(),
    }
}

/// The numbers of the request segments whose answers belong to the
/// operation's result: [`order_segments`] and the payee check segment.
fn refers_to(sent: &Sent) -> Vec<u16> {
    let mut numbers = order_segments(sent);
    numbers.extend(sent.vop.as_ref().map(|vop| vop.number));
    numbers
}

/// A synchronisation that the bank refused because it demands strong
/// authentication (9075, Codes B.4) selects the only allowed method, so
/// that the driver can synchronise again with it (PINTAN B.4.3.1).
fn refused<O: Operation>(error: Error, state: &mut AccessState) -> Error {
    let sca_missing = error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::SCA_MISSING));
    if O::KIND == OperationKind::Synchronize && sca_missing {
        state.select_only_method();
    }
    error
}

/// The dialog the bank opened with its answer to an initialisation.
pub(super) fn opened<P: super::Phase>(answer: &Answer<'_>, sent: &Sent) -> Dialog<P> {
    let id = answer.incoming.header().dialog_id.clone();
    Dialog::opened(id, sent.protocol, sent.method, sent.mechanism, sent.context.clone())
}

/// What the result of an operation is read with, besides the answer.
struct Output<'a> {
    refers_to: &'a [u16],
    method_selected: bool,
    payee: Option<crate::sca::PayeeCheck>,
    acts_on: Option<String>,
    dialog: &'a DialogId,
}

/// The typed result of the operation.
fn output<O: Operation>(
    answer: &mut Answer<'_>,
    sent: &Sent,
    state: &AccessState,
    output: Output<'_>,
) -> Result<O::Output, Error> {
    let mut cx = AnswerCx {
        incoming: &answer.incoming,
        feedback: &answer.feedback,
        state,
        deviations: &mut answer.deviations,
        diagnostics: &mut answer.diagnostics,
        conformance: sent.context.profile.conformance(),
        refers_to: output.refers_to,
        changes: answer.changes,
        method_selected: output.method_selected,
        payee: output.payee,
        acts_on: output.acts_on,
        dialog: output.dialog,
        message: sent.number,
    };
    O::output(&mut cx)
}
