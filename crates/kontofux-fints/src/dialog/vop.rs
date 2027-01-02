//! Verification of Payee as the engine runs it with PIN/TAN [VOP E.8.1]:
//! which segment goes with an order, and what the bank's answer means.
//!
//! - An order the bank lists in `HIVPPS` goes out with `HKVPP` before it
//!   and `HKTAN` after it, in one message [VOP E.8.1 (1)]; an order that
//!   waives the check goes with `HKVOO` instead, where `HIVOOS` lists it
//!   [VOP C.10.7.2].
//! - The return codes steer, not the result [VOP E.8.1 (5)]: 3945 voids
//!   the `HKTAN` (wherever the bank puts it: Commerzbank refers it to
//!   another segment, GUIDE.md "Bank specifics"), and the user
//!   decides whether to send the order again with `HKVPA` and a new
//!   `HKTAN` (a payee challenge); otherwise the bank's challenge or
//!   execution follows, and the result travels with it [VOP E.8.1 (2),
//!   (3)]. Without 3091 the VoP-ID of a result is confirmed with `HKVPA`
//!   in the answer to that challenge [VOP E.8.1 (3)].
//! - A result still being computed is asked for again with `HKVPP` alone,
//!   its polling id and touchdown point, until a VoP-ID arrives: "bis eine
//!   abschließende Antwort (HIVPP mit VOP-ID) vorliegt" [VOP C.10.7.1.1
//!   "Belegungsrichtlinien", E.8.1 (6)]. 3093 is only an example code:
//!   Atruvia banks send a polling id and 3040 without it.
//! - An order that waived the check is answered with the opt-out notice
//!   (`HIVOO`); with PIN/TAN it is not sent again: its `HKVPA` goes with the
//!   answer to the challenge [VOP C.10.7 "Opt-Out"].

use std::time::Duration;

use super::answer::{Answer, Continuation, continuation, unreadable};
use super::build::{Sent, Step};
use super::decision::payee_open;
use super::plan::{Part, Plan};
use super::resubmission::{Resubmission, VopStep};
use crate::compat::{Profile, Quirk};
use crate::error::{Error, NotOffered, ProtocolError};
use crate::feedback::ReturnCode;
use crate::payload::{Payload, PayloadFormat};
use crate::sca::{PayeeCheck, PayeeStatus};
use crate::state::AccessState;
use crate::types::{SepaDescriptor, Touchdown};
use crate::v3::message::MessageError;
use crate::v3::segment::business::vop::{
    HivooV1, HivoosV1, HivppV1, HivppsV1, HkvooV1, HkvpaV1, HkvppV1, ReportDescriptors, SingleResult, VopResult,
};
use crate::v3::segment::element::Bytes;
use crate::v3::segment::{DecodeCx, EncodeError, Segment};

/// "Unterstützte Payment Status Reports" holds at most 99 formats [VOP D].
const MAX_REPORTS: usize = 99;

/// What a request sends for the Verification of Payee of its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VopRequest {
    /// `HKVPP` before the order, naming the payment status reports the
    /// bank offers in `HIVPPS` [VOP C.10.7.1.1].
    Check { reports: Vec<SepaDescriptor> },
    /// `HKVOO` before the order [VOP C.10.7.2].
    OptOut,
    /// `HKVPA` before the order sent again, or before the answer to the
    /// challenge of an order that waived the check [VOP C.10.7.1.2].
    Confirm { vop_id: Vec<u8> },
    /// `HKVPP` alone, for a result still being computed.
    Poll { reports: Vec<SepaDescriptor>, polling_id: Option<Vec<u8>>, touchdown: Option<Touchdown> },
}

impl VopRequest {
    /// The segment, numbered by the engine.
    pub(crate) fn segment(&self) -> Result<Box<dyn Part>, Error> {
        let bytes = |value: &[u8]| Bytes::new(value.to_vec()).map_err(|_| invalid("vop_id"));
        Ok(match self {
            Self::Check { reports } => Box::new(hkvpp(reports, None, None)),
            Self::OptOut => Box::new(HkvooV1 {}),
            Self::Confirm { vop_id } => Box::new(HkvpaV1 { vop_id: bytes(vop_id)? }),
            Self::Poll { reports, polling_id, touchdown } => {
                // A polling id only goes with a touchdown point [VOP C.10.7.1.1].
                let polling_id = polling_id.as_deref().filter(|_| touchdown.is_some()).map(bytes).transpose()?;
                Box::new(hkvpp(reports, polling_id, touchdown.clone()))
            }
        })
    }

