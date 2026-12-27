//! Building requests: the dialog's own segments (Formals C.3.1, C.4.1,
//! C.8.1), `HKTAN` (PINTAN B.4.3, B.5.1), numbering, and the frame or the
//! security envelope around them.
//!
//! Segment order, as the golden exchanges fix it: an initialisation is
//! `HKIDN`, `HKVVB`, `HKTAN` (two-step dialogs), then the operation's
//! segments (`HKSYN`, `HKTAB`; PINTAN B.4.3.1.3); an order in an open dialog
//! is `HKVPP`, `HKVOO` or `HKVPA` where the Verification of Payee needs one
//! [VOP E.8.1 (1)], its segments, then `HKTAN` (PINTAN B.4.2.1.1).

mod keys;
mod order;

pub(crate) use self::keys::{bank_key_request, key_change, key_lock, key_submission};
pub(crate) use self::order::{again, execute, resubmit};

use super::continuation::Continuation;
use super::handle::DialogContext;
use super::plan::{Part, Plan};
use super::resubmission::OrderTan;
use super::segments::{
    ANONYMOUS_CUSTOMER, HKIDN, SCA_BASELINE, hkidn, hktan, hktan_answer, hktan_version, hkvvb, invalid, medium,
    new_dialog,
};
use super::vop::{SentVop, VopRequest};
use super::{Anonymous, Authenticated, Dialog};
use crate::env::Env;
use crate::error::Error;
use crate::sca::PayeeCheck;
use crate::security::{Body as SecuredBody, Credentials, Mechanism, SealMeta, Sealing, SecurityMethod, select};
use crate::setup::Setup;
use crate::state::AccessState;
use crate::types::{CustomerId, DialogId, OrderRef, Protocol, SegmentId, Tan, TanMethodId};
use crate::v3::message::{MessageBuilder, MessageHeader};
use crate::v3::segment::HkendV1;
use crate::v3::segment::admin::SystemStatus;
use crate::v3::segment::pintan::TanProcess;
use crate::v3::segment::{Hktan, Segment};
use crate::v3::wire::{SegmentBuf, Writer};

/// The "HBCI-Version" of FinTS 3.0 in the message head.
const FINTS_300: u16 = 300;

/// What a request was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The first message of a dialog.
    Init,
    /// An operation in an open dialog.
    Execute,
    /// The answer to a challenge: `HKTAN` process 2 or S.
    Answer,
    /// The dialog end.
    End,
}

/// The `HKTAN` a request carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SentTan {
    pub(crate) number: u16,
    pub(crate) version: u16,
    pub(crate) process: TanProcess,
}

/// What the engine needs to read the answer to a request.
#[derive(Debug)]
pub struct Sent {
    pub(crate) context: Box<DialogContext>,
    pub(crate) protocol: Protocol,
    pub(crate) method: TanMethodId,
    /// `None` for the first message of a dialog.
    pub(crate) dialog: Option<DialogId>,
    pub(crate) number: u16,
    pub(crate) step: Step,
    /// The numbers of the operation's own segments.
    pub(crate) parts: Vec<u16>,
    pub(crate) hktan: Option<SentTan>,
    pub(crate) authorised: SegmentId,
    pub(crate) order: bool,
    /// The request must not need the user
    /// ([`super::plan::Plan::unattended`]).
    pub(crate) unattended: bool,
    /// The request belongs to an anonymous dialog (Formals C.5).
    pub(crate) anonymous: bool,
    /// The application's reference of the order, for the challenge that may
    /// suspend it.
    pub(crate) reference: Option<OrderRef>,
    /// The bank's id of the order the request acts on
    /// ([`super::plan::Plan::acting_on`]).
    pub(crate) acts_on: Option<String>,
    /// The instructions of the decoupled challenge a status request
    /// answers, shown again when the bank's answer brings none.
    pub(crate) prompt_text: Option<String>,
    /// The validity of that decoupled challenge, kept as its text.
    pub(crate) prompt_valid_until: Option<crate::types::Timestamp>,
    /// The `HKVPP`, `HKVOO` or `HKVPA` of the request.
    pub(crate) vop: Option<SentVop>,
    /// The order's segments as first sent, kept while a Verification of
    /// Payee may ask for them again.
    pub(crate) kept: Vec<SegmentBuf>,
    /// The order's `HKTAN`, for sending the order again.
    pub(crate) order_tan: Option<OrderTan>,
    /// The Verification of Payee result that belongs to the order.
    pub(crate) payee: Option<PayeeCheck>,
    /// The number of the signature tail (`HNSHA`) of a signed message; the
    /// signature head is segment 2 (PINTAN B.9).
    pub(crate) signature_tail: Option<u16>,
    /// The security method of the credentials the request was sealed with.
    pub(crate) mechanism: SecurityMethod,
    /// The bank may answer in clear text, signed: the lock of the user's
    /// keys and the end of its dialog (HBCI B.6.2.4; Formals C.1.3).
    pub(crate) clear_answer: bool,
    /// The day the answer arrived, set when it is received: when parameter
    /// data in it were received.
    pub(crate) received_on: Option<crate::types::Date>,
    /// The operation's segments of a request sent without `HKTAN` in a
    /// two-step dialog: when the bank demands strong authentication against
    /// its `HIPINS` (9075), what is learned, and for a request
    /// that is no order what is sent once more with `HKTAN`.
    pub(crate) untanned: Vec<SegmentBuf>,
}

