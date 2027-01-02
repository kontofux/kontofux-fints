//! The mock bank's protocol side: it reads a customer message with the
//! library's codecs, checks what a bank checks (dialog, message number, PIN,
//! TAN, TAN method), runs dialog initialisation, strong customer
//! authentication and the business transactions of
//! [`super::handlers`], and writes the answer.

mod init;
mod orders;
pub(crate) mod parameters;
mod payee_report;
pub(crate) mod reply;
pub(crate) mod request;
pub(crate) mod sca;
#[cfg(test)]
mod tests;
mod vop;

use std::collections::HashMap;
use std::fmt;

use kontofux_fints::types::{DialogId, SegmentId, TanMethodId};
use kontofux_fints::v3::segment::{EncodeError, HkendV1, Segment};
use kontofux_fints::v3::wire::SegmentBuf;

use self::reply::{Answer, Code, Frame};
use self::request::Request;
use super::Bank;
use super::rah::server::{self as rah_server, RahDialog};
use super::transaction::Transaction;

/// One open dialog at the mock bank.
#[derive(Debug)]
pub(crate) struct MockDialog {
    /// The number the next customer message must carry (Formals B.5.2).
    pub(crate) next: u16,
    pub(crate) anonymous: bool,
    /// The security function of the dialog's first message.
    pub(crate) method: TanMethodId,
    /// An order or initialisation waiting for its authorisation.
    pub(crate) pending: Option<Pending>,
    /// An order waiting for the confirmation of its Verification of Payee,
    /// or for the result of the check.
    pub(crate) payee: Option<vop::Waiting>,
    /// The PIN/TAN management transaction the dialog was opened for, alone
    /// [PINTAN B.4.3.1]: its initialisation named it in `HKTAN`.
    pub(crate) isolated: Option<SegmentId>,
    /// The dialog's messages come in RAH-10 envelopes (HBCI B.5).
    pub(crate) rah: Option<RahDialog>,
}

/// What waits for strong customer authentication.
#[derive(Debug)]
pub(crate) struct Pending {
    /// The bank's "Auftragsreferenz".
    pub(crate) reference: String,
    /// Status requests answered with "still pending" so far.
    pub(crate) polls: u32,
    pub(crate) work: Work,
}

/// What the bank does once the user authorised.
#[derive(Debug)]
pub(crate) enum Work {
    /// The rest of a dialog initialisation (PINTAN B.4.3.3 Schritt 2b).
    Opening(init::Opening),
    /// A business transaction (PINTAN B.4.2.1.1 Schritt 2b).
    Order { transaction: Transaction, segment: SegmentBuf, marks: Marks },
}

/// What the bank knows about an order besides its segment: how its
/// Verification of Payee went [VOP C.10.7].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    /// The user confirmed the check (`HKVPA` with the order).
    pub(crate) payee_confirmed: bool,
    /// The order waived the check (`HKVOO`).
    pub(crate) payee_waived: bool,
    /// The bank waives the check and the authentication (3091 and 3076).
    pub(crate) exempt: bool,
    /// The VoP-ID the answer to the challenge must confirm with `HKVPA`
    /// (an order that waived the check).
    pub(crate) confirm: Option<String>,
}

/// The mock bank's dialogs and counters.
#[derive(Default)]
pub(crate) struct Server {
    pub(crate) dialogs: HashMap<String, MockDialog>,
    /// Orders whose dialog ended while they waited for their
    /// authorisation, where the scenario lets them be authorised in
    /// another dialog ([`super::Scenario::continue_across_dialogs`]).
    pub(crate) detached: Vec<Pending>,
    pub(crate) next_dialog: u32,
    pub(crate) next_reference: u32,
    pub(crate) next_vop_id: u32,
    /// Customer messages that reached the bank's front door, faulty ones
    /// included (for [`super::At::Message`]).
    pub(crate) attempts: u32,
    /// Which of the scenario's faults have happened.
    pub(crate) fired: Vec<usize>,
    /// Which of the scenario's reshapes have happened.
    pub(crate) reshaped: Vec<usize>,
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server").field("dialogs", &self.dialogs.len()).finish_non_exhaustive()
    }
}

impl Server {
    /// A new dialog id.
    pub(crate) fn dialog_id(&mut self) -> String {
        self.next_dialog += 1;
        format!("DIALOG{:04}", self.next_dialog)
    }

    /// A new order reference.
    pub(crate) fn order_reference(&mut self) -> String {
        self.next_reference += 1;
        format!("ORDER{:04}", self.next_reference)
    }

    /// A new VoP-ID.
    pub(crate) fn vop_id(&mut self) -> String {
        self.next_vop_id += 1;
        format!("VOPID{:04}", self.next_vop_id)
    }
}

/// The answer to one customer message and how it is framed.
pub(crate) struct Response {
    pub(crate) answer: Answer,
    pub(crate) frame: Frame,
}

