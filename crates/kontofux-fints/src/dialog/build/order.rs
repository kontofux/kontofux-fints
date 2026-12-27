//! Order messages: an operation in an open dialog, and an order sent
//! again after a Verification of Payee.

use super::{Body, Built, SentTan, Step, sealed, sent_in};
use crate::compat::Quirk;
use crate::dialog::plan::{Part, Plan};
use crate::dialog::procedure;
use crate::dialog::resubmission::{OrderTan, Renumbered, Resubmission, VopStep};
use crate::dialog::segments::{hktan, hktan_version, invalid, medium};
use crate::dialog::vop::{SentVop, VopRequest};
use crate::dialog::{Authenticated, Dialog};
use crate::env::Env;
use crate::error::{Error, NotOffered};
use crate::security::{Credentials, Sealing};
use crate::state::AccessState;
use crate::types::SegmentId;
use crate::v3::segment::pintan::TanProcess;
use crate::v3::wire::SegmentBuf;

/// An operation in an open dialog: its segments, then `HKTAN` process 4 if
/// the dialog is a two-step one and the bank does not exempt the
/// transaction from a TAN in `HIPINS` (PINTAN B.4.2.1.1, B.8.1). The
/// segment of a Verification of Payee precedes the order [VOP E.8.1 (1)].
///
/// A transaction `HIPINS` exempts still gets `HKTAN` where a rule says so
/// ([`Quirk::AuthoriseAlways`]) or the bank answered it with 9075 before
/// (Consorsbank, HypoVereinsbank). A plan that must not need the user is
/// refused where it would get one ([`Plan::unattended`]).
pub(crate) fn execute(
    dialog: &Dialog<Authenticated>,
    plan: &Plan,
    state: &AccessState,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    let with_tan = dialog.method.is_two_step() && authorisation_needed(dialog, plan.authorised, state);
    if with_tan && plan.unattended {
        return Err(Error::NotOffered(NotOffered::AuthenticationRequired { segment: plan.authorised }));
    }
    let tan = match with_tan {
        true => Some(OrderTan {
            version: hktan_version(state, dialog.method, &dialog.context),
            medium: medium(state, dialog.method, false)?,
        }),
        false => None,
    };
    let parts: Vec<&dyn Part> = plan.parts.iter().map(|part| part.as_ref()).collect();
    let message = OrderMessage {
        authorised: plan.authorised,
        parts,
        vop: plan.vop.clone(),
        tan,
        order: plan.order,
        kept: Vec::new(),
    };
    let mut built = order_message(dialog, message, credentials, env)?;
    built.sent.unattended = plan.unattended;
    within_bank_limit(&built, state)?;
    Ok(built)
}

/// Refuses a request larger than the bank accepts ("Maximale
/// Nachrichtengröße" of `HIBPA`) before it is sent: "Zu
/// große Nachrichten dürfen nicht zur Versendung freigegeben werden"
/// [Formals D.2]; the application splits a large batch. The bank's limit is
/// for the decrypted message; the sealed one checked here is a few hundred
/// bytes larger, which errs on the safe side.
fn within_bank_limit(built: &Built, state: &AccessState) -> Result<(), Error> {
    match state.bank().and_then(|bank| bank.max_message_len()) {
        Some(max) if built.request.len() > max => {
            let max = u64::try_from(max).unwrap_or(u64::MAX);
            Err(Error::Limit(crate::limits::LimitExceeded::new(crate::limits::LimitKind::BankMessageLen, max)))
        }
        _ => Ok(()),
    }
}

/// Whether a request for `segment` in `dialog` carries `HKTAN`: unless the
/// bank's `HIPINS` exempts it ("TAN erforderlich" N, PINTAN B.8.1), and
/// even then where a rule or an earlier 9075 says the bank demands it.
fn authorisation_needed(dialog: &Dialog<Authenticated>, segment: SegmentId, state: &AccessState) -> bool {
    let exempt = state.bank().and_then(|bank| bank.tan_required(segment)) == Some(false);
    !exempt
        || dialog.context.profile.has(&Quirk::AuthoriseAlways { segment })
        || state.observed().refused_without_authorisation(segment)
}