/// A request and what is needed to read its answer.
pub(crate) struct Built {
    pub(crate) request: Vec<u8>,
    pub(crate) sent: Sent,
}

/// The initialisation of an anonymous dialog: `HKIDN` with the anonymous
/// customer and system id `0`, `HKVVB`, `HKTAN` process 4 (Formals C.5.1,
/// PINTAN B.4.3.1).
///
/// A bank whose known parameter data offer no `HKTAN` from version 6 on (no
/// strong customer authentication over FinTS) gets no `HKTAN`.
pub(crate) fn anonymous_init(setup: &Setup, state: &AccessState, env: &Env<'_>) -> Result<Built, Error> {
    let context = Box::new(DialogContext::new(setup, state, None));
    let mut body = Body::new(2);
    let customer = CustomerId::new(ANONYMOUS_CUSTOMER).map_err(|_| invalid("customer"))?;
    body.push(&hkidn(setup.bank(), customer, None, SystemStatus::NotRequired)?)?;
    body.push(&hkvvb(setup, state, env.now.date(), false)?)?;
    let hktan = match state.bank().is_none_or(|bank| bank.offers_two_step()) {
        true => {
            let best = state.bank().and_then(|bank| bank.catalog().best::<Hktan>(&context.profile));
            let version = best.unwrap_or(SCA_BASELINE);
            let number = body.push(hktan(version, TanProcess::Four, Some(HKIDN), None, None)?.as_ref())?;
            Some(SentTan { number, version, process: TanProcess::Four })
        }
        false => None,
    };
    let request = plain(new_dialog()?, 1, &body)?;
    let mut sent = sent(context, Step::Init, TanMethodId::ONE_STEP, hktan, HKIDN);
    sent.anonymous = true;
    Ok(Built { request, sent })
}

/// The end of an anonymous dialog (Formals C.4.1, C.5.3): unsigned.
pub(crate) fn anonymous_end(dialog: &Dialog<Anonymous>) -> Result<Built, Error> {
    let mut body = Body::new(2);
    body.push(&HkendV1 { dialog_id: dialog.id.clone() })?;
    let request = plain(dialog.id.clone(), dialog.next_message, &body)?;
    let mut sent = sent_in(dialog, Step::End, None, HkendV1::ID);
    sent.anonymous = true;
    Ok(Built { request, sent })
}

/// What an authenticated initialisation is for.
pub(crate) struct Opening<'a> {
    pub(crate) setup: &'a Setup,
    pub(crate) method: TanMethodId,
    /// The context of the new dialog. Its system id is `None` while
    /// synchronising: `HKIDN` and the envelope name `0`.
    pub(crate) context: Box<DialogContext>,
    /// The dialog may run before a TAN medium is chosen: the TAN media
    /// dialog (PINTAN B.4.3.1.3) and the synchronisation, which finds out
    /// the methods the media belong to. A medium the method requires is then
    /// sent as a filler.
    pub(crate) medium_filler: bool,
    /// How a key mechanism seals the initialisation: with the reserved
    /// signature id in a signature-id synchronisation (Formals C.8).
    pub(crate) sealing: Sealing,
}

