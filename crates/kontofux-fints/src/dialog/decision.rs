//! The decision table: what a bank answer that belongs to the request
//! means for it. One explicit order of evaluation for every request
//! (docs/API.md §4.1), each step citing its rule; acceptance is never the
//! fall-through default:
//!
//! | Step | Answer | Decision |
//! |---|---|---|
//! | 1 | 9000 for the message or a segment of the operation [Formals B.7.5.2] | in doubt (order), undecided (read) |
//! | 1 | a TAN code (9941, 9943, 9951) in the answer to a TAN [Codes B.4] | wrong TAN, not executed |
//! | 1 | a class-9 code for a segment of the operation, its `HKTAN` or its payee check [Formals B.7.5.2] | rejected, not executed; in doubt where an order carrier has an acceptance of its own |
//! | 2 | the payee check needs the user or is still computed [VOP E.8.1 (4)–(6)] | payee step; in doubt where the bank started a decoupled approval at once without voiding it (3955 without 3945) |
//! | 3 | in the answer to a challenge of an order: 0030 or 3955 beside a class-0 acceptance of an order carrier [PINTAN B.4.2.2, B.6.1] | in doubt, never a new challenge |
//! | 3 | 0030 or 3955 for **any** segment or the message; 3956 in the answer to a status request [PINTAN B.4.2, B.6.1; Codes B.1, B.3] | challenge (TAN, or decoupled for 3955/3956 or a decoupled method) |
//! | 3 | a `HITAN` answering `HKTAN` process 4 with a real order reference, without 3076 anywhere [PINTAN B.4.3.3 (A), B.6.1] | challenge |
//! | 3 | a status request answered without error, success code, 3045 or result [PINTAN B.4.2.2] | approval still pending |
//! | 4 | 3945 for any segment or the message: the `HKTAN` is void [VOP E.8.1 (5)] | rejected, not executed |
//! | 5 | the strict order verdict ([`FeedbackSet::order_verdict`]): a code that accepts the order, and with `HKTAN` or an open payee check a success code (class 0) of the order or of the `HKTAN`, or 3076 anywhere while the check asks for no decision [Formals B.7.5.2; VOP E.8.1 (2)]; for an order the bank has no entry for (3010) only a success code of its own | executed; otherwise in doubt (warnings alone) |
//! | 5 | a read: the verdict of its segments ([`FeedbackSet::verdict`]) | executed, rejected or undecided |
//!
//! For the status request of a decoupled approval every outcome but
//! acceptance and "still pending" is in doubt: the approval happens on the
//! other device, not in that message [PINTAN B.4.2.2].

use crate::error::TanProblem;
use crate::feedback::{Class, FeedbackSet, ReturnCode, Scope, Verdict};
use crate::outcome::DoubtReason;

/// What a request was, as far as reading its answer is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// A dialog initialisation (`HKIDN`, `HKVVB`, maybe `HKSYN`).
    Init,
    /// A request without an order.
    Read,
    /// An order, with `HKTAN` process 4 or without `HKTAN`.
    Order,
    /// The TAN of a challenge (`HKTAN` process 2), for an order or not.
    TanAnswer { order: bool },
    /// The status request of a decoupled approval (`HKTAN` process S), for
    /// an order or not.
    StatusRequest { order: bool },
}

impl Asked {
    fn order(self) -> bool {
        matches!(self, Self::Order | Self::TanAnswer { order: true } | Self::StatusRequest { order: true })
    }

    fn status_request(self) -> bool {
        matches!(self, Self::StatusRequest { .. })
    }
}

/// What the `HITAN` that answers the request's `HKTAN` says about the order
/// reference [PINTAN B.5.1 b, B.5.2 b].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hitan {
    /// No `HITAN`.
    Absent,
    /// The filler `noref`, or no reference.
    Filler,
    /// A real order reference.
    Reference,
}

/// What the Verification of Payee of the request decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Payee {
    /// The request had none, or its answer lets the flow go on.
    Continue,
    /// The user must decide, or the result is still being computed.
    Decide,
}