/// The operation's segments of an earlier request sent once more, now with
/// `HKTAN` process 4: the bank answered them with 9075 although its
/// `HIPINS` exempts them. Never an order.
pub(crate) fn again(
    dialog: &Dialog<Authenticated>,
    again: &crate::dialog::Again,
    state: &AccessState,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    let renumbered: Vec<Renumbered> = again.segments.iter().cloned().map(Renumbered).collect();
    let tan = OrderTan {
        version: hktan_version(state, dialog.method, &dialog.context),
        medium: medium(state, dialog.method, false)?,
    };
    let message = OrderMessage {
        authorised: again.authorised,
        parts: renumbered.iter().map(|part| part as &dyn Part).collect(),
        vop: None,
        tan: Some(tan),
        order: false,
        kept: Vec::new(),
    };
    order_message(dialog, message, credentials, env)
}

/// An order sent again after a Verification of Payee: `HKVPA`, the order
/// unchanged and a new `HKTAN` [VOP E.8.1 (4)], or `HKVPP` alone for a
/// result still being computed [VOP C.10.7.1.1].
pub(crate) fn resubmit(
    dialog: &Dialog<Authenticated>,
    resubmission: &Resubmission,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    let renumbered: Vec<Renumbered> = resubmission.order.iter().cloned().map(Renumbered).collect();
    let (vop, parts, tan, order): (_, Vec<&dyn Part>, _, _) = match &resubmission.step {
        VopStep::Confirm { vop_id } => (
            VopRequest::Confirm { vop_id: vop_id.clone() },
            renumbered.iter().map(|part| part as &dyn Part).collect(),
            resubmission.tan.clone(),
            true,
        ),
        VopStep::Poll { reports, polling_id, touchdown } => {
            let poll = VopRequest::Poll {
                reports: reports.clone(),
                polling_id: polling_id.clone(),
                touchdown: touchdown.clone(),
            };
            (poll, Vec::new(), None, false)
        }
    };
    let message = OrderMessage {
        authorised: resubmission.authorised,
        parts,
        vop: Some(vop),
        tan,
        order,
        kept: resubmission.order.clone(),
    };
    let mut built = order_message(dialog, message, credentials, env)?;
    built.sent.order_tan = resubmission.tan.clone();
    Ok(built)
}

/// What an order message holds.
struct OrderMessage<'a> {
    authorised: SegmentId,
    parts: Vec<&'a dyn Part>,
    vop: Option<VopRequest>,
    /// `HKTAN` process 4 after the order, if any.
    tan: Option<OrderTan>,
    order: bool,
    /// The order's segments as first sent, when it is sent again.
    kept: Vec<SegmentBuf>,
}

/// Writes an order message: the segment of the Verification of Payee, the
/// order's segments, `HKTAN`.
fn order_message(
    dialog: &Dialog<Authenticated>,
    message: OrderMessage<'_>,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    procedure::check_dialog(dialog, credentials)?;
    let mut body = Body::sealed(Sealing::Signed);
    let vop = match message.vop {
        Some(request) => Some(SentVop { number: body.push(request.segment()?.as_ref())?, request }),
        None => None,
    };
    // The order's segments are kept for a payee check that may ask for them
    // again; a request without `HKTAN` in a two-step dialog for the bank
    // that demands one after all.
    let untanned = message.tan.is_none() && dialog.method.is_two_step();
    let keep = untanned || vop.as_ref().is_some_and(|vop| vop.request.submits_order());
    let (mut parts, mut kept) = (Vec::new(), message.kept);
    for part in message.parts {
        if keep {
            let (number, bytes) = body.push_kept(part)?;
            parts.push(number);
            kept.push(SegmentBuf::new(bytes, &dialog.context.limits).map_err(|_| invalid("segment"))?);
        } else {
            parts.push(body.push(part)?);
        }
    }
    let hktan = match &message.tan {
        Some(tan) => {
            let part = hktan(tan.version, TanProcess::Four, Some(message.authorised), None, tan.medium.clone())?;
            Some(SentTan { number: body.push(part.as_ref())?, version: tan.version, process: TanProcess::Four })
        }
        None => None,
    };
    let request =
        sealed(&dialog.context, &dialog.id, dialog.next_message, credentials, dialog.method, None, env, &body)?;
    let mut sent = sent_in(dialog, Step::Execute, hktan, message.authorised);
    sent.parts = parts;
    sent.order = message.order;
    sent.order_tan = message.tan;
    match (&vop, untanned) {
        (Some(_), _) => sent.kept = kept,
        (None, true) => sent.untanned = kept,
        (None, false) => {}
    }
    sent.vop = vop;
    sent.signature_tail = Some(body.next);
    sent.mechanism = credentials.method();
    Ok(Built { request, sent })
}
