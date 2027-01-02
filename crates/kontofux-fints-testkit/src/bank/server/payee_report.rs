//! The mock bank's payment status report on the Verification of Payee of a
//! batch (pain.002.001.10 [DK 2.2.6], [VOP D]): one entry per payment of
//! the document sent, and how many payments have which result.

use std::fmt::Write as _;

use super::vop::PAIN_002;
use crate::bank::payee::PayeeOutcome;
use crate::bank::scenario::Scenario;

const MATCH: &str = "RCVC";
const PENDING: &str = "PDNG";
/// The results, in the order the numbers of a report name them.
const RESULTS: [&str; 5] = [MATCH, "RVMC", "RVNM", "RVNA", PENDING];
/// The most characters of one `AddtlInf` (`Max105Text`).
const LINE: usize = 105;

/// A batch whose payees are checked.
#[derive(Clone, Copy)]
pub(super) struct Batch<'a> {
    /// The order, with its pain.001.
    pub(super) order: &'a [u8],
    /// Whether an answer before this one said "still checking".
    pub(super) polled: bool,
}

/// The report on `batch` with `outcome` for every payment the scenario has
/// no result of its own for; `interim` while the check goes on. `None` if
/// the order holds no payments the mock bank can read.
pub(super) fn write(scenario: &Scenario, outcome: &PayeeOutcome, batch: Batch<'_>, interim: bool) -> Option<String> {
    let text = String::from_utf8_lossy(batch.order);
    let payments: Vec<&str> =
        text.split("<CdtTrfTxInf>").skip(1).filter_map(|rest| Some(rest.split_once("</CdtTrfTxInf>")?.0)).collect();
    let header = text.split_once("<CdtTrfTxInf>")?.0;
    let outcomes: Vec<&PayeeOutcome> =
        payments.iter().map(|payment| settled(own(scenario, payment).unwrap_or(outcome), interim)).collect();

    let numbers = numbers(&outcomes);
    // [DK 2.2.6.4] RCVC if all match; RVCM only once nothing is pending.
    let group = match &outcomes {
        all if all.iter().all(|outcome| code(outcome) == MATCH) => Some(MATCH),
        all if all.iter().all(|outcome| code(outcome) != PENDING) => Some("RVCM"),
        _ => None,
    };
    let status = |tag: &str| group.map(|code| format!("<{tag}>{code}</{tag}>")).unwrap_or_default();
    let listed: String = payments
        .iter()
        .zip(&outcomes)
        .filter(|(payment, outcome)| is_listed(scenario, batch, payment, outcome))
        .map(|(payment, outcome)| entry(payment, outcome))
        .collect();
    Some(format!(
        "<Document xmlns=\"{PAIN_002}\"><CstmrPmtStsRpt>\
         <GrpHdr><MsgId>TESTKIT-VOP</MsgId><CreDtTm>2026-01-02T08:00:00</CreDtTm></GrpHdr>\
         <OrgnlGrpInfAndSts><OrgnlMsgId>{message}</OrgnlMsgId><OrgnlMsgNmId>{schema}</OrgnlMsgNmId>\
         <OrgnlNbOfTxs>{count}</OrgnlNbOfTxs>{group_status}{numbers}</OrgnlGrpInfAndSts>\
         <OrgnlPmtInfAndSts><OrgnlPmtInfId>{block}</OrgnlPmtInfId><OrgnlNbOfTxs>{count}</OrgnlNbOfTxs>\
         {block_status}{numbers}{listed}</OrgnlPmtInfAndSts></CstmrPmtStsRpt></Document>",
        message = element(header, "MsgId").unwrap_or("NOTPROVIDED"),
        schema = between(header, "tech:xsd:", "\"").unwrap_or("pain.001"),
        block = element(header, "PmtInfId").unwrap_or("NOTPROVIDED"),
        count = payments.len(),
        group_status = status("GrpSts"),
        block_status = status("PmtInfSts"),
    ))
}

/// The outcome the scenario has for this payment alone.
fn own<'s>(scenario: &'s Scenario, payment: &str) -> Option<&'s PayeeOutcome> {
    let reference = element(payment, "EndToEndId")?;
    scenario.payee_results.iter().rev().find(|(of, _)| escape(of) == reference).map(|(_, outcome)| outcome)
}

