//! What a refusal in the bank's answer means (Formals B.7.5.2, B.7.6;
//! docs/ARCHITECTURE.md §10.3, §15.2): whether the bank refused the
//! message, the user's credentials, the TAN or the order, and what is in
//! doubt.

use super::Answer;
use crate::compat::Deviations;
use crate::dialog::build::{Sent, Step};
use crate::dialog::decision::{self, Asked};
use crate::error::{DialogGone, Error, ProtocolError, Refusal, TanRefusal};
use crate::feedback::{Class, Feedback, FeedbackSet, Rejection, ReturnCode, Scope, Verdict};
use crate::outcome::{DoubtReason, InDoubt};
use crate::security::{FIRST_BODY_SEGMENT, SecurityError, SecurityMethod};
use crate::types::SegmentId;
use crate::v3::segment::pintan::TanProcess;

/// Whether the bank refused the message as a whole: return code 9800
/// (dialog ended by the bank, Codes B.4) or another error for the message
/// besides 9050 "Teilweise fehlerhaft" (Formals B.7.5.2). An
/// initialisation or a dialog end with any error failed too: there is no
/// dialog to go on in.
pub(super) fn refused(feedback: &FeedbackSet, step: Step) -> bool {
    let message_error = feedback.iter().any(|feedback| {
        feedback.scope() == Scope::Message
            && (feedback.code() == ReturnCode::DIALOG_ABORTED
                || (feedback.code().class() == Class::Error && feedback.code() != ReturnCode::PARTLY_FAULTY))
    });
    message_error || (matches!(step, Step::Init | Step::End) && feedback.has_errors())
}

/// Whether the bank ended the dialog: 9800 [Formals C.1, Codes B.4]
/// ("hat den Dialog … als beendet anzusehen und darf keine
/// Dialogendenachricht mehr schicken").
pub(super) fn dialog_aborted(feedback: &FeedbackSet) -> bool {
    feedback.iter().any(|item| item.scope() == Scope::Message && item.code() == ReturnCode::DIALOG_ABORTED)
}

/// `HKPAE`, the PIN change: its 9942 means "neue PIN ungültig" [Codes B.4].
const PIN_CHANGE: SegmentId = SegmentId::from_static("HKPAE");
/// `HKPSP`, the PIN lock [PINTAN C.2.2].
const PIN_LOCK: SegmentId = SegmentId::from_static("HKPSP");

/// The refusal of the user's credentials or access in an answer, if there
/// is one, wherever the bank puts its code [Codes B.3, B.4]:
///
/// - locked: 9930 "PIN gesperrt", 9931 "Teilnehmersperre", and the warning
///   3938 "Zugang vorläufig gesperrt", which must stop the login although
///   the bank keeps the dialog ([`Error::AccessLocked`]);
/// - wrong PIN: 9340 "Signatur fehlerhaft" (with PIN/TAN the PIN is the
///   signature), 9942 "PIN ungültig" except for the new PIN of a PIN change,
///   9910, 9941 "Signatur ungültig" in a message that carries no TAN,
///   wherever the bank puts it, but in a status request only for the
///   signature head or tail (there 9941 refuses the approval), and any other
///   error for the signature head or tail except one about the TAN the
///   message carried ([`Error::WrongPin`]). An error for the signature
///   rejects the whole message (Formals B.7.5.2: "bei Syntaxfehlern in
///   administrativen Segmenten (Nachrichtenkopf, Signaturkopf etc.) ist
///   stets die gesamte Nachricht abzulehnen").
///
/// A lock wins over a wrong PIN.
pub(crate) fn credentials_refused(feedback: &FeedbackSet, sent: &Sent) -> Option<Error> {
    let locked: Vec<ReturnCode> = feedback.iter().filter(|item| locks(item)).map(Feedback::code).collect();
    if !locked.is_empty() {
        return Some(Error::AccessLocked(Refusal::new(locked, feedback.clone())));
    }
    let wrong: Vec<ReturnCode> = feedback.errors().filter(|item| refuses_pin(item, sent)).map(Feedback::code).collect();
    (!wrong.is_empty()).then(|| Error::WrongPin(Refusal::new(wrong, feedback.clone())))
}

fn locks(item: &Feedback) -> bool {
    [ReturnCode::PIN_LOCKED, ReturnCode::ACCESS_LOCKED, ReturnCode::ACCESS_LOCKED_FOR_NOW].contains(&item.code())
}

