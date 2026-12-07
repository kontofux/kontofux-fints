//! The challenge the bank demands in an answer to a request with `HKTAN`:
//! a TAN or an approval on another device (PINTAN B.4.2), built from
//! `HITAN` once the decision table ([`super::decision`]) found the demand.

use super::answer::{self, Answer};
use super::build::{Sent, SentTan, Step};
use super::continuation::{Continuation, Next};
use super::decision::{Demanded, Hitan as HitanSeen};
use super::settle::Order;
use super::{Authenticated, Dialog, Operation};
use crate::error::{Error, ProtocolError};
use crate::feedback::ReturnCode;
use crate::sca::{Challenge, DecoupledPrompt, TanPrompt};
use crate::state::{AccessState, MethodParameters};
use crate::types::Timestamp;
use crate::v3::message::MessageError;
use crate::v3::segment::element::An;
use crate::v3::segment::pintan::{Hitan, HitanV6, HitanV7};
use crate::v3::segment::{DecodeCx, Family, Segment};

/// A demand on the user in an answer, with what is needed to go on.
pub(super) struct Demand {
    continuation: Continuation,
    kind: DemandKind,
}

enum DemandKind {
    Tan(TanPrompt),
    Decoupled(DecoupledPrompt),
}

impl Demand {
    /// The challenge of the demand. The payee check of this answer, if any,
    /// is shown with it [VOP E.8.1 (3)]; an order that waived the check is
    /// confirmed with the answer to it.
    pub(super) fn challenge<O: Operation>(mut self, dialog: Dialog<Authenticated>, order: Order) -> Challenge<O> {
        self.continuation.confirm = order.confirm.clone();
        let fresh = order.fresh.clone();
        let payee = order.payee.clone();
        let suspended = order.suspend::<O>(dialog, Next::Answer(self.continuation), payee);
        match self.kind {
            DemandKind::Tan(mut prompt) => {
                prompt.payee = fresh;
                Challenge::tan(suspended, prompt)
            }
            DemandKind::Decoupled(mut prompt) => {
                prompt.payee = fresh;
                Challenge::decoupled(suspended, prompt)
            }
        }
    }
}

/// The challenge of a demand the decision table found
/// ([`super::decision::Demanded`]): a TAN (0030 with `HITAN`, PINTAN
/// B.4.2.1) or an approval on another device (3955; 3956 or an answer
/// without codes while it is pending, PINTAN B.4.2.2), with what is needed
/// to go on. A demand without `HITAN` is answered with the challenge it
/// continues, if there is one.
pub(super) fn demand(
    answer: &Answer<'_>,
    sent: &Sent,
    state: &AccessState,
    previous: Option<&Continuation>,
    demanded: Demanded,
) -> Result<Demand, Error> {
    let tan = sent.hktan.ok_or(Error::Protocol(ProtocolError::MissingSegment(<Hitan as Family>::ID)))?;
    let pending = demanded == Demanded::Pending && previous.is_some();
    let hitan = match challenge_data(answer, sent, tan)? {
        Some(hitan) => hitan,
        None if previous.is_some() => ChallengeData::default(),
        None => return Err(Error::Protocol(ProtocolError::MissingSegment(<Hitan as Family>::ID))),
    };
    let method = state.bank().and_then(|bank| bank.method(sent.method));
    let continuation = continuation(hitan.order_reference, sent, tan, method, previous, pending)?;
    let text = hitan.challenge.filter(|text| text != "nochallenge");
    let kind = if demanded == Demanded::Tan {
        DemandKind::Tan(TanPrompt {
            text: text.unwrap_or_default(),
            hhd_uc: hitan.hhd_uc,
            medium: hitan.medium,
            payee: None,
            valid_until: hitan.valid_until,
        })
    } else {
        let wait = method.map(|method| if pending { method.next_wait } else { method.first_wait }).unwrap_or_default();
        DemandKind::Decoupled(DecoupledPrompt {
            text: text.or_else(|| sent.prompt_text.clone()).unwrap_or_default(),
            wait,
            polls_left: continuation.polls_left(),
            wait_for_push: answer.feedback.contains(ReturnCode::WAIT_FOR_PUSH),
            automatic_polling: method.is_some_and(|method| method.automatic_polling),
            payee: None,
            valid_until: hitan.valid_until.or(sent.prompt_valid_until),
        })
    };
    Ok(Demand { continuation, kind })
}