    /// Whether the request carries the order for the first time, so that a
    /// copy is kept for its confirmation.
    pub(crate) fn submits_order(&self) -> bool {
        matches!(self, Self::Check { .. } | Self::OptOut)
    }
}

fn hkvpp(reports: &[SepaDescriptor], polling_id: Option<Bytes>, touchdown: Option<Touchdown>) -> HkvppV1 {
    HkvppV1 { reports: ReportDescriptors(reports.to_vec()), polling_id, max_entries: None, touchdown }
}

fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}

/// What the bank requires for the order of `plan`: `HKVPP` where `HIVPPS`
/// lists it ("VOP-pflichtiger Zahlungsverkehrsauftrag"), `HKVOO` where the
/// order waives the check, which is refused before sending unless `HIVOOS`
/// lists the order ("Opt-Out Zahlungsverkehrsauftrag") [VOP C.10.7.1.1,
/// C.10.7.2, D]. A rule with [`Quirk::SkipPayeeCheck`] leaves the check
/// out.
pub(crate) fn request(plan: &Plan, state: &AccessState, profile: &Profile) -> Result<Option<VopRequest>, Error> {
    if !plan.order || (!plan.payee_opt_out && profile.has(&Quirk::SkipPayeeCheck)) {
        return Ok(None);
    }
    let catalog = state.bank().map(|bank| bank.catalog());
    let undecodable = |error| unreadable(MessageError::Segment(error));
    if plan.payee_opt_out {
        let hivoos =
            catalog.map(|catalog| catalog.parameters::<HivoosV1>()).transpose().map_err(undecodable)?.flatten();
        if !hivoos.is_some_and(|hivoos| hivoos.parameters.orders.contains(&plan.authorised)) {
            let what = "waiving the Verification of Payee for this order";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: HkvooV1::ID, what }));
        }
        return Ok(Some(VopRequest::OptOut));
    }
    // A parameter segment that cannot be read is no "the bank offers no
    // VoP": the order would go out without `HKVPP` and be refused (9076).
    let hivpps = catalog.map(|catalog| catalog.parameters::<HivppsV1>()).transpose().map_err(undecodable)?.flatten();
    Ok(hivpps.filter(|hivpps| hivpps.parameters.orders.contains(&plan.authorised)).map(|hivpps| {
        let mut reports = hivpps.parameters.report_formats.0;
        reports.truncate(MAX_REPORTS);
        VopRequest::Check { reports }
    }))
}

/// The `HKVPP`, `HKVOO` or `HKVPA` a request carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SentVop {
    pub(crate) number: u16,
    pub(crate) request: VopRequest,
}

/// What the answer to a request with a Verification of Payee means.
pub(crate) enum VopFlow {
    /// The user must decide, or the result is still being computed: a payee
    /// challenge.
    Decide(PayeeCheck, VopStep),
    /// The flow goes on as without a check. `check` is the result of this
    /// answer, if it brought one; `confirm` the VoP-ID to confirm with the
    /// answer to the challenge (opt-out).
    Continue { check: Option<PayeeCheck>, confirm: Option<Vec<u8>> },
}

impl VopFlow {
    const NOTHING: Self = Self::Continue { check: None, confirm: None };
}

/// Reads the bank's answer to the Verification of Payee of `sent`.
pub(crate) fn flow(answer: &mut Answer<'_>, sent: &Sent, state: &AccessState) -> Result<VopFlow, Error> {
    let Some(vop) = sent.vop.as_ref().filter(|_| sent.step != Step::Answer) else {
        return Ok(VopFlow::NOTHING);
    };
    match &vop.request {
        VopRequest::Check { reports } | VopRequest::Poll { reports, .. } => {
            let Some(hivpp) = response::<HivppV1>(answer, sent, vop.number)? else {
                // A bank that checks nothing answers as without `HKVPP`; a
                // poll must be answered [VOP C.10.7.1.1].
                return match vop.request {
                    VopRequest::Poll { .. } => Err(Error::Protocol(ProtocolError::MissingSegment(HivppV1::ID))),
                    _ => Ok(VopFlow::NOTHING),
                };
            };
            Ok(checked(answer, sent, vop.number, hivpp, reports, structured::<HivppsV1>(state)))
        }
        VopRequest::OptOut => {
            let Some(hivoo) = response::<HivooV1>(answer, sent, vop.number)? else { return Ok(VopFlow::NOTHING) };
            let check = PayeeCheck {
                status: PayeeStatus::Waived,
                notice: hivoo.notice.map(|notice| notice.as_str().to_owned()),
                structured_notice: structured::<HivoosV1>(state),
                report: None,
                valid_until: None,
                interim: None,
            };
            let vop_id = hivoo.vop_id.into_bytes();
            if voided(answer, sent) || held(answer, sent, vop.number) {
                return Ok(VopFlow::Decide(check, VopStep::Confirm { vop_id }));
            }
            Ok(VopFlow::Continue { check: Some(check), confirm: Some(vop_id) })
        }
        VopRequest::Confirm { .. } => Ok(VopFlow::NOTHING),
    }
}