/// The signed initialisation of an authenticated dialog (Formals C.3.1,
/// C.8.1; PINTAN B.4.3.3).
pub(crate) fn signed_init(
    opening: &Opening<'_>,
    plan: &Plan,
    state: &AccessState,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    let setup = opening.setup;
    let context = opening.context.clone();
    let mut body = Body::sealed(opening.sealing);
    let customer = setup.access().customer().clone();
    body.push(&hkidn(setup.bank(), customer, context.system_id.clone(), SystemStatus::Required)?)?;
    body.push(&hkvvb(setup, state, env.now.date(), true)?)?;
    if let Some(medium) = credentials.rah_medium() {
        for request in keys::current_bank_keys(medium, setup.bank())? {
            body.push(&request)?;
        }
    }
    let hktan = match opening.method.is_two_step() && credentials.method() == SecurityMethod::Pin {
        true => {
            let version = hktan_version(state, opening.method, &context);
            let medium = medium(state, opening.method, opening.medium_filler)?;
            let part = hktan(version, TanProcess::Four, Some(plan.authorised), None, medium)?;
            Some(SentTan { number: body.push(part.as_ref())?, version, process: TanProcess::Four })
        }
        false => None,
    };
    let parts = body.push_all(&plan.parts)?;
    let dialog = new_dialog()?;
    let request = sealed(&context, &dialog, 1, credentials, opening.method, None, env, &body)?;
    let mut sent = sent(context, Step::Init, opening.method, hktan, plan.authorised);
    sent.parts = parts;
    sent.order = plan.order;
    sent.signature_tail = Some(body.next);
    sent.mechanism = credentials.method();
    Ok(Built { request, sent })
}

/// How the user reacted to a challenge, as far as the request is concerned.
pub(crate) enum Reaction<'a> {
    /// `HKTAN` process 2 with the TAN in the signature tail (PINTAN
    /// B.4.2.1.1 Schritt 2a, B.9.7).
    Tan(&'a Tan),
    /// `HKTAN` process S, the status request of a decoupled approval
    /// (PINTAN B.4.2.2).
    Poll,
}

/// The answer to a challenge: `HKTAN` with the bank's order reference and
/// "Weitere TAN folgt" `N`.
pub(crate) fn answer(
    dialog: &Dialog<Authenticated>,
    continuation: &Continuation,
    reaction: &Reaction<'_>,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    let (process, tan) = match reaction {
        Reaction::Tan(tan) => (TanProcess::Two, Some(*tan)),
        Reaction::Poll => (TanProcess::Status, None),
    };
    super::procedure::check_dialog(dialog, credentials)?;
    let version = continuation.hktan_version;
    let mut body = Body::sealed(Sealing::Signed);
    let vop = match &continuation.confirm {
        Some(vop_id) => {
            let request = VopRequest::Confirm { vop_id: vop_id.clone() };
            Some(SentVop { number: body.push(request.segment()?.as_ref())?, request })
        }
        None => None,
    };
    let reference = Some(continuation.order_reference.as_str());
    let part = hktan_answer(version, process, reference)?;
    let number = body.push(part.as_ref())?;
    let request =
        sealed(&dialog.context, &dialog.id, dialog.next_message, credentials, dialog.method, tan, env, &body)?;
    let hktan = Some(SentTan { number, version, process });
    let mut sent = sent_in(dialog, Step::Answer, hktan, continuation.authorised);
    sent.vop = vop;
    sent.signature_tail = Some(body.next);
    sent.mechanism = credentials.method();
    Ok(Built { request, sent })
}

/// The end of an authenticated dialog (Formals C.4.2): signed, except
/// where key management says otherwise ([`Dialog::end_sealing`]).
pub(crate) fn signed_end(
    dialog: &Dialog<Authenticated>,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    super::procedure::check_dialog(dialog, credentials)?;
    let mut body = Body::sealed(dialog.end_sealing);
    body.push(&HkendV1 { dialog_id: dialog.id.clone() })?;
    let request =
        sealed(&dialog.context, &dialog.id, dialog.next_message, credentials, dialog.method, None, env, &body)?;
    let mut sent = sent_in(dialog, Step::End, None, HkendV1::ID);
    sent.signature_tail = dialog.end_sealing.signs().then_some(body.next);
    sent.mechanism = credentials.method();
    sent.clear_answer = dialog.clear_answers;
    Ok(Built { request, sent })
}

/// The record of the first message of a dialog.
fn sent(
    context: Box<DialogContext>,
    step: Step,
    method: TanMethodId,
    hktan: Option<SentTan>,
    authorised: SegmentId,
) -> Sent {
    Sent {
        context,
        protocol: Protocol::FinTs300,
        method,
        dialog: None,
        number: 1,
        step,
        parts: Vec::new(),
        hktan,
        authorised,
        order: false,
        unattended: false,
        anonymous: false,
        reference: None,
        acts_on: None,
        prompt_text: None,
        prompt_valid_until: None,
        vop: None,
        kept: Vec::new(),
        order_tan: None,
        payee: None,
        signature_tail: None,
        mechanism: SecurityMethod::Pin,
        clear_answer: false,
        received_on: None,
        untanned: Vec::new(),
    }
}

