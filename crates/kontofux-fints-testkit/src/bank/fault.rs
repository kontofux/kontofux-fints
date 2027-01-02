//! Faults the mock bank can produce, and where.

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::types::DialogId;
use kontofux_fints::v3::segment::HkendV1;
use kontofux_fints::v3::segment::pintan::TanProcess;

use super::Bank;
use super::server::reply::Code;
use super::server::request::Request;
use super::server::sca;
use super::server::{Refusal, Response, abort, frame};
use super::transaction::Transaction;

/// Something that goes wrong on the way back from the bank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Fault {
    /// The transport fails. With [`Delivery::NotSent`] the bank never sees
    /// the request; with [`Delivery::Unknown`] the bank processes it
    /// completely (an order is executed) and the answer is lost.
    ConnectionLost(Delivery),
    /// The application cancels the call while the request is in flight
    /// (`kontofux_fints::cancel`): the transport fails with
    /// [`Kind::Cancelled`]. With [`Delivery::NotSent`] the bank never sees
    /// the request; with [`Delivery::Unknown`] it processes it completely
    /// (an order is executed) and the answer is not waited for.
    Cancelled(Delivery),
    /// The answer carries another message number than the request
    /// [Formals B.5.2].
    WrongMessageNumber,
    /// The answer carries another dialog id than the dialog's
    /// [Formals B.5.2].
    WrongDialogId,
    /// The answer is cut off in the middle: its message header announces
    /// more bytes than follow [Formals B.5.2].
    Truncated,
    /// The answer is not a FinTS message at all.
    Garbage,
    /// The answer is larger than the access's `Limits::max_message_len`
    /// allows: this many bytes.
    Oversized(usize),
    /// The process dies while the request is in flight: the transport
    /// panics. With [`Delivery::NotSent`] before the bank sees the request,
    /// with [`Delivery::Unknown`] after the bank processed it completely.
    ///
    /// For the crash rows of the store's failure matrix
    /// (ARCHITECTURE §11.1): run the call under
    /// `std::panic::catch_unwind`, drop the access, and load a new one from
    /// the store as a restarted process would. The only deliberate panic of
    /// this crate; nothing else in it panics on any input.
    Crash(Delivery),
    /// The bank refuses the message as a whole with this message-level
    /// error (for example 9110 "Unbekannter Aufbau" or 9800 "Abgebrochen")
    /// before it processes anything, and ends the dialog: no order in it is
    /// executed [Formals B.7.5.2, B.7.6].
    Refused(ReturnCode),
    /// The bank processes the message completely (an order is executed),
    /// but its answer carries only the warning 3060 "Teilweise liegen
    /// Warnungen vor" for the message and no code for any segment: a status
    /// that "nicht eindeutig bestimmbar ist" [Formals B.7.5.2].
    WithoutOrderCodes,
    /// The bank processes the message completely (an order is executed),
    /// then ends the dialog and answers only 9800 "Dialog abgebrochen" for
    /// the message [Codes B.4, Formals C.1]: to the client the same answer
    /// as from a bank that no longer knew the dialog.
    AbortedAfterProcessing,
}

/// Where a [`Fault`] happens: the first message the bank receives that
/// fits. Each fault happens once, except at [`At::DialogEnd`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum At {
    /// The `n`-th message the bank receives, counted from 1 across dialogs.
    Message(u32),
    /// The first message that carries this transaction's request segment.
    Transaction(Transaction),
    /// The first message that answers a TAN challenge (`HKTAN` process
    /// step 2) [PINTAN B.4.2.1].
    Authorisation,
    /// The first status request of a decoupled approval (`HKTAN` process
    /// step S) [PINTAN B.4.2.2].
    StatusRequest,
    /// The first confirmation of a payee check (`HKVPA`) [VOP C.10.7.1.2].
    PayeeConfirmation,
    /// Every dialog end (`HKEND`) [Formals C.4]: a dialog is ended once, so
    /// the fault happens once per dialog, also to the end of a dialog the
    /// library opened for one request (synchronisation, TAN media).
    DialogEnd,
    /// The first message that carries `HKSAK`: a change of the user's keys
    /// (HBCI B.6.2.1), or their first submission (B.6.2.3).
    KeyChange,
    /// The first message that opens a dialog of the user other than a
    /// synchronisation: a login (`HKIDN` with the user's customer id and
    /// without `HKSYN`) [Formals C.3].
    Login,
}

