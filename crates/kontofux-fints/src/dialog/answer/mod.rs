//! Reading the bank's answer to a request: syntax and frame, envelope,
//! return codes, the checks that bind it to the request, and what it
//! teaches the access state (Formals B.5.2, B.7, C.3.2, C.8.2).

mod refusal;

pub(crate) use self::refusal::{asked, credentials_refused, new_login_data};
use self::refusal::{dialog_aborted, refusal, refused, unproven_order};
use super::build::{Sent, Step};
use crate::compat::{Deviation, DeviationKind, Deviations, Location};
use crate::error::{Error, ProtocolError};
use crate::feedback::{BankMessage, Diagnostic, FeedbackSet, Incomplete, Reply, ReturnCode, Scope};
use crate::security::{ClearText, Credentials, Mechanism, Opened, SecurityError, SecurityMethod, open_unkeyed, select};
use crate::state::{AccessState, BankParameters, Changes, Learned, UserParameters, is_bpd_segment, is_upd_segment};
use crate::types::{SystemId, TanMethodId, Touchdown};
use crate::v3::message::{self, Frame, Incoming, MessageError};
use crate::v3::segment::admin::HikimV2;
use crate::v3::segment::security::{HnshaV2, HnshkV4};
use crate::v3::segment::{DecodeCx, HibpaV3, HirmgV2, HirmsV2, HisynV4, HiupaV4, Segment, SegmentError, codec};
use crate::v3::wire::{SegmentBuf, WireError};

/// A bank answer that was read and belongs to the request.
#[derive(Debug)]
pub(crate) struct Answer<'m> {
    pub(crate) incoming: Incoming<'m>,
    pub(crate) feedback: FeedbackSet,
    pub(crate) deviations: Deviations,
    /// What the operation found incomplete while reading its result.
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) changes: Changes,
    /// The answer came in the envelope its mechanism opened (decrypted and
    /// verified where the mechanism does), not in clear text.
    pub(crate) enveloped: bool,
    /// The bank's messages to the user (`HIKIM`).
    pub(crate) bank_messages: Vec<BankMessage>,
}

/// The error for an answer to `sent` that cannot be read: for a PIN-signed
/// initialisation [`ProtocolError::UnreadInitialisation`], whose codes (a
/// refused PIN among them) were never seen; otherwise as
/// [`unreadable`].
fn unread(sent: &Sent, error: MessageError) -> Error {
    match sent.step == Step::Init && !sent.anonymous {
        true => Error::Protocol(ProtocolError::UnreadInitialisation(error)),
        false => unreadable(error),
    }
}

/// The error for an answer that cannot be read: a hit limit as such,
/// anything else as [`ProtocolError::Unreadable`]. For a request that
/// carried an order the engine settles it as in doubt (`settle::Stake`).
pub(crate) fn unreadable(error: MessageError) -> Error {
    match error {
        MessageError::Wire(WireError::Limit(limit))
        | MessageError::Segment(SegmentError::Wire(WireError::Limit(limit))) => Error::Limit(limit),
        other => Error::Protocol(ProtocolError::Unreadable(other)),
    }
}

/// What reading an answer in an open dialog gives.
pub(crate) enum Read<'r> {
    /// The answer belongs to the request and the bank processed the
    /// message.
    Answer(Answer<'r>),
    /// The bank refused the message as a whole without ending the dialog
    /// (no 9800): the dialog is still open at the bank and is to be ended
    /// [Formals C.4: "Jeder Dialog ist durch eine Dialogendenachricht zu
    /// beenden"].
    Refused(Error),
}

/// A bank answer as it arrived: its frame and, for one with an envelope,
/// the envelope's content as the security mechanism opened it. Kept by the
/// caller while the [`Answer`] read from it is in use.
pub(crate) struct Received<'m> {
    frame: Frame<'m>,
    opened: Option<Opened<'m>>,
    deviations: Deviations,
    /// For a message without envelope: how far the mechanism trusts it.
    clear: Option<ClearText>,
}