/// What the bank demands of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Demanded {
    /// A TAN [PINTAN B.4.2.1].
    Tan,
    /// An approval on another device [PINTAN B.4.2.2].
    Decoupled,
    /// An approval on another device, still pending [PINTAN B.4.2.2].
    Pending,
}

/// What the answer means for the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    /// The bank answered the request: read its result.
    Executed,
    /// The bank declined it: not executed.
    Rejected,
    /// The bank refused the TAN: not executed.
    WrongTan(TanProblem),
    /// The payee check suspends the order.
    Payee,
    /// The bank demands something of the user.
    Challenge(Demanded),
    /// An order may or may not have been executed.
    InDoubt(DoubtReason),
    /// A request without an order whose answer the codes leave open.
    Undecided,
}

/// Everything the table looks at.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Facts<'a> {
    pub(crate) feedback: &'a FeedbackSet,
    pub(crate) asked: Asked,
    /// The segments that carry the operation: its own segments, or for an
    /// answer to a challenge the `HKTAN`.
    pub(crate) segments: &'a [u16],
    /// The `HKTAN` of the request, if any.
    pub(crate) hktan: Option<u16>,
    /// The payee check segment of the request (`HKVPP`, `HKVOO`, `HKVPA`).
    pub(crate) payee_segment: Option<u16>,
    pub(crate) hitan: Hitan,
    pub(crate) payee: Payee,
    /// The payee check leaves nothing open that could hold the order: there
    /// is none, the bank said so, or the request confirms it
    /// ([`super::vop::settled`]).
    pub(crate) payee_settled: bool,
    /// The TAN method of the dialog is decoupled ("DK-TAN-Verfahren").
    pub(crate) decoupled_method: bool,
    /// The answer carries the operation's own response segment.
    pub(crate) result: bool,
}

/// What the answer means for the request, by the table of the module.
pub(crate) fn decide(facts: &Facts<'_>) -> Decision {
    if let Some(decision) = refusal(facts) {
        return decision;
    }
    if facts.payee == Payee::Decide {
        return match approval_started(facts) {
            true => open(facts, DoubtReason::AnswerOpen),
            false => Decision::Payee,
        };
    }
    if answered_and_demanded(facts) {
        return open(facts, DoubtReason::AnswerOpen);
    }
    if let Some(demanded) = demand(facts) {
        return Decision::Challenge(demanded);
    }
    if facts.hktan.is_some() && facts.feedback.contains(ReturnCode::APPROVAL_VOID) {
        return Decision::Rejected;
    }
    verdict(facts)
}

/// Step 1: the answers that end the request whatever else they say.
fn refusal(facts: &Facts<'_>) -> Option<Decision> {
    if facts.asked == Asked::Init {
        return None;
    }
    let ours = || facts.segments.iter().chain(&facts.hktan).chain(&facts.payee_segment);
    let has = |code: ReturnCode| ours().any(|number| has_for(facts.feedback, *number, code));
    let status_open = |reason| Some(open(facts, reason));
    let for_message = |code| facts.feedback.iter().any(|item| item.scope() == Scope::Message && item.code() == code);
    if has(ReturnCode::STATUS_INDETERMINATE) || for_message(ReturnCode::STATUS_INDETERMINATE) {
        return status_open(DoubtReason::AnswerOpen);
    }
    if let Some(problem) = tan_problem(facts.feedback, facts.asked) {
        return Some(match facts.asked.status_request() && facts.asked.order() {
            true => open(facts, DoubtReason::StatusUnknown),
            false => Decision::WrongTan(problem),
        });
    }
    let failed = |number: &u16| facts.feedback.for_segment(*number).any(|item| item.code().class() == Class::Error);
    let error = ours().any(failed);
    // An error for a segment rejects it, whatever else it carries.
    let accepted =
        || facts.asked.order() && carriers(facts).any(|number| !failed(number) && facts.feedback.accepts(*number));
    error.then(|| match facts.asked.status_request() && facts.asked.order() {
        true => open(facts, DoubtReason::StatusUnknown),
        // [Formals B.7.5.2] the correct orders of a message are executed
        // although others are not: an acceptance of the order beside an
        // error elsewhere (the payee confirmation) is no rejection.
        false if accepted() => open(facts, DoubtReason::AnswerOpen),
        false => Decision::Rejected,
    })
}

