//! Verification of Payee at the mock bank, with PIN/TAN [VOP C.10.7,
//! E.8.1]: the check (`HKVPP` with the order), asking again for a result
//! being computed (`HKVPP` alone), the confirmation (`HKVPA` with the
//! order sent again) and the opt-out (`HKVOO`).
//!
//! The scenario's [`PayeeOutcome`] decides the result and the return
//! codes, which steer the client [VOP E.8.1 (5)]: a match is answered with
//! 0025 and 3091 and the order goes on to its authorisation; a result that
//! needs the user's confirmation with 3090 and 3945 on the `HKTAN`, and the
//! order waits for `HKVPA` with the same order; a pending result with 3093,
//! a polling id and a touchdown point (3040).

use std::time::Duration;

use kontofux_fints::types::{SegmentId, SepaDescriptor};
use kontofux_fints::v3::segment::business::vop::{HivooV1, HivppV1, HkvpaV1, HkvppV1, SingleResult, VopResult};
use kontofux_fints::v3::segment::element::Bytes;
use kontofux_fints::v3::segment::group::Tsp;
use kontofux_fints::v3::segment::{EncodeError, Segment};
use kontofux_fints::v3::wire::RawSegment;

use super::Marks;
use super::payee_report::{self, Batch};
use super::reply::{Answer, Code, deferred};
use super::request::{Request, decode};
use super::sca;
use crate::bank::Bank;
use crate::bank::handlers::common::{binary, num, text};
use crate::bank::payee::PayeeOutcome;
use crate::bank::scenario::Scenario;
use crate::bank::transaction::Transaction;
use crate::fixtures;

/// The payment status report format the bank offers [VOP C.10.7.1.1].
pub(super) const PAIN_002: &str = "urn:iso:std:iso:20022:tech:xsd:pain.002.001.10";
pub(super) const HKVOO: SegmentId = SegmentId::from_static("HKVOO");
/// The polling id the bank hands out while a result is computed.
const POLLING_ID: &[u8] = b"TESTKIT-POLL";

/// An order waiting for its confirmation, or for the result of its check.
#[derive(Debug)]
pub(crate) struct Waiting {
    /// `None` while the result is being computed.
    vop_id: Option<String>,
    /// The order segment after its head: what `HKVPA` must come with.
    order: Vec<u8>,
    transaction: Transaction,
    /// The checks answered so far: the first `HKVPP` and every poll.
    checks: u32,
}

impl Waiting {
    fn checked(&self) -> Checked<'_> {
        Checked { transaction: self.transaction, order: &self.order, polled: self.checks > 1 }
    }
}

/// What a result is about.
#[derive(Clone, Copy)]
struct Checked<'a> {
    transaction: Transaction,
    /// The order segment after its head.
    order: &'a [u8],
    /// Whether an answer before this one said "still checking".
    polled: bool,
}

/// The Verification of Payee segment of a message.
pub(crate) enum Sent {
    Check { number: u16 },
    Poll { number: u16, polling_id: bool },
    OptOut { number: u16 },
    Confirm { number: u16, vop_id: String },
}

/// Whether `id` is a segment of the Verification of Payee.
pub(crate) fn is_vop(id: SegmentId) -> bool {
    [HkvppV1::ID, HkvpaV1::ID, HKVOO].contains(&id)
}

/// The Verification of Payee segment of `request`, if any; `alone` for a
/// message without an order.
pub(crate) fn sent(request: &Request<'_>, alone: bool) -> Option<Sent> {
    if let Some(raw) = request.find(HkvppV1::ID) {
        let number = raw.head().number;
        return Some(match alone {
            true => {
                Sent::Poll { number, polling_id: decode::<HkvppV1>(raw).is_ok_and(|hkvpp| hkvpp.polling_id.is_some()) }
            }
            false => Sent::Check { number },
        });
    }
    if let Some(raw) = request.find(HKVOO) {
        return Some(Sent::OptOut { number: raw.head().number });
    }
    let raw = request.find(HkvpaV1::ID)?;
    let vop_id = decode::<HkvpaV1>(raw).map(|hkvpa| hkvpa.vop_id.into_bytes()).unwrap_or_default();
    Some(Sent::Confirm { number: raw.head().number, vop_id: String::from_utf8_lossy(&vop_id).into_owned() })
}