/// The record of a message in `dialog`.
fn sent_in<P: super::Phase>(dialog: &Dialog<P>, step: Step, hktan: Option<SentTan>, authorised: SegmentId) -> Sent {
    let mut sent = sent(dialog.context.clone(), step, dialog.method, hktan, authorised);
    sent.dialog = Some(dialog.id.clone());
    sent.number = dialog.next_message;
    sent.protocol = dialog.protocol;
    sent
}

/// The segments of a message body, numbered as they are added, in a
/// [`Writer`] that erases what it leaves behind.
struct Body {
    writer: Writer,
    /// The number the next segment gets: after the last one of a signed
    /// message, the signature tail's.
    next: u16,
    count: u16,
    /// How the body is sealed, which decides where its numbering starts.
    sealing: Sealing,
}

impl Body {
    /// The body of a message without envelope, numbered from `first`.
    fn new(first: u16) -> Self {
        Self { writer: Writer::new(), next: first, count: 0, sealing: Sealing::Signed }
    }

    /// The body of a message in an envelope sealed as `sealing` says: from 3
    /// after a signature head, from 2 without one.
    fn sealed(sealing: Sealing) -> Self {
        Self { writer: Writer::new(), next: sealing.first_body_segment(), count: 0, sealing }
    }

    /// Adds a segment and returns its number.
    fn push(&mut self, part: &dyn Part) -> Result<u16, Error> {
        let number = self.next;
        part.write(&mut self.writer, number)?;
        self.next = number.checked_add(1).ok_or_else(|| invalid("segment number"))?;
        self.count = self.count.checked_add(1).ok_or_else(|| invalid("segment count"))?;
        Ok(number)
    }

    /// Adds a segment and returns its number and a copy of its bytes, to be
    /// kept for a resubmission. The segment may carry a secret (the new PIN
    /// of `HKPAE`, a TAN of `HKTAU`/`HKTSY`, an activation code): the copy
    /// has exact capacity and goes into a [`SegmentBuf`], which erases it
    /// when dropped.
    fn push_kept(&mut self, part: &dyn Part) -> Result<(u16, Vec<u8>), Error> {
        let start = self.writer.len();
        let number = self.push(part)?;
        let bytes = self.writer.as_bytes().get(start..).ok_or_else(|| invalid("segment"))?;
        Ok((number, bytes.to_vec()))
    }

    fn push_all(&mut self, parts: &[Box<dyn Part>]) -> Result<Vec<u16>, Error> {
        parts.iter().map(|part| self.push(part.as_ref())).collect()
    }

    fn bytes(&self) -> &[u8] {
        self.writer.as_bytes()
    }
}

/// A message without envelope (Formals B.5): anonymous dialogs.
fn plain(dialog: DialogId, number: u16, body: &Body) -> Result<Vec<u8>, Error> {
    let header = MessageHeader { protocol: FINTS_300, dialog_id: dialog, number, reference: None };
    let mut message = MessageBuilder::new(header);
    message.push_encoded(body.bytes(), body.count)?;
    Ok(message.finish()?)
}

/// A signed message in the envelope of the mechanism the credentials select
/// (PIN/TAN: PINTAN B.9).
#[allow(clippy::too_many_arguments, reason = "the parts of one envelope, each needed")]
fn sealed(
    context: &DialogContext,
    dialog: &DialogId,
    number: u16,
    credentials: &Credentials,
    method: TanMethodId,
    tan: Option<&Tan>,
    env: &mut Env<'_>,
    body: &Body,
) -> Result<Vec<u8>, Error> {
    super::procedure::check_owner(&context.owner, credentials)?;
    let meta = SealMeta {
        protocol: FINTS_300,
        dialog: dialog.clone(),
        message_number: number,
        bank: context.owner.bank().clone(),
        user: context.owner.user().clone(),
        system_id: context.system_id.clone(),
        sealing: body.sealing,
    };
    let mut mechanism = select(credentials, method).with_tan(tan);
    Ok(mechanism.seal(&SecuredBody::new(body.bytes(), body.count), &meta, env)?.into_bytes())
}