/// What is known of `outcome` now: a pending one is settled in the last
/// report.
fn settled(outcome: &PayeeOutcome, interim: bool) -> &PayeeOutcome {
    match outcome {
        PayeeOutcome::Pending { result, .. } if !interim => settled(result, interim),
        other => other,
    }
}

/// Whether the report has an entry for the payment. A report in steps
/// leaves a match out, and names after the first step only what was pending
/// before [VOP D].
fn is_listed(scenario: &Scenario, batch: Batch<'_>, payment: &str, outcome: &PayeeOutcome) -> bool {
    if !scenario.payee_report_stepwise {
        return true;
    }
    let before = scenario.payee_interim.as_ref().filter(|_| batch.polled);
    let was_pending = before.is_none_or(|before| code(own(scenario, payment).unwrap_or(before)) == PENDING);
    was_pending && code(outcome) != MATCH
}

/// `NbOfTxsPerSts` for every result there is.
fn numbers(outcomes: &[&PayeeOutcome]) -> String {
    let mut xml = String::new();
    for result in RESULTS {
        let count = outcomes.iter().filter(|outcome| code(outcome) == result).count();
        if count > 0 {
            let _ = write!(
                xml,
                "<NbOfTxsPerSts><DtldNbOfTxs>{count}</DtldNbOfTxs><DtldSts>{result}</DtldSts></NbOfTxsPerSts>"
            );
        }
    }
    xml
}

/// `TxInfAndSts`: the payment's reference, name and account as it was sent,
/// with its result; of a close match the name on record, in two parts where
/// it is long [DK 2.2.6.6].
fn entry(payment: &str, outcome: &PayeeOutcome) -> String {
    let (reason, text) = match outcome {
        PayeeOutcome::CloseMatch { actual_name } => ("", actual_name.as_str()),
        PayeeOutcome::NotApplicable { reason: Some(reason) } => ("<Rsn><Cd>AG03</Cd></Rsn>", reason.as_str()),
        _ => ("", ""),
    };
    let mut information = reason.to_owned();
    let characters: Vec<char> = text.chars().collect();
    for part in characters.chunks(LINE) {
        let _ = write!(information, "<AddtlInf>{}</AddtlInf>", escape(&part.iter().collect::<String>()));
    }
    if !information.is_empty() {
        information = format!("<StsRsnInf>{information}</StsRsnInf>");
    }
    let reference = element(payment, "EndToEndId")
        .map(|reference| format!("<OrgnlEndToEndId>{reference}</OrgnlEndToEndId>"))
        .unwrap_or_default();
    let name = between(payment, "<Cdtr>", "</Cdtr>")
        .and_then(|creditor| element(creditor, "Nm"))
        .map(|name| format!("<Cdtr><Pty><Nm>{name}</Nm></Pty></Cdtr>"))
        .unwrap_or_default();
    let account = between(payment, "<CdtrAcct>", "</CdtrAcct>")
        .and_then(|account| element(account, "IBAN"))
        .map(|iban| format!("<CdtrAcct><Id><IBAN>{iban}</IBAN></Id></CdtrAcct>"))
        .unwrap_or_default();
    format!(
        "<TxInfAndSts>{reference}<TxSts>{}</TxSts>{information}<OrgnlTxRef>{name}{account}</OrgnlTxRef></TxInfAndSts>",
        code(outcome)
    )
}

fn code(outcome: &PayeeOutcome) -> &'static str {
    match outcome {
        PayeeOutcome::CloseMatch { .. } => "RVMC",
        PayeeOutcome::NoMatch => "RVNM",
        PayeeOutcome::NotApplicable { .. } => "RVNA",
        PayeeOutcome::Pending { .. } => PENDING,
        _ => MATCH,
    }
}

/// The text of the first element `name`, as the document has it (escaped).
fn element<'t>(xml: &'t str, name: &str) -> Option<&'t str> {
    between(xml, &format!("<{name}>"), &format!("</{name}>"))
}

/// The text between the first `start` and the next `end`.
fn between<'t>(text: &'t str, start: &str, end: &str) -> Option<&'t str> {
    text.split_once(start)?.1.split_once(end).map(|(inner, _)| inner)
}

/// Text as the content of an element, as the library's writer has it.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