/// The flow after `HIVPP`: wait, decide, or go on with the check attached.
fn checked(
    answer: &Answer<'_>,
    sent: &Sent,
    number: u16,
    hivpp: HivppV1,
    reports: &[SepaDescriptor],
    structured_notice: bool,
) -> VopFlow {
    let code = |code: ReturnCode| answer.feedback.for_segment(number).any(|feedback| feedback.code() == code);
    // A 3040 without a point still says that the result is to come: the
    // check is polled without one.
    let (touchdown, cut) = match continuation(&answer.feedback, &[number]) {
        Continuation::None => (None, false),
        Continuation::At(touchdown) => (Some(touchdown), true),
        Continuation::Unusable => (None, true),
    };
    let wait = Duration::from_secs(hivpp.wait.map_or(0, |wait| wait.get()));
    let single = hivpp.result.as_ref();
    let has_report = hivpp.report.is_some();
    let mut check = PayeeCheck {
        status: status(single, has_report, no_deviation(&answer.feedback, number)),
        notice: hivpp.notice.map(|notice| notice.as_str().to_owned()),
        structured_notice,
        report: hivpp.report.map(|report| {
            let format = hivpp.report_descriptor.map_or(PayloadFormat::Other, PayloadFormat::Sepa);
            Payload::new(format, report.into_bytes())
        }),
        valid_until: hivpp.vop_id_valid_until.map(end_of),
        interim: None,
    };
    if hivpp.vop_id.is_none() && (hivpp.polling_id.is_some() || cut || pending(&check, &code)) {
        check.interim = interim(single, has_report, no_deviation(&answer.feedback, number));
        check.status = PayeeStatus::Pending { wait };
        let polling_id = hivpp.polling_id.map(Bytes::into_bytes);
        return VopFlow::Decide(check, VopStep::Poll { reports: reports.to_vec(), polling_id, touchdown });
    }
    let vop_id = hivpp.vop_id.map(Bytes::into_bytes);
    // A result that comes without the order needs the order again; so does
    // one whose authorisation the bank voided [VOP E.8.1 (4), (5)], and one
    // the bank holds an order without `HKTAN` for.
    match vop_id {
        Some(vop_id) if sent.parts.is_empty() || voided(answer, sent) || held(answer, sent, number) => {
            VopFlow::Decide(check, VopStep::Confirm { vop_id })
        }
        // Without 3091 the bank expects the confirmation, with the answer to
        // the challenge that follows [VOP E.8.1 (3)].
        vop_id => {
            let confirm = vop_id.filter(|_| !code(ReturnCode::PAYEE_CONFIRMATION_NOT_NEEDED));
            VopFlow::Continue { check: Some(check), confirm }
        }
    }
}

/// The text of the code for `HKVPP` that reports no deviation, if there is
/// one: 0025 "Keine Namensabweichung" (or "Namensabgleich wird noch nicht
/// durchgeführt") or 3091 "Es sind keine Namensabweichungen aufgetreten"
/// [Codes B.1, B.3], with which Sparkassen answer a match without a result
/// in `HIVPP` (GiroCrab #1120, #1507).
fn no_deviation(feedback: &crate::feedback::FeedbackSet, number: u16) -> Option<String> {
    let codes = [ReturnCode::PAYEE_MATCH, ReturnCode::PAYEE_CONFIRMATION_NOT_NEEDED];
    feedback.for_segment(number).find(|item| codes.contains(&item.code())).map(|item| item.text().to_owned())
}

/// Whether a result without VoP-ID says that it is still being computed:
/// 3093 or `PDNG` [Codes B.3; VOP C.10.7.1.1].
fn pending(check: &PayeeCheck, code: &impl Fn(ReturnCode) -> bool) -> bool {
    code(ReturnCode::PAYEE_CHECK_PENDING) || matches!(check.status, PayeeStatus::Pending { .. })
}