/// The segments that carry the order: its own and its `HKTAN`.
fn carriers<'a>(facts: &'a Facts<'_>) -> impl Iterator<Item = &'a u16> {
    facts.segments.iter().chain(&facts.hktan)
}

/// Whether a success code (class 0) of an order carrier accepts the order:
/// one code that is not a warning [Formals B.7.5.2] and none of the codes
/// that never accept one ([`FeedbackSet::succeeds`]).
fn succeeded(facts: &Facts<'_>) -> bool {
    carriers(facts).any(|number| facts.feedback.succeeds(*number))
}

/// 3076 "Keine starke Kundenauthentifizierung erforderlich" for any segment
/// of the request or for the message [PINTAN B.6.1]: Consorsbank puts it on
/// `HKIDN`, symmetrical to 0030 and 3955.
fn exempt(facts: &Facts<'_>) -> bool {
    facts.feedback.contains(ReturnCode::SCA_EXEMPT)
}

/// Step 2: the bank started a decoupled approval of the order at once (3955,
/// or 0030 for a decoupled method) and did not void it (3945, [VOP E.8.1]):
/// the user may approve it on the other device, so confirming the payee,
/// which sends the order again, or cancelling could both be wrong.
fn approval_started(facts: &Facts<'_>) -> bool {
    !facts.feedback.contains(ReturnCode::APPROVAL_VOID) && demand(facts) == Some(Demanded::Decoupled)
}

/// Step 3: the answer to a challenge of an order accepts it with a success
/// code and asks for an authorisation at the same time (a bank that echoes
/// the first step's codes): at most in doubt, never a new challenge that
/// the user would cancel or answer for an executed order.
fn answered_and_demanded(facts: &Facts<'_>) -> bool {
    let answer = matches!(facts.asked, Asked::TanAnswer { order: true } | Asked::StatusRequest { order: true });
    let demands = [ReturnCode::SCA_REQUIRED, ReturnCode::DECOUPLED_REQUESTED];
    answer && demands.into_iter().any(|code| facts.feedback.contains(code)) && succeeded(facts)
}

/// The open outcome: in doubt for an order, undecided for a read.
fn open(facts: &Facts<'_>, reason: DoubtReason) -> Decision {
    match facts.asked.order() {
        true if facts.asked.status_request() => Decision::InDoubt(DoubtReason::StatusUnknown),
        true => Decision::InDoubt(reason),
        false => Decision::Undecided,
    }
}

/// The TAN codes of an answer to a challenge, wherever the bank puts them
/// (`HKTAN`, the signature tail that carries the TAN, the message)
/// [Codes B.4]: 9941 and 9943 refer to the TAN of process 2, 9951 to the
/// time of either step.
pub(crate) fn tan_problem(feedback: &FeedbackSet, asked: Asked) -> Option<TanProblem> {
    let has = |code: ReturnCode| feedback.contains(code);
    match asked {
        Asked::TanAnswer { .. } if has(ReturnCode::TAN_INVALID) => Some(TanProblem::Wrong),
        Asked::TanAnswer { .. } if has(ReturnCode::TAN_USED) => Some(TanProblem::AlreadyUsed),
        Asked::TanAnswer { .. } | Asked::StatusRequest { .. } if has(ReturnCode::TAN_EXPIRED) => {
            Some(TanProblem::TimedOut)
        }
        // 9941 for a status request: the approval was refused.
        Asked::StatusRequest { .. } if has(ReturnCode::TAN_INVALID) => Some(TanProblem::ApprovalRefused),
        _ => None,
    }
}