/// Takes the answer to `sent` out of its frame and opens its envelope with
/// the mechanism that `credentials` select, or for an anonymous dialog
/// (`None`) with none (docs/ARCHITECTURE.md §6). A message without envelope
/// is handed to the mechanism to judge its signature: PIN/TAN reads it as it
/// is (a bank answers a message it could not process in clear text,
/// Formals B.7.6), a key mechanism checks the bank's signature (Formals
/// C.1.3).
///
/// Fails with [`ProtocolError::Unreadable`] when the answer is no message and with
/// [`Error::Security`] when its envelope does not fit the dialog or does
/// not open.
pub(crate) fn receive<'m>(
    response: &'m [u8],
    sent: &Sent,
    credentials: Option<&Credentials>,
) -> Result<Received<'m>, Error> {
    if let Some(credentials) = credentials {
        super::procedure::check_owner(&sent.context.owner, credentials)?;
    }
    let conformance = sent.context.profile.conformance();
    let mut deviations = Deviations::within(&sent.context.limits);
    let frame = message::read_with(response, &sent.context.limits, conformance, &mut deviations)
        .map_err(|error| unread(sent, error))?;
    let mechanism = credentials.map(|credentials| select(credentials, sent.method).within(&sent.context.limits));
    let (opened, clear) = match (frame.is_encrypted(), mechanism) {
        (false, None) => (None, Some(ClearText::Plain)),
        (false, Some(mechanism)) => (None, Some(mechanism.open_clear(&frame)?)),
        (true, Some(mut mechanism)) => (Some(mechanism.open(&frame)?), None),
        (true, None) => (Some(open_unkeyed(&frame)?), None),
    };
    Ok(Received { frame, opened, deviations, clear })
}

/// How much of an answer is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// Everything: an opened envelope, PIN/TAN in clear text, or an
    /// authentic answer in clear text where the specification has one
    /// (Formals C.1.3).
    Whole,
    /// Failure codes only: a key mechanism's answer in clear text that is
    /// none of the exceptions of Formals C.1.3 ("Unverschlüsselte
    /// Nachrichten … sind vom empfangenden System abzulehnen") can end the
    /// dialog, nothing more (Formals B.7.6; HBCI B.3.2). Nothing of it is
    /// learned; `authentic` says whether the bank's signature vouches for it.
    RefusalOnly { authentic: bool },
}

impl Reading {
    fn of(clear: Option<ClearText>, sent: &Sent) -> Self {
        match clear {
            None | Some(ClearText::Plain) => Self::Whole,
            // The answers the specification has in clear text (Formals
            // C.1.3): signed where the bank signs.
            Some(ClearText::Authentic | ClearText::BankDoesNotSign) if sent.clear_answer => Self::Whole,
            Some(ClearText::Authentic) => Self::RefusalOnly { authentic: true },
            // Unsigned from a bank that does not sign proves nothing about
            // an order either: it stays in doubt.
            Some(ClearText::Unauthenticated | ClearText::BankDoesNotSign) => Self::RefusalOnly { authentic: false },
        }
    }
}

/// Reads the answer to `sent` and applies what it teaches to `state`.
///
/// Fails with the bank's codes when the bank refused the message or ended
/// the dialog ([`refused`]) or the user's credentials
/// ([`credentials_refused`]), with [`ProtocolError`] when the answer belongs
/// to another dialog or message or cannot be read.
pub(crate) fn read<'r>(received: &'r Received<'_>, sent: &Sent, state: &mut AccessState) -> Result<Answer<'r>, Error> {
    match read_in_dialog(received, sent, state)? {
        Read::Answer(answer) => Ok(answer),
        Read::Refused(error) => Err(error),
    }
}