/// What the `HITAN` answering the request's `HKTAN` says about the order
/// reference, for the decision table.
pub(super) fn reference_of(answer: &Answer<'_>, sent: &Sent) -> Result<HitanSeen, Error> {
    let Some(tan) = sent.hktan else { return Ok(HitanSeen::Absent) };
    Ok(match challenge_data(answer, sent, tan)? {
        None => HitanSeen::Absent,
        Some(hitan) if hitan.order_reference.as_deref().is_some_and(|reference| reference != "noref") => {
            HitanSeen::Reference
        }
        Some(_) => HitanSeen::Filler,
    })
}

/// How the challenge goes on: the bank's order reference ("noref" or none
/// in the answer to a status request keeps the one of the challenge,
/// PINTAN B.4.2.2), and the polls of a decoupled approval so far.
fn continuation(
    order_reference: Option<String>,
    sent: &Sent,
    tan: SentTan,
    method: Option<&MethodParameters>,
    previous: Option<&Continuation>,
    pending: bool,
) -> Result<Continuation, Error> {
    let order_reference = order_reference
        .filter(|reference| reference != "noref")
        .or_else(|| previous.map(|continuation| continuation.order_reference.clone()))
        .ok_or(Error::Protocol(ProtocolError::MissingSegment(<Hitan as Family>::ID)))?;
    Ok(Continuation {
        order_reference,
        authorised: sent.authorised,
        hktan_version: tan.version,
        initialisation: sent.step == Step::Init || previous.is_some_and(|previous| previous.initialisation),
        polls: match previous {
            Some(previous) if pending => previous.polls.saturating_add(1),
            Some(previous) => previous.polls,
            None => 0,
        },
        max_polls: method.and_then(|method| method.max_polls),
        confirm: previous.and_then(|previous| previous.confirm.clone()),
    })
}

/// What `HITAN` says, in either version.
#[derive(Default)]
struct ChallengeData {
    order_reference: Option<String>,
    challenge: Option<String>,
    hhd_uc: Option<Vec<u8>>,
    medium: Option<String>,
    valid_until: Option<Timestamp>,
}

/// The `HITAN` that answers the request's `HKTAN` (PINTAN B.5.1 b, B.5.2 b),
/// if the answer has one. A missing "Bezugssegment" is tolerated.
fn challenge_data(answer: &Answer<'_>, sent: &Sent, tan: SentTan) -> Result<Option<ChallengeData>, Error> {
    let mut deviations = crate::compat::Deviations::within(&sent.context.limits);
    let mut cx = DecodeCx::new(sent.context.profile.conformance(), &mut deviations);
    let failed = |error| answer::unreadable(MessageError::Segment(error));
    for segment in answer.incoming.segments() {
        let head = segment.head();
        if head.id != <Hitan as Family>::ID || head.reference.is_some_and(|reference| reference != tan.number) {
            continue;
        }
        return match head.version {
            7 => HitanV7::decode(&segment, &mut cx).map(ChallengeData::from).map(Some).map_err(failed),
            6 => HitanV6::decode(&segment, &mut cx).map(ChallengeData::from).map(Some).map_err(failed),
            _ => continue,
        };
    }
    Ok(None)
}

/// The two `HITAN` versions carry the same fields (PINTAN B.5.1 b, B.5.2 b).
macro_rules! challenge_data_from {
    ($($hitan:ty),*) => {
        $(
            impl From<$hitan> for ChallengeData {
                fn from(hitan: $hitan) -> Self {
                    Self {
                        order_reference: hitan.order_reference.map(|reference| reference.as_str().to_owned()),
                        challenge: text(hitan.challenge),
                        hhd_uc: hitan.challenge_hhd_uc.map(|bytes| bytes.into_bytes()),
                        medium: hitan.medium.map(|medium| medium.as_str().to_owned()),
                        valid_until: hitan.valid_until.map(|until| Timestamp::new(until.date, until.time)),
                    }
                }
            }
        )*
    };
}

challenge_data_from!(HitanV6, HitanV7);

/// An optional text element as a string.
fn text<const N: usize>(value: Option<An<N>>) -> Option<String> {
    value.map(|value| value.as_str().to_owned())
}