/// Step 3: a demand on the user, wherever the bank puts its code
/// [PINTAN B.6.1: 0030 answers "die Einreichung einer Auftragsnachricht";
/// Codes B.1 names "Auftrag" as its reference], or a `HITAN` with a real
/// order reference in the answer to process 4.
fn demand(facts: &Facts<'_>) -> Option<Demanded> {
    facts.hktan?;
    let feedback = facts.feedback;
    let decoupled = |requested: bool| match requested || facts.decoupled_method {
        true => Demanded::Decoupled,
        false => Demanded::Tan,
    };
    // In the answer to a status request 3955 says the same as 3956: the
    // approval is still pending, and counts towards the poll limit.
    let pending = [ReturnCode::DECOUPLED_PENDING, ReturnCode::DECOUPLED_REQUESTED];
    if facts.asked.status_request() && pending.into_iter().any(|code| feedback.contains(code)) {
        return Some(Demanded::Pending);
    }
    if feedback.contains(ReturnCode::SCA_REQUIRED) || feedback.contains(ReturnCode::DECOUPLED_REQUESTED) {
        return Some(decoupled(feedback.contains(ReturnCode::DECOUPLED_REQUESTED)));
    }
    let first_step = matches!(facts.asked, Asked::Init | Asked::Read | Asked::Order);
    if first_step && facts.hitan == Hitan::Reference && !exempt(facts) {
        return Some(decoupled(false));
    }
    still_pending(facts).then_some(Demanded::Pending)
}

/// An answer to a status request with no error, no success code, no 3045
/// and no result: the approval is still pending, as 3956 would say
/// [PINTAN B.4.2.2]. Some banks answer so until the user approved (GUIDE.md
/// "Bank specifics").
fn still_pending(facts: &Facts<'_>) -> bool {
    let feedback = facts.feedback;
    facts.asked.status_request()
        && !facts.result
        && !feedback.has_errors()
        && feedback.of_class(Class::Success).next().is_none()
        // 3045, an instant payment whose status is open: an answer, not
        // "pending" [Codes B.3].
        && !feedback.contains(ReturnCode::INSTANT_STATUS_OPEN)
}

/// Step 5: the verdict of the codes on the operation's segments.
fn verdict(facts: &Facts<'_>) -> Decision {
    match facts.asked {
        // An initialisation's refusal is the dialog's (`answer::read`).
        Asked::Init => Decision::Executed,
        asked if !asked.order() => read_verdict(facts),
        _ => order_verdict(facts),
    }
}

/// The strict verdict of an order.
fn order_verdict(facts: &Facts<'_>) -> Decision {
    let verdicts: Vec<Verdict> = facts.segments.iter().map(|number| facts.feedback.order_verdict(*number)).collect();
    if facts.segments.is_empty() || verdicts.contains(&Verdict::Indeterminate) {
        return open(facts, DoubtReason::AnswerOpen);
    }
    if verdicts.contains(&Verdict::Rejected) {
        return match facts.asked.status_request() {
            true => open(facts, DoubtReason::StatusUnknown),
            false => Decision::Rejected,
        };
    }
    match explicitly_accepted(facts) {
        true => Decision::Executed,
        false => open(facts, DoubtReason::AnswerOpen),
    }
}

/// The lenient verdict of a request without an order.
fn read_verdict(facts: &Facts<'_>) -> Decision {
    let verdicts: Vec<Verdict> = facts.segments.iter().map(|number| facts.feedback.verdict(*number)).collect();
    if verdicts.contains(&Verdict::Rejected) {
        Decision::Rejected
    } else if verdicts.contains(&Verdict::Indeterminate) {
        Decision::Undecided
    } else {
        Decision::Executed
    }
}