/// As [`read`], except that a refusal of the message that leaves the
/// dialog open comes back as [`Read::Refused`]: a message-level error
/// without 9800 in the answer to a request of an open dialog, which carries
/// the request's number (Formals B.7.5.2).
pub(crate) fn read_in_dialog<'r>(
    received: &'r Received<'_>,
    sent: &Sent,
    state: &mut AccessState,
) -> Result<Read<'r>, Error> {
    let conformance = sent.context.profile.conformance();
    let mut deviations = received.deviations.clone();
    let opened = received.opened.as_ref().map(Opened::as_bytes);
    let incoming = received
        .frame
        .contents(opened, &sent.context.limits, conformance, &mut deviations)
        .map_err(|e| unread(sent, e))?;
    let feedback = incoming
        .feedback(&mut DecodeCx::new(conformance, &mut deviations).within(&sent.context.limits))
        .map_err(|error| unread(sent, MessageError::Segment(error)))?;
    let enveloped = received.opened.is_some();
    let diagnostics = Vec::new();
    let changes = Changes::default();
    let bank_messages = Vec::new();
    let mut answer = Answer { incoming, feedback, deviations, diagnostics, changes, enveloped, bank_messages };
    let reading = Reading::of(received.clear, sent);
    let credentials = credentials_refused(&answer.feedback, sent);
    let is_refusal = credentials.is_some() || refused(&answer.feedback, sent.step);
    if let Reading::RefusalOnly { authentic } = reading {
        if !is_refusal || !codes_only(&answer.incoming) {
            return Err(Error::Security(SecurityError::InvalidEnvelope));
        }
        if !authentic && sent.order {
            return Err(unproven_order(answer, sent));
        }
        return Err(credentials.unwrap_or_else(|| refusal(answer, sent)));
    }
    if is_refusal {
        // The parameter data and methods of a refused initialisation are
        // valid all the same, if the refusal answers this request.
        if sent.step == Step::Init && number(&answer.incoming) == sent.number {
            answer.changes = learn(&mut answer, sent, state)?;
        } else if !sent.anonymous && answer.feedback.contains(ReturnCode::PAYEE_CHECK_REQUIRED) {
            // 9076 also refuses the message as a whole [Codes B.4 "Bezug:
            // Nachricht"]; the parameter data are out of date all the same,
            // or the resynchronisation its remedy asks for would loop.
            let learned = Learned { parameters_outdated: true, ..Learned::default() };
            answer.changes = state.learn(&sent.context.owner, learned);
        }
        // A refused PIN ends everything: nothing more is sent with it.
        if let Some(error) = credentials {
            return Err(error);
        }
        let open = matches!(sent.step, Step::Execute | Step::Answer)
            && !dialog_aborted(&answer.feedback)
            && check_header(&answer.incoming, sent).is_ok();
        let error = refusal(answer, sent);
        return if open { Ok(Read::Refused(error)) } else { Err(error) };
    }
    check_header(&answer.incoming, sent)?;
    answer.changes = learn(&mut answer, sent, state)?;
    Ok(Read::Answer(answer))
}

/// Whether an answer holds nothing but return codes and the bank's
/// signature (Formals B.7.6; HBCI B.3.2: "lediglich den Grund des
/// Dialogendes").
fn codes_only(incoming: &Incoming<'_>) -> bool {
    let allowed = [HirmgV2::ID, HirmsV2::ID, HnshkV4::ID, HnshaV2::ID];
    incoming.segments().all(|segment| allowed.contains(&segment.head().id))
}

fn number(incoming: &Incoming<'_>) -> u16 {
    u16::try_from(incoming.header().number.get()).unwrap_or(u16::MAX)
}

/// The answer belongs to the request: the same dialog (any for an
/// initialisation, whose answer assigns it) and the same message number,
/// also in its "Bezugsnachricht" (Formals B.5.2).
fn check_header(incoming: &Incoming<'_>, sent: &Sent) -> Result<(), Error> {
    let header = incoming.header();
    let other_dialog = |id: &crate::types::DialogId| sent.dialog.as_ref().is_some_and(|dialog| dialog != id);
    if other_dialog(&header.dialog_id)
        || header.reference.as_ref().is_some_and(|reference| other_dialog(&reference.dialog_id))
    {
        return Err(Error::Protocol(ProtocolError::DialogMismatch));
    }
    let found = number(incoming);
    let reference =
        header.reference.as_ref().map(|reference| u16::try_from(reference.number.get()).unwrap_or(u16::MAX));
    match reference {
        _ if found != sent.number => {
            Err(Error::Protocol(ProtocolError::MessageNumber { expected: sent.number, found }))
        }
        Some(found) if found != sent.number => {
            Err(Error::Protocol(ProtocolError::MessageNumber { expected: sent.number, found }))
        }
        _ => Ok(()),
    }
}