/// Whether the error `item` refuses the PIN or the signature of `sent`.
fn refuses_pin(item: &Feedback, sent: &Sent) -> bool {
    let carried_tan = sent.hktan.is_some_and(|tan| tan.process == TanProcess::Two);
    let pin_change = sent.authorised == PIN_CHANGE
        && matches!(item.scope(), Scope::Segment { number } if sent.parts.contains(&number));
    match item.code() {
        ReturnCode::SIGNATURE_INVALID | ReturnCode::SECURITY_REFUSED => true,
        ReturnCode::PIN_INVALID => !pin_change,
        // 9941 for the HKTAN of a status request refuses the approval;
        // anywhere else in a message without a TAN, also in a login with
        // process 4, it is the signature: the PIN.
        ReturnCode::TAN_INVALID => match sent.hktan {
            Some(tan) if tan.process == TanProcess::Status => about_signature(item.scope(), sent),
            _ => !carried_tan,
        },
        code if about_signature(item.scope(), sent) => !(carried_tan && is_tan_code(code)),
        _ => false,
    }
}

/// Whether `scope` is the signature head or tail of `sent`.
fn about_signature(scope: Scope, sent: &Sent) -> bool {
    match scope {
        Scope::Segment { number } => {
            sent.signature_tail.is_some_and(|tail| number == tail || number == FIRST_BODY_SEGMENT - 1)
        }
        Scope::Message => false,
    }
}

fn is_tan_code(code: ReturnCode) -> bool {
    [ReturnCode::TAN_INVALID, ReturnCode::TAN_USED, ReturnCode::TAN_EXPIRED].contains(&code)
}

/// 3072 "Neue Anmeldedaten" in the answer to an initialisation: the
/// client must end the dialog itself and use the new ids from then on
/// [Codes C.6].
pub(crate) fn new_login_data(feedback: &FeedbackSet) -> Option<Error> {
    feedback
        .contains(ReturnCode::NEW_LOGIN_DATA)
        .then(|| Error::NewLoginData(Refusal::new(vec![ReturnCode::NEW_LOGIN_DATA], feedback.clone())))
}

/// What the request was, for the decision table.
pub(crate) fn asked(sent: &Sent) -> Asked {
    let process = sent.hktan.map(|tan| tan.process);
    match sent.step {
        Step::Init => Asked::Init,
        Step::Answer if process == Some(TanProcess::Status) => Asked::StatusRequest { order: sent.order },
        Step::Answer => Asked::TanAnswer { order: sent.order },
        _ if sent.order => Asked::Order,
        _ => Asked::Read,
    }
}

/// The error of a message the bank refused as a whole (docs/ARCHITECTURE.md
/// §10.3, §15.2):
///
/// - a TAN code in the answer to a TAN: [`Error::WrongTan`];
/// - the answer to a challenge refused as a whole: the TAN or status
///   request authorised nothing ([`Error::DialogGone`], safe to answer
///   again); refused with an error of its own `HKTAN`, a login fails
///   ([`ProtocolError::Aborted`]) and an order is declined
///   ([`Error::Rejected`]); otherwise the order is in doubt;
/// - the order itself: declined with the message ([`Error::Rejected`]), or
///   in doubt;
/// - any other request: the dialog ended ([`ProtocolError::Aborted`]).
///
/// A PIN change or a lock whose refusal rests on 9800 alone is in doubt
/// instead, with that refusal as its cause ([`ended_only`]).
///
/// The status request of a decoupled approval is settled in doubt by the
/// engine in every case but acceptance (`dialog::settled`).
pub(super) fn refusal(answer: Answer<'_>, sent: &Sent) -> Error {
    let Answer { feedback, deviations, .. } = answer;
    if sent.mechanism == SecurityMethod::Rah {
        if let Some(error) = key_refusal(&feedback, &deviations) {
            return error;
        }
    }
    if let Some(problem) = decision::tan_problem(&feedback, asked(sent)) {
        return Error::WrongTan(TanRefusal::new(problem, feedback, true));
    }
    let own_error =
        sent.hktan.is_some_and(|tan| feedback.for_segment(tan.number).any(|f| f.code().class() == Class::Error));
    let declined = |feedback: FeedbackSet| Rejection::new(feedback, deviations.as_slice().to_vec()).ending_dialog();
    let doubt = |feedback: FeedbackSet| {
        InDoubt::new(DoubtReason::AnswerOpen).with_answer(feedback, deviations.as_slice().to_vec())
    };
    let gone = |feedback: FeedbackSet| {
        let unknown = dialog_unknown(&feedback, sent);
        Error::DialogGone(DialogGone::new(feedback, unknown))
    };
    let unproven = (spends_pin(sent) && ended_only(&feedback)).then(|| doubt(feedback.clone()));
    let error = match sent.step {
        Step::Answer if !sent.order => match own_error {
            true => Error::Protocol(ProtocolError::Aborted(feedback)),
            false => gone(feedback),
        },
        Step::Answer => {
            let tan = sent.hktan.filter(|tan| tan.process == TanProcess::Two);
            match tan.map(|tan| feedback.order_verdict(tan.number)) {
                Some(Verdict::Rejected) if own_error => Error::Rejected(declined(feedback)),
                Some(Verdict::Rejected) => gone(feedback),
                None if !own_error && !feedback.contains(ReturnCode::STATUS_INDETERMINATE) => gone(feedback),
                _ => Error::InDoubt(doubt(feedback)),
            }
        }
        Step::Execute if sent.order => {
            let verdicts: Vec<Verdict> = sent.parts.iter().map(|number| feedback.order_verdict(*number)).collect();
            match !verdicts.is_empty() && verdicts.iter().all(|verdict| *verdict == Verdict::Rejected) {
                true => Error::Rejected(declined(feedback)),
                false => Error::InDoubt(doubt(feedback)),
            }
        }
        _ => Error::Protocol(ProtocolError::Aborted(feedback)),
    };
    match (unproven, error) {
        (_, error @ Error::InDoubt(_)) | (None, error) => error,
        (Some(unproven), error) => Error::InDoubt(unproven.with_cause(error)),
    }
}