/// The result of a single transaction, or [`PayeeStatus::SeeReport`] when
/// the bank sent a payment status report [VOP C.10.7.1.1]. Without either,
/// 0025 or 3091 for the `HKVPP` is [`PayeeStatus::NoDeviationReported`]
/// with the bank's text ([`no_deviation`]), not a verified match;
/// otherwise the status is in the report or unknown
/// ([`PayeeStatus::SeeReport`]).
///
/// A single result beside a report is not allowed ("Payment Status Report"
/// is N with a single result [VOP C.10.7.1.1]), but it is read: the report
/// decides then, because only it can speak of every transaction.
fn status(result: Option<&SingleResult>, report: bool, no_deviation: Option<String>) -> PayeeStatus {
    let text = |value: &Option<crate::v3::segment::element::An<140>>| value.as_ref().map(|v| v.as_str().to_owned());
    match result {
        Some(_) if report => PayeeStatus::SeeReport,
        Some(single) => match single.result {
            VopResult::Match => PayeeStatus::Match,
            VopResult::CloseMatch => PayeeStatus::CloseMatch { actual_name: text(&single.actual_name) },
            VopResult::NoMatch => PayeeStatus::NoMatch,
            // A result outside the list: the check cannot be judged, which
            // the application treats like one that could not be made.
            VopResult::NotApplicable | VopResult::Other(_) => {
                PayeeStatus::NotApplicable { reason: single.reason.as_ref().map(|reason| reason.as_str().to_owned()) }
            }
            VopResult::Pending => PayeeStatus::Pending { wait: Duration::ZERO },
        },
        None if !report && no_deviation.is_some() => PayeeStatus::NoDeviationReported { text: no_deviation },
        None => PayeeStatus::SeeReport,
    }
}

/// What an answer that says the check goes on reports of the result
/// already ([`PayeeCheck::interim`]). Its single result counts also beside a
/// report, so that no warning is lost; a report alone speaks for itself.
fn interim(result: Option<&SingleResult>, report: bool, no_deviation: Option<String>) -> Option<PayeeStatus> {
    match status(result, report && result.is_none(), no_deviation) {
        PayeeStatus::Pending { .. } | PayeeStatus::SeeReport => None,
        found => Some(found),
    }
}

/// Whether the bank voided the request's `HKTAN` (3945): the order must be
/// confirmed and sent again [VOP E.8.1 (5)]. The standard refers the code
/// to the `HKTAN`; banks put it elsewhere too (Commerzbank, python-fints
/// PR 223), so any segment or the
/// message counts.
fn voided(answer: &Answer<'_>, sent: &Sent) -> bool {
    sent.hktan.is_some() && answer.feedback.contains(ReturnCode::APPROVAL_VOID)
}

/// Whether the bank holds an order sent without `HKTAN` (its `HIPINS`
/// exempts the transaction) until its payee check `number` is confirmed:
/// there is no `HKTAN` to void with 3945, so the check's own 3090 "Ergebnis
/// des Namensabgleichs prüfen" ("Aufklärungstext beachten" for an opt-out)
/// says so (not beside 3091, "VOP-Ausführungsauftrag nicht benötigt"), and
/// the order has no code that accepts it [VOP C.10.7.1.1,
/// C.10.7.1.2]. Without 3090 nothing says that the order may be sent again:
/// what became of it is then the order verdict's to say, which counts no
/// success of the message for it unless the check is [`settled`]
/// ([`super::decision`]).
fn held(answer: &Answer<'_>, sent: &Sent, number: u16) -> bool {
    let feedback = &answer.feedback;
    sent.hktan.is_none() && payee_open(feedback, number) && !sent.parts.iter().any(|part| feedback.accepts(*part))
}

/// Whether nothing of the payee check can hold the order any more, so that
/// a success of the message is the order's too [Formals B.7.5.2]: there was
/// no check, the request confirmed it (`HKVPA`), or the bank said that
/// nothing deviates (0025) or that it needs no confirmation (3091) and
/// `awaited` none. Never beside a 3090 that asks for a decision.
pub(crate) fn settled(answer: &Answer<'_>, sent: &Sent, awaited: bool) -> bool {
    let Some(vop) = sent.vop.as_ref() else { return true };
    let confirmed = matches!(vop.request, VopRequest::Confirm { .. });
    let no_deviation = || !awaited && no_deviation(&answer.feedback, vop.number).is_some();
    !payee_open(&answer.feedback, vop.number) && (confirmed || no_deviation())
}