/// An order sent with `HKTAN` counts as accepted only on a code that says
/// so: a success code for one of its segments or for the `HKTAN`, or 3076
/// "Keine starke Authentifizierung erforderlich" for any segment or the
/// message [Formals B.7.5.2 "Pro Auftrag (Segment) muss im Erfolgsfall
/// genau eine Erfolgsmeldung … eingestellt werden"; PINTAN B.6.1]. A
/// warning alone does not: "Das Senden einer Warnung ohne kombinierte
/// Erfolgs- bzw. Fehlermeldung ist nur für den Fall der Teilausführung
/// sinnvoll, da andererseits der Status des Auftrags … nicht eindeutig
/// bestimmbar ist", unless the answer carries the operation's
/// own result, which says what became of the order (a securities order held
/// back with 3060 and `HIWPO` [Messages C.4]). Without `HKTAN` a success
/// for the error-free message is the order's too (rule 4 of
/// [`FeedbackSet::order_verdict`]) once nothing of a payee check is open
/// ([`Facts::payee_settled`]); before, the bank may have received the
/// message well and hold the order for the check, so there, too, only a
/// code that says so accepts it. Nor is it where the bank asks for an
/// authorisation the request had no `HKTAN` for ([`authorisation_open`]).
/// For the same reason 3076 accepts no order
/// whose check asks for a decision ([`payee_open`]): a bank that waives the
/// TAN and executes the order says 3091 with it [VOP E.8.1 (2)]. And
/// nothing but a success code of its own accepts an order that found
/// nothing to act on ([`found_nothing`]).
fn explicitly_accepted(facts: &Facts<'_>) -> bool {
    if found_nothing(facts) {
        return false;
    }
    let held = facts.payee_segment.is_some_and(|number| payee_open(facts.feedback, number));
    let for_message = facts.hktan.is_none() && facts.payee_settled && !authorisation_open(facts.feedback);
    for_message || succeeded(facts) || (exempt(facts) && !held) || facts.result
}

/// Whether the bank says "Es liegen keine Einträge vor" (3010 [Codes B.3])
/// for an order, by its segment or the message, without a success code for
/// it and without its result: the change or deletion of an entry the bank
/// does not have [Messages C.9.1.3, C.9.1.4]. Neither the success of the
/// message or the `HKTAN` nor a waived TAN nor a valid one (0900,
/// [`FeedbackSet::order_succeeds`]) then says that anything was done.
fn found_nothing(facts: &Facts<'_>) -> bool {
    let for_message =
        facts.feedback.iter().any(|item| item.scope() == Scope::Message && item.code() == ReturnCode::NO_ENTRIES);
    let empty = |number: &u16| {
        (for_message || has_for(facts.feedback, *number, ReturnCode::NO_ENTRIES))
            && !facts.feedback.order_succeeds(*number)
    };
    !facts.result && facts.segments.iter().any(empty)
}

/// Whether a code anywhere says that the user has yet to authorise the
/// order: 0030, 3955, 3956, or 3945 "Freigabe ohne VOP-Bestätigung nicht
/// möglich". Without an `HKTAN` in the request there is no challenge to
/// answer ([`demand`]), and the bank does not execute what it holds.
fn authorisation_open(feedback: &FeedbackSet) -> bool {
    let codes = [
        ReturnCode::SCA_REQUIRED,
        ReturnCode::DECOUPLED_REQUESTED,
        ReturnCode::DECOUPLED_PENDING,
        ReturnCode::APPROVAL_VOID,
    ];
    codes.into_iter().any(|code| feedback.contains(code))
}

/// Whether the codes for the payee check segment `number` ask for a
/// decision: 3090 "Ergebnis des Namensabgleichs prüfen" (for an opt-out
/// "Aufklärungstext beachten") without 3091 "VOP-Ausführungsauftrag nicht
/// benötigt" [VOP C.10.7.1.1].
pub(super) fn payee_open(feedback: &FeedbackSet, number: u16) -> bool {
    has_for(feedback, number, ReturnCode::PAYEE_RESULT)
        && !has_for(feedback, number, ReturnCode::PAYEE_CONFIRMATION_NOT_NEEDED)
}

/// Whether `code` refers to the customer segment `number`.
fn has_for(feedback: &FeedbackSet, number: u16, code: ReturnCode) -> bool {
    feedback.for_segment(number).any(|item| item.code() == code)
}

#[cfg(test)]
mod tests;