/// Answers a customer message the bank could read.
pub(crate) fn respond(bank: &mut Bank, request: &Request<'_>) -> Result<Response, EncodeError> {
    if request.opens_dialog() {
        return init::open(bank, request);
    }
    let frame = frame(request, request.dialog.as_str())?;
    let Some(dialog) = bank.server.dialogs.get_mut(&request.dialog) else {
        return Ok(abort(frame, Refusal::dialog_ended("Dialog abgebrochen.")));
    };
    if request.number != dialog.next {
        bank.server.dialogs.remove(&request.dialog);
        return Ok(abort(frame, Refusal::dialog_ended("Dialog abgebrochen: Nachrichtennummer ungültig.")));
    }
    dialog.next = dialog.next.saturating_add(1);
    let (anonymous, dialog_method, rah) = (dialog.anonymous, dialog.method, dialog.rah);
    bank.services.current = Some((request.dialog.clone(), request.number));
    let ending = request.find(HkendV1::ID).is_some();
    if let Some(refusal) = authenticate(bank, request, anonymous, dialog_method, rah, ending) {
        let ended = bank.server.dialogs.remove(&request.dialog);
        sca::dialog_gone(bank, ended);
        return Ok(abort(frame, refusal));
    }
    if ending {
        let ended = bank.server.dialogs.remove(&request.dialog);
        sca::dialog_gone(bank, ended);
        bank.ledger.dialogs_ended += 1;
        let mut answer = Answer::default();
        answer.message(100, "Dialog beendet.");
        let mut frame = frame;
        if rah.is_some_and(|rah| rah.clear) {
            frame.rah = Some(reply::RahMode::Clear);
        }
        return Ok(Response { answer, frame });
    }
    if rah.is_some() {
        if let Some(response) = super::rah::keys::key_management(bank, request, frame.clone())? {
            return Ok(response);
        }
    }
    let answer = match sca::answer_of(request) {
        Some(hktan) => sca::authorise(bank, request, &hktan)?,
        None => orders::execute(bank, request)?,
    };
    Ok(Response { answer, frame })
}

/// Why the bank refuses a message of an open dialog, if it does: RAH-10
/// checks the signature (HBCI B.5, B.4), PIN/TAN the dialog's TAN method
/// and the PIN [PINTAN B.1, B.9].
fn authenticate(
    bank: &mut Bank,
    request: &Request<'_>,
    anonymous: bool,
    method: TanMethodId,
    rah: Option<RahDialog>,
    ending: bool,
) -> Option<Refusal> {
    if anonymous {
        return None;
    }
    if let Some(rah) = rah {
        return rah_server::check(bank, request, rah_server::Signer::Current, rah.unsigned_end && ending);
    }
    if request.signature.as_ref().map(|signature| signature.method) != Some(method) {
        return Some(Refusal::dialog_ended("Dialog abgebrochen: das TAN-Verfahren des Dialogs ist ein anderes."));
    }
    let refusal = init::check_pin(&bank.services.pin, request)?;
    bank.ledger.refused_pins += 1;
    Some(refusal)
}

/// The frame of the answer to `request` in `dialog`: the envelope of the
/// request given back with PIN/TAN, a RAH-10 answer sealed for the user.
pub(crate) fn frame(request: &Request<'_>, dialog: &str) -> Result<Frame, EncodeError> {
    let dialog = DialogId::new(dialog).map_err(|_| EncodeError::Invalid { field: "dialog_id" })?;
    let (encryption, rah) = match request.rah {
        Some(_) => (None, Some(reply::RahMode::Encrypted)),
        None => (request.encryption.clone(), None),
    };
    Ok(Frame { dialog, number: request.number, encryption, rah, seal: None })
}

/// Why the bank refuses a message as a whole.
#[derive(Debug, Default)]
pub(crate) struct Refusal {
    pub(crate) message: Vec<Code>,
    pub(crate) segments: Vec<(u16, Code)>,
}

impl Refusal {
    /// The bank ends the dialog: 9800 (Codes B.4, Formals B.7.6).
    pub(crate) fn dialog_ended(text: &str) -> Self {
        Self { message: vec![Code::new(9800, text)], segments: Vec::new() }
    }

    /// The message is faulty (9050) and the bank ends the dialog (9800)
    /// because of `code` for the customer segment `number`.
    pub(crate) fn because(number: u16, code: Code) -> Self {
        let message = vec![Code::new(9050, "Die Nachricht enthält Fehler."), Code::new(9800, "Dialog abgebrochen.")];
        Self { message, segments: vec![(number, code)] }
    }
}

/// A message the bank refuses as a whole (Formals B.7.5.2, B.7.6).
pub(crate) fn abort(frame: Frame, refusal: Refusal) -> Response {
    Response { answer: refused(refusal), frame }
}

/// The answer of a refusal.
pub(crate) fn refused(refusal: Refusal) -> Answer {
    let mut answer = Answer::default();
    for code in refusal.message {
        answer.message(code.code, &code.text);
    }
    for (number, code) in refusal.segments {
        answer.segment_code(number, code);
    }
    answer
}

/// The transaction of a request segment.
pub(crate) fn transaction_of(id: SegmentId) -> Option<Transaction> {
    Transaction::ALL.into_iter().find(|transaction| transaction.segment() == id)
}