/// "Aufklärungstext strukturiert" of the parameter segment `P` [VOP D].
fn structured<P: Segment + StructuredNotice>(state: &AccessState) -> bool {
    state
        .bank()
        .and_then(|bank| bank.catalog().parameters::<P>().ok().flatten())
        .is_some_and(|parameters| parameters.structured_notice())
}

/// A parameter segment that says whether notices may carry marks.
trait StructuredNotice {
    fn structured_notice(&self) -> bool;
}

impl StructuredNotice for HivppsV1 {
    fn structured_notice(&self) -> bool {
        self.parameters.structured_notice
    }
}

impl StructuredNotice for HivoosV1 {
    fn structured_notice(&self) -> bool {
        self.parameters.structured_notice
    }
}

/// The response segment `S` that answers the request segment `number`. A
/// missing "Bezugssegment" is tolerated, as for `HITAN`.
fn response<S: Segment>(answer: &mut Answer<'_>, sent: &Sent, number: u16) -> Result<Option<S>, Error> {
    let mut cx = DecodeCx::new(sent.context.profile.conformance(), &mut answer.deviations);
    for segment in answer.incoming.segments() {
        let head = segment.head();
        if head.id == S::ID && head.version == S::VERSION && head.reference.is_none_or(|found| found == number) {
            let decoded = S::decode(&segment, &mut cx).map_err(|error| unreadable(MessageError::Segment(error)))?;
            return Ok(Some(decoded));
        }
    }
    Ok(None)
}

/// A payee challenge's resubmission of the order `sent` carried.
pub(crate) fn resubmission(sent: &Sent, step: VopStep) -> Result<Resubmission, Error> {
    if sent.kept.is_empty() {
        return Err(Error::Protocol(ProtocolError::MissingSegment(sent.authorised)));
    }
    Ok(Resubmission { authorised: sent.authorised, order: sent.kept.clone(), tan: sent.order_tan.clone(), step })
}

/// A `tsp` as the moment it ends: a date without a time is valid to its
/// last second.
fn end_of(tsp: crate::v3::segment::group::Tsp) -> crate::types::Timestamp {
    crate::types::Timestamp::new(tsp.date, tsp.time.unwrap_or(crate::types::Time::END_OF_DAY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_without_single_result_or_report_is_read_from_0025() {
        // [Codes B.1] 0025 for the HKVPP means "Keine Namensabweichung" or
        // "Namensabgleich wird noch nicht durchgeführt": without a single
        // result and a report it is no verified match; the bank's text
        // goes with it.
        let text = || Some("Keine Namensabweichung".to_owned());
        assert_eq!(status(None, false, text()), PayeeStatus::NoDeviationReported { text: text() });
        assert_eq!(status(None, false, None), PayeeStatus::SeeReport);
        assert_eq!(status(None, true, text()), PayeeStatus::SeeReport, "the report decides where there is one");
    }

    fn single(result: VopResult) -> SingleResult {
        SingleResult {
            iban: crate::types::Iban::parse("DE02120300000000202051").unwrap(),
            iban_details: None,
            actual_name: None,
            other_identification: None,
            result,
            reason: None,
        }
    }

    #[test]
    fn an_interim_result_is_the_single_one_also_beside_a_report() {
        // [VOP C.10.7.1.1] excludes both together; the reader accepts them.
        let no_match = single(VopResult::NoMatch);
        assert_eq!(interim(Some(&no_match), false, None), Some(PayeeStatus::NoMatch));
        assert_eq!(interim(Some(&no_match), true, None), Some(PayeeStatus::NoMatch));
        assert_eq!(status(Some(&no_match), true, None), PayeeStatus::SeeReport, "once the check is over");
    }

    #[test]
    fn an_answer_without_a_result_has_no_interim_one() {
        let text = || Some("Keine Namensabweichung".to_owned());
        assert_eq!(interim(None, false, None), None);
        assert_eq!(interim(None, true, None), None);
        assert_eq!(interim(None, true, text()), None, "the report says it");
        assert_eq!(interim(Some(&single(VopResult::Pending)), false, None), None);
        assert_eq!(interim(None, false, text()), Some(PayeeStatus::NoDeviationReported { text: text() }));
    }
}