/// The check that goes with the order `segment`: the marks the order is
/// executed with, or `None` when it waits (the answer says why).
pub(crate) fn gate(
    bank: &mut Bank,
    request: &Request<'_>,
    sent: &Sent,
    transaction: Transaction,
    segment: &RawSegment<'_, '_>,
    answer: &mut Answer,
) -> Result<Option<Marks>, EncodeError> {
    match sent {
        Sent::Check { number } | Sent::Poll { number, .. } => {
            check(bank, request, *number, Ordered { transaction, segment: body(segment.as_bytes()) }, answer)
        }
        Sent::OptOut { number } => opt_out(bank, *number, answer).map(Some),
        Sent::Confirm { number, vop_id } => Ok(confirm(bank, request, *number, vop_id, segment, answer)),
    }
}

/// The order of a check.
struct Ordered {
    transaction: Transaction,
    segment: Vec<u8>,
}

/// `HKVPP` with the order [VOP E.8.1 (1)].
fn check(
    bank: &mut Bank,
    request: &Request<'_>,
    number: u16,
    order: Ordered,
    answer: &mut Answer,
) -> Result<Option<Marks>, EncodeError> {
    bank.ledger.payee_checks += 1;
    // A bank that checks nothing executes as if there were no HKVPP
    // [VOP C.10.7.1.1].
    let Some(outcome) = bank.scenario.payee.clone() else { return Ok(Some(Marks::default())) };
    let hktan = sca::process_four(request);
    let waiting = Waiting { vop_id: None, order: order.segment, transaction: order.transaction, checks: 1 };
    let checked = waiting.checked();
    match &outcome {
        PayeeOutcome::Exempt => {
            answer.segment(number, 3091, "VOP-Ausführungsauftrag nicht benötigt.");
            Ok(Some(Marks { exempt: true, ..Marks::default() }))
        }
        PayeeOutcome::Pending { rounds, wait, .. } if *rounds > 0 => {
            pending(&bank.scenario, answer, number, *wait, checked)?;
            void(answer, hktan);
            keep(bank, request, waiting);
            Ok(None)
        }
        PayeeOutcome::Match => {
            let vop_id = bank.server.vop_id();
            result(&bank.scenario, answer, number, &outcome, checked, &vop_id)?;
            answer.segment(number, 25, "Namensabgleich: Übereinstimmung.");
            answer.segment(number, 3091, "Bestätigung des Namensabgleichs nicht erforderlich.");
            Ok(Some(Marks::default()))
        }
        PayeeOutcome::MatchConfirmedWithTan => {
            let vop_id = bank.server.vop_id();
            result(&bank.scenario, answer, number, &outcome, checked, &vop_id)?;
            answer.segment(number, 25, "Namensabgleich: Übereinstimmung.");
            Ok(Some(Marks { confirm: Some(vop_id), ..Marks::default() }))
        }
        _ => {
            let vop_id = deviation(bank, answer, number, final_outcome(&outcome), checked)?;
            void(answer, hktan);
            keep(bank, request, Waiting { vop_id: Some(vop_id), ..waiting });
            Ok(None)
        }
    }
}

/// `HKVPP` alone, asking again for a result being computed [VOP
/// C.10.7.1.1]: pending for the scenario's rounds, then the result, which
/// always needs the confirmation because the first `HKTAN` was void [VOP
/// E.8.1 (5)].
pub(crate) fn poll(
    bank: &mut Bank,
    request: &Request<'_>,
    sent: &Sent,
    answer: &mut Answer,
) -> Result<(), EncodeError> {
    let Sent::Poll { number, polling_id } = *sent else { return Ok(()) };
    bank.ledger.payee_checks += 1;
    let waiting = bank.server.dialogs.get_mut(&request.dialog).and_then(|dialog| dialog.payee.take());
    let (Some(mut waiting), Some(outcome), true) = (waiting, bank.scenario.payee.clone(), polling_id) else {
        answer.message(9050, "Die Nachricht enthält Fehler.");
        answer.segment(number, 9210, "Polling-ID unbekannt.");
        return Ok(());
    };
    waiting.checks += 1;
    match &outcome {
        PayeeOutcome::Pending { rounds, wait, .. } if waiting.checks <= *rounds => {
            pending(&bank.scenario, answer, number, *wait, waiting.checked())?;
        }
        _ if waiting.vop_id.is_none() => {
            let vop_id = deviation(bank, answer, number, final_outcome(&outcome), waiting.checked())?;
            waiting.vop_id = Some(vop_id);
        }
        _ => {}
    }
    keep(bank, request, waiting);
    Ok(())
}

/// The outcome after the pending rounds.
fn final_outcome(outcome: &PayeeOutcome) -> &PayeeOutcome {
    match outcome {
        PayeeOutcome::Pending { result, .. } => final_outcome(result),
        other => other,
    }
}