impl At {
    /// Whether the message is the one this place names.
    pub(crate) fn fits(self, attempt: u32, request: Option<&Request<'_>>) -> bool {
        let process = || request.and_then(sca::hktan).map(|hktan| hktan.process);
        match self {
            Self::Message(n) => n == attempt,
            Self::Transaction(transaction) => {
                request.is_some_and(|request| request.find(transaction.segment()).is_some())
            }
            Self::Authorisation => process() == Some(TanProcess::Two),
            Self::StatusRequest => process() == Some(TanProcess::Status),
            Self::PayeeConfirmation => request
                .is_some_and(|request| request.find(kontofux_fints::types::SegmentId::from_static("HKVPA")).is_some()),
            Self::DialogEnd => request
                .is_some_and(|request| request.find(<HkendV1 as kontofux_fints::v3::segment::Segment>::ID).is_some()),
            Self::Login => request.is_some_and(|request| {
                let id = |id| kontofux_fints::types::SegmentId::from_static(id);
                request.opens_dialog() && request.signature.is_some() && request.find(id("HKSYN")).is_none()
            }),
            Self::KeyChange => request.is_some_and(|request| {
                request
                    .find(<kontofux_fints::v3::segment::security::HksakV3 as kontofux_fints::v3::segment::Segment>::ID)
                    .is_some()
            }),
        }
    }
}

/// The fault that happens with this message, if any; each happens once.
pub(crate) fn take(bank: &mut Bank, request: Option<&Request<'_>>) -> Option<Fault> {
    let attempt = bank.server.attempts;
    let index = bank
        .scenario
        .faults
        .iter()
        .enumerate()
        .find(|(index, (at, _))| !bank.server.fired.contains(index) && at.fits(attempt, request))
        .map(|(index, _)| index)?;
    let (at, fault) = bank.scenario.faults.get(index).copied()?;
    if at != At::DialogEnd {
        bank.server.fired.push(index);
    }
    Some(fault)
}

/// The answer of a [`Fault::Refused`]: the bank refuses the message before
/// processing it, and its dialog ends.
pub(crate) fn refuse(bank: &mut Bank, request: &Request<'_>, code: ReturnCode) -> Option<Response> {
    end_dialog(bank, request);
    let frame = frame(request, request.dialog.as_str()).ok()?;
    let refusal = Refusal { message: vec![Code::new(code.get(), "Nachricht abgelehnt.")], segments: Vec::new() };
    Some(abort(frame, refusal))
}

/// The bank ends the dialog of `request` without a dialog end of the client.
pub(crate) fn end_dialog(bank: &mut Bank, request: &Request<'_>) {
    let ended = bank.server.dialogs.remove(&request.dialog);
    sca::dialog_gone(bank, ended);
}

/// A fault before the bank sees the message.
pub(crate) fn before_delivery(fault: Option<Fault>) -> Result<Vec<u8>, transport::Error> {
    match fault {
        Some(Fault::Crash(_)) => crash(),
        Some(Fault::Cancelled(_)) => Err(transport::Error::new(Kind::Cancelled, Delivery::NotSent)),
        _ => Err(transport::Error::new(Kind::Connect, Delivery::NotSent)),
    }
}

/// The answer as the fault leaves it, after the bank processed the message.
pub(crate) fn after_delivery(fault: Option<Fault>, mut response: Response) -> Result<Vec<u8>, transport::Error> {
    let encode = |response: Response| {
        response
            .answer
            .finish(&response.frame)
            .map_err(|error| transport::Error::new(Kind::Other, Delivery::Unknown).with_source(error))
    };
    match fault {
        None
        | Some(
            Fault::ConnectionLost(Delivery::NotSent)
            | Fault::Crash(Delivery::NotSent)
            | Fault::Cancelled(Delivery::NotSent),
        ) => encode(response),
        Some(Fault::ConnectionLost(_)) => Err(transport::Error::new(Kind::Timeout, Delivery::Unknown)),
        Some(Fault::Cancelled(_)) => Err(transport::Error::new(Kind::Cancelled, Delivery::Unknown)),
        Some(Fault::Crash(_)) => crash(),
        Some(Fault::WrongMessageNumber) => {
            response.frame.number = response.frame.number.saturating_add(1);
            encode(response)
        }
        Some(Fault::WrongDialogId) => {
            if let Ok(other) = DialogId::new("OTHERDIALOG") {
                response.frame.dialog = other;
            }
            encode(response)
        }
        Some(Fault::Truncated) => {
            let mut bytes = encode(response)?;
            bytes.truncate(bytes.len() / 2);
            Ok(bytes)
        }
        Some(Fault::Garbage) => Ok(b"<html><body>503 Service Unavailable</body></html>".to_vec()),
        Some(Fault::Oversized(size)) => Ok(vec![b' '; size]),
        Some(Fault::WithoutOrderCodes) => {
            response.answer.only_message_code(Code::new(3060, "Teilweise liegen Warnungen vor."));
            encode(response)
        }
        Some(Fault::AbortedAfterProcessing) => {
            response.answer.only_message_code(Code::new(9800, "Dialog abgebrochen."));
            encode(response)
        }
        // Answered before the bank processed the message (`refuse`).
        Some(Fault::Refused(_)) => encode(response),
    }
}

/// The process dies while the request is in flight.
#[allow(clippy::panic, reason = "the deliberate crash of `Fault::Crash`, documented there")]
fn crash() -> Result<Vec<u8>, transport::Error> {
    panic!("Fault::Crash: the process dies while the request is in flight")
}