/// Whether `sent` carried a PIN change or a lock, or the answer to its
/// challenge: after either the bank may refuse the PIN that signed it.
fn spends_pin(sent: &Sent) -> bool {
    sent.order && [PIN_CHANGE, PIN_LOCK].contains(&sent.authorised)
}

/// Whether 9800 "Dialog abgebrochen" for the message is the only error of a
/// refusal. It says that the bank ended the dialog [Formals C.1, Codes B.4],
/// not that it did not process the message. The answer for another order can
/// be given again in a new dialog [PINTAN B.1]; for a PIN change or a lock it
/// cannot, and an application told "not executed" would go on with a PIN the
/// bank may have replaced or locked, where each use counts as a wrong one
/// [PINTAN C.1.1, C.2.2].
fn ended_only(feedback: &FeedbackSet) -> bool {
    dialog_aborted(feedback)
        && feedback.errors().all(|item| item.scope() == Scope::Message && item.code() == ReturnCode::DIALOG_ABORTED)
}

/// Positive evidence that the bank no longer knows the dialog of an answer
/// to a challenge, and nothing else: 9800 "Dialog abgebrochen" for
/// the message [Formals C.1], no code about a TAN (9941, 9942, 9943, 9951),
/// no 9000 "Status indifferent" [Formals B.7.5.2], and no code for the
/// `HKTAN` or another segment of the request.
fn dialog_unknown(feedback: &FeedbackSet, sent: &Sent) -> bool {
    let about_request = |item: &Feedback| match item.scope() {
        Scope::Segment { number } => sent.hktan.is_some_and(|tan| tan.number == number) || sent.parts.contains(&number),
        Scope::Message => false,
    };
    let about_tan = |item: &Feedback| is_tan_code(item.code()) || item.code() == ReturnCode::PIN_INVALID;
    dialog_aborted(feedback)
        && !feedback.contains(ReturnCode::STATUS_INDETERMINATE)
        && !feedback.iter().any(|item| about_request(item) || about_tan(item))
}

/// The bank could not decrypt the message (HBCI B.3.1.1.3).
const UNDECRYPTABLE: ReturnCode = ReturnCode::UNDECRYPTABLE;
/// The signature id was used before (HBCI B.4).
const DOUBLE_SUBMISSION: [ReturnCode; 2] = [ReturnCode::DOUBLE_SUBMISSION, ReturnCode::DOUBLE_SIGNATURE_ID];

/// What a refusal of a key dialog means beyond the general rules: a message
/// the bank could not decrypt was encrypted for a bank key it no longer
/// holds ([`SecurityError::BankKeysOutdated`], HBCI B.3.1.1.3); a message
/// refused as a double submission was not executed, its signature id had
/// been used (HBCI B.4 "Doppeleinreichungskontrolle"): a rejection, after
/// which `synchronize_signature_id` repairs the medium (Formals C.8).
fn key_refusal(feedback: &FeedbackSet, deviations: &Deviations) -> Option<Error> {
    let has = |code: ReturnCode| feedback.contains(code);
    if has(UNDECRYPTABLE) {
        return Some(Error::Security(SecurityError::BankKeysOutdated));
    }
    DOUBLE_SUBMISSION
        .into_iter()
        .any(has)
        .then(|| Error::Rejected(Rejection::new(feedback.clone(), deviations.as_slice().to_vec()).ending_dialog()))
}

/// The error of a refusal of an order that nothing authenticates: it
/// proves nothing about the order, which therefore stays in doubt instead of
/// being reported as not executed, whatever the codes say (a declined
/// order, a refusal of the credentials, a double submission, 9030). What
/// 9030 suggests about the bank's keys is kept as a hint
/// ([`InDoubt::security_hint`]).
pub(super) fn unproven_order(answer: Answer<'_>, sent: &Sent) -> Error {
    let Answer { feedback, deviations, .. } = answer;
    let outdated = sent.mechanism == SecurityMethod::Rah && feedback.contains(UNDECRYPTABLE);
    let hint = outdated.then_some(SecurityError::BankKeysOutdated);
    let doubt = InDoubt::new(DoubtReason::UnreadableAnswer).with_answer(feedback, deviations.into_vec());
    Error::InDoubt(doubt.with_security_hint(hint).with_reference(sent.reference.clone()))
}