/// Collects what the answer says about the access and applies it. An
/// anonymous dialog learns the bank parameter data only.
fn learn(answer: &mut Answer<'_>, sent: &Sent, state: &mut AccessState) -> Result<Changes, Error> {
    let conformance = sent.context.profile.conformance();
    let segments: Vec<SegmentBuf> = answer.incoming.segments().map(|segment| segment.to_owned_segment()).collect();
    let allowed = allowed_methods(&answer.feedback);
    let mut cx = DecodeCx::new(conformance, &mut answer.deviations).within(&sent.context.limits);
    let failed = |error: SegmentError| unreadable(MessageError::Segment(error));
    answer.bank_messages = bank_messages(&segments, &mut cx);
    let mut learned = Learned { received_on: sent.received_on, anonymous: sent.anonymous, ..Learned::default() };
    if segments.iter().any(|segment| segment.head().id == HibpaV3::ID) {
        let bpd = segments.iter().filter(|segment| is_bpd_segment(segment.head().id)).cloned().collect();
        learned.bank = Some(BankParameters::from_segments(bpd, &mut cx).map_err(failed)?);
    }
    if !sent.anonymous {
        if segments.iter().any(|segment| segment.head().id == HiupaV4::ID) {
            let upd = segments.iter().filter(|segment| is_upd_segment(segment.head().id)).cloned().collect();
            learned.user = Some(UserParameters::from_segments(upd, &mut cx).map_err(failed)?);
        }
        learned.system_id = system_id(&segments, &mut cx).map_err(failed)?;
        // The two-step methods of 3920 belong to PIN/TAN (PINTAN B.8.2).
        learned.allowed = allowed.filter(|_| sent.mechanism == SecurityMethod::Pin);
        // [Codes B.4] 9391 "Neue Kundensystem-ID holen" answers an
        // initialisation: the system id is void, synchronise again (Finanz
        // Informatik demands it of every product since 2024-10-07).
        learned.system_id_refused =
            sent.step == Step::Init && answer.feedback.contains(ReturnCode::NEW_SYSTEM_ID_REQUIRED);
        // 9955 on the initialisation: Sparkassen refuse a TAN medium name
        // they do not know so (haben PR #1583, hbci4java #92); the user
        // chooses again.
        learned.medium_refused = sent.step == Step::Init && answer.feedback.contains(ReturnCode::TAN_METHOD_REFUSED);
        // 9076 "Namensabgleich erforderlich": parameter data from before
        // the bank offered the payee check (phpFinTS #477, #510).
        learned.parameters_outdated = answer.feedback.contains(ReturnCode::PAYEE_CHECK_REQUIRED);
    }
    Ok(state.learn(&sent.context.owner, learned))
}

/// The bank's messages of `HIKIM` (Formals C.3.2.5). One that cannot be
/// read is reported like every undecodable segment and left out.
fn bank_messages(segments: &[SegmentBuf], cx: &mut DecodeCx<'_>) -> Vec<BankMessage> {
    let hikim = segments.iter().filter(|segment| segment.head().id == HikimV2::ID);
    hikim
        .filter_map(|segment| match codec::from_bytes::<HikimV2>(segment.as_bytes(), cx) {
            Ok(decoded) => {
                let hikim = decoded.segment;
                Some(BankMessage::new(hikim.subject.as_str().to_owned(), hikim.text.as_str().to_owned()))
            }
            Err(_) => {
                let head = segment.head();
                let location = Location { segment: Some(head.id), number: Some(head.number), element: None };
                // Strict mode refuses the answer elsewhere; the message is
                // only for display.
                let _ = cx.deviation(Deviation::new(DeviationKind::UndecodableSegment, location));
                None
            }
        })
        .collect()
}