/// A result the user must confirm: 3090, the notice, a new VoP-ID.
fn deviation(
    bank: &mut Bank,
    answer: &mut Answer,
    number: u16,
    outcome: &PayeeOutcome,
    checked: Checked<'_>,
) -> Result<String, EncodeError> {
    let vop_id = bank.server.vop_id();
    result(&bank.scenario, answer, number, outcome, checked, &vop_id)?;
    answer.segment(number, 3090, "Ergebnis des Namensabgleichs prüfen.");
    Ok(vop_id)
}

/// 3945: the `HKTAN` of the message is void [VOP E.8.1 (5)].
fn void(answer: &mut Answer, hktan: Option<u16>) {
    if let Some(hktan) = hktan {
        answer.segment(hktan, 3945, "Freigabe ohne VOP-Bestätigung nicht möglich.");
    }
}

fn keep(bank: &mut Bank, request: &Request<'_>, waiting: Waiting) {
    if let Some(dialog) = bank.server.dialogs.get_mut(&request.dialog) {
        dialog.payee = Some(waiting);
    }
}

/// `HIVPP` without a VoP-ID: 3093, the polling id and the touchdown point,
/// with what the scenario has of the result by then.
fn pending(
    scenario: &Scenario,
    answer: &mut Answer,
    number: u16,
    wait: Duration,
    checked: Checked<'_>,
) -> Result<(), EncodeError> {
    answer.segment(number, 3093, "Namensabgleich ist noch in Bearbeitung.");
    let touchdown = Code::new(3040, "Es liegen weitere Informationen vor.").parameters(["TESTKIT-VOP".to_owned()]);
    answer.segment_code(number, touchdown);
    let found = scenario.payee_interim.as_ref().map(|outcome| found(scenario, outcome, checked, true)).transpose()?;
    let Found { report, single } = found.unwrap_or_default();
    let hivpp = HivppV1 {
        vop_id: None,
        vop_id_valid_until: None,
        polling_id: Some(binary(POLLING_ID)?),
        report_descriptor: report.is_some().then(|| descriptor(PAIN_002)).transpose()?,
        report,
        result: single,
        notice: None,
        wait: Some(num(wait.as_secs().min(9))?),
    };
    answer.data(deferred(hivpp, Some(number)));
    Ok(())
}

/// A result as `HIVPP` carries it: in a payment status report for a batch,
/// as a single result otherwise.
#[derive(Default)]
struct Found {
    report: Option<Bytes>,
    single: Option<SingleResult>,
}

/// What the bank has found; `interim` while the check goes on.
fn found(
    scenario: &Scenario,
    outcome: &PayeeOutcome,
    checked: Checked<'_>,
    interim: bool,
) -> Result<Found, EncodeError> {
    let (code, actual_name, reason) = match outcome {
        PayeeOutcome::CloseMatch { actual_name } => (VopResult::CloseMatch, Some(actual_name.as_str()), None),
        PayeeOutcome::NoMatch => (VopResult::NoMatch, None, None),
        PayeeOutcome::NotApplicable { reason } => (VopResult::NotApplicable, None, reason.as_deref()),
        PayeeOutcome::Pending { .. } => (VopResult::Pending, None, None),
        _ => (VopResult::Match, None, None),
    };
    if scenario.payee_result_omitted {
        return Ok(Found::default());
    }
    let batch = matches!(checked.transaction, Transaction::BatchTransfer | Transaction::InstantBatchTransfer);
    if batch {
        let batch = Batch { order: checked.order, polled: checked.polled };
        if let Some(xml) = payee_report::write(scenario, outcome, batch, interim) {
            return Ok(Found { report: Some(binary(xml.as_bytes())?), single: None });
        }
    }
    if batch || scenario.payee_report_only {
        return Ok(Found { report: Some(report(code, actual_name)?), single: None });
    }
    let single = SingleResult {
        iban: fixtures::iban(fixtures::PAYEE_IBAN),
        iban_details: None,
        actual_name: actual_name.map(text).transpose()?,
        other_identification: None,
        result: code,
        reason: reason.map(text).transpose()?,
    };
    Ok(Found { report: None, single: Some(single) })
}

/// `HIVPP` with the result, and the notice where the user must confirm.
fn result(
    scenario: &Scenario,
    answer: &mut Answer,
    number: u16,
    outcome: &PayeeOutcome,
    checked: Checked<'_>,
    vop_id: &str,
) -> Result<(), EncodeError> {
    let Found { report, single } = found(scenario, outcome, checked, false)?;
    let notice = scenario.payee_notice.as_deref().filter(|_| outcome.needs_confirmation()).map(text).transpose()?;
    let hivpp = HivppV1 {
        vop_id: Some(binary(vop_id.as_bytes())?),
        // "VOP-ID gültig bis": the end of the test year's last day.
        vop_id_valid_until: Some(Tsp { date: fixtures::date(12, 31), time: None }),
        polling_id: None,
        report_descriptor: report.is_some().then(|| descriptor(PAIN_002)).transpose()?,
        report,
        result: single,
        notice,
        wait: None,
    };
    answer.data(deferred(hivpp, Some(number)));
    Ok(())
}

/// A synthetic pain.002 with the result of a single transfer (or of a batch
/// whose payments the mock bank cannot read), and the name on record of a close match in `AddtlInf` [DK 2.2.6.6].
fn report(code: VopResult, actual_name: Option<&str>) -> Result<Bytes, EncodeError> {
    let status = match code {
        VopResult::CloseMatch => "RVMC",
        VopResult::NoMatch => "RVNM",
        VopResult::NotApplicable => "RVNA",
        VopResult::Pending => "PDNG",
        _ => "RCVC",
    };
    let name =
        actual_name.map(|name| format!("<StsRsnInf><AddtlInf>{name}</AddtlInf></StsRsnInf>")).unwrap_or_default();
    let xml = format!(
        "<Document xmlns=\"{PAIN_002}\"><CstmrPmtStsRpt><OrgnlPmtInfAndSts><TxInfAndSts><TxSts>{status}</TxSts>\
         {name}</TxInfAndSts></OrgnlPmtInfAndSts></CstmrPmtStsRpt></Document>"
    );
    binary(xml.as_bytes())
}

pub(super) fn descriptor(value: &str) -> Result<SepaDescriptor, EncodeError> {
    SepaDescriptor::new(value).map_err(|_| EncodeError::Invalid { field: "descriptor" })
}

/// `HKVOO` with a batch: `HIVOO` with a VoP-ID and the opt-out notice,
/// 3090; the order is authorised together with `HKVPA` [VOP C.10.7.2].
fn opt_out(bank: &mut Bank, number: u16, answer: &mut Answer) -> Result<Marks, EncodeError> {
    bank.ledger.payee_opt_outs += 1;
    let vop_id = bank.server.vop_id();
    let notice = bank.scenario.payee_opt_out_notice.as_deref().map(text).transpose()?;
    answer.data(deferred(HivooV1 { vop_id: binary(vop_id.as_bytes())?, notice }, Some(number)));
    answer.segment(number, 3090, "Aufklärungstext beachten.");
    Ok(Marks { payee_waived: true, confirm: Some(vop_id), ..Marks::default() })
}

/// `HKVPA` with the order sent again: the VoP-ID of the result and the
/// identical order [VOP C.10.7.1.2]; 9010 otherwise.
fn confirm(
    bank: &mut Bank,
    request: &Request<'_>,
    number: u16,
    vop_id: &str,
    segment: &RawSegment<'_, '_>,
    answer: &mut Answer,
) -> Option<Marks> {
    bank.ledger.payee_confirmations += 1;
    let waiting = bank.server.dialogs.get_mut(&request.dialog).and_then(|dialog| dialog.payee.take());
    let refusal = match waiting {
        Some(waiting) if waiting.vop_id.as_deref() != Some(vop_id) => "VOP-ID unbekannt.",
        Some(waiting) if waiting.order != body(segment.as_bytes()) => "Auftrag weicht vom Ursprungsauftrag ab.",
        Some(_) => return Some(Marks { payee_confirmed: true, ..Marks::default() }),
        None => "VOP-ID unbekannt.",
    };
    answer.message(9050, "Die Nachricht enthält Fehler.");
    answer.segment(number, 9010, refusal);
    None
}

/// Whether the answer to a challenge confirms the order as it must: with
/// `HKVPA` and the VoP-ID of the opt-out.
pub(crate) fn confirmed(bank: &mut Bank, request: &Request<'_>, marks: &Marks) -> bool {
    let Some(expected) = &marks.confirm else { return true };
    let given = request.find(HkvpaV1::ID).and_then(|raw| decode::<HkvpaV1>(raw).ok());
    let matches = given.is_some_and(|hkvpa| hkvpa.vop_id.into_bytes() == expected.as_bytes());
    if matches {
        bank.ledger.payee_confirmations += 1;
    }
    matches
}

/// A segment's bytes after its head: what stays the same when it is sent
/// again under another number.
fn body(segment: &[u8]) -> Vec<u8> {
    let start = segment.iter().position(|byte| matches!(byte, b'+' | b'\'')).unwrap_or(segment.len());
    segment.get(start..).unwrap_or_default().to_vec()
}