/// The system id of `HISYN` (Formals C.8.2.2).
fn system_id(segments: &[SegmentBuf], cx: &mut DecodeCx<'_>) -> Result<Option<SystemId>, SegmentError> {
    let hisyn =
        segments.iter().find(|segment| segment.head().id == HisynV4::ID && segment.head().version == HisynV4::VERSION);
    match hisyn {
        Some(segment) => Ok(codec::from_bytes::<HisynV4>(segment.as_bytes(), cx)?.segment.system_id),
        None => Ok(None),
    }
}

/// The security functions of return code 3920 (PINTAN B.8.2: "Zugelassene
/// Ein- und Zwei-Schritt-Verfahren"), the one-step function 999 included:
/// a 3920 that lists it alone says the user has no two-step method.
fn allowed_methods(feedback: &FeedbackSet) -> Option<Vec<TanMethodId>> {
    let listed = feedback.find(ReturnCode::TAN_METHODS)?;
    let methods = listed
        .parameters()
        .iter()
        .filter_map(|parameter| parameter.parse::<u16>().ok())
        .filter_map(|code| TanMethodId::new(code).ok())
        .collect();
    Some(methods)
}

impl Answer<'_> {
    /// The reply of an exchange: every return code and accepted deviation,
    /// the quirks in effect, what the operation found incomplete and the
    /// touchdown point of code 3040 for one of `segments` (Formals B.6.3).
    /// A 3040 without a point the library can send back makes the reply
    /// [`Incomplete::CutWithoutContinuation`] instead of ending the pages as
    /// if all had come; so does one the operation cannot continue
    /// ([`AnswerCx::cannot_continue`](super::plan::AnswerCx::cannot_continue)).
    pub(crate) fn reply<T>(&self, value: T, sent: &Sent, segments: &[u16]) -> Reply<T> {
        let mut reply = Reply::new(value).with_feedback(self.feedback.clone());
        reply.deviations = self.deviations.as_slice().to_vec();
        reply.quirks = sent.context.profile.quirks().to_vec();
        reply.diagnostics = self.diagnostics.clone();
        reply.bank_messages = self.bank_messages.clone();
        let cut = Diagnostic::Incomplete(Incomplete::CutWithoutContinuation);
        match continuation(&self.feedback, segments) {
            Continuation::None => {}
            _ if reply.diagnostics.contains(&cut) => {}
            Continuation::At(touchdown) => reply.touchdown = Some(touchdown),
            Continuation::Unusable => reply.diagnostics.push(cut),
        }
        reply
    }
}

/// What code 3040 says about the rest of an answer (Formals B.6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Continuation {
    /// No 3040: the answer is all there is.
    None,
    /// More follows from this point.
    At(Touchdown),
    /// More follows, but the bank gave no point to continue from.
    Unusable,
}

/// The continuation of code 3040 for one of `segments` or, the request
/// being one business transaction, for the whole message. Its first
/// parameter is the point, kept as the bank sent it (an over-long one was
/// reported when the return code was read).
pub(crate) fn continuation(feedback: &FeedbackSet, segments: &[u16]) -> Continuation {
    let ours = |scope: Scope| match scope {
        Scope::Segment { number } => segments.contains(&number),
        Scope::Message => true,
    };
    let mut cut = feedback.iter().filter(|item| item.code() == ReturnCode::TOUCHDOWN && ours(item.scope())).peekable();
    if cut.peek().is_none() {
        return Continuation::None;
    }
    let point = cut.find_map(|item| item.parameters().first().filter(|point| !point.is_empty()).cloned());
    point.map_or(Continuation::Unusable, |point| Continuation::At(Touchdown::from_wire(point)))
}
