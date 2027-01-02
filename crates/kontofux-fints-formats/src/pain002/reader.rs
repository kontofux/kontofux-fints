//! The elements of a payment status report ([DK 2.2.3], [DK 2.2.6]) as a
//! [`StatusReport`].

use super::numbers::{Numbers, Tally};
use super::{PaymentInformationStatus, Status, StatusReport, TransactionStatus};
use crate::diag::{DiagnosticKind, ReadError, Recorder};
use crate::iso20022::Schema;
use crate::types::Iban;
use crate::xml::{Node, Reader, report_unknown};

/// The children of `OrgnlGrpInfAndSts` in versions 03 and 10.
const GROUP: &[&str] = &[
    "OrgnlMsgId",
    "OrgnlMsgNmId",
    "OrgnlCreDtTm",
    "OrgnlNbOfTxs",
    "OrgnlCtrlSum",
    "GrpSts",
    "StsRsnInf",
    "NbOfTxsPerSts",
];

/// The children of `OrgnlPmtInfAndSts`.
const BLOCK: &[&str] =
    &["OrgnlPmtInfId", "OrgnlNbOfTxs", "OrgnlCtrlSum", "PmtInfSts", "StsRsnInf", "NbOfTxsPerSts", "TxInfAndSts"];

/// The children of `TxInfAndSts`.
const TRANSACTION: &[&str] = &[
    "StsId",
    "OrgnlInstrId",
    "OrgnlEndToEndId",
    "OrgnlUETR",
    "TxSts",
    "StsRsnInf",
    "ChrgsInf",
    "TrckrData",
    "AccptncDtTm",
    "AcctSvcrRef",
    "ClrSysRef",
    "OrgnlTxRef",
    "SplmtryData",
];

/// Reads the children of `CstmrPmtStsRpt`, the element after the root.
pub(super) fn report(xml: &mut Reader<'_>, recorder: &mut Recorder) -> Result<StatusReport, ReadError> {
    let mut report = StatusReport {
        original_message_id: None,
        original_schema: None,
        group_status: None,
        group_reasons: Vec::new(),
        payment_information: Vec::new(),
        transactions: Vec::new(),
        numbers: Numbers::default(),
    };
    let mut group_line = None;
    let mut listed = Tally::default();
    while let Some(start) = xml.next_child()? {
        match start.name.as_str() {
            "OrgnlGrpInfAndSts" => {
                let node = xml.node(start)?;
                group(&mut report, &node, recorder);
                if group_line.replace(node.line).is_some() {
                    // Nothing says whose numbers count.
                    recorder.report(DiagnosticKind::Inconsistent, Some(node.line), "OrgnlGrpInfAndSts");
                    report.numbers = Numbers { doubtful: true, ..Numbers::default() };
                }
            }
            "OrgnlPmtInfAndSts" => listed.join(&block(&mut report, &xml.node(start)?, recorder)),
            "GrpHdr" | "SplmtryData" => xml.skip(start)?,
            other => {
                recorder.report(DiagnosticKind::UnknownField, Some(start.line), format!("CstmrPmtStsRpt/{other}"));
                xml.skip(start)?;
            }
        }
    }
    if let Some(line) = group_line {
        let parts = [listed, Tally::of_blocks(&report.payment_information)];
        report.numbers.compare(&parts, line, "OrgnlGrpInfAndSts", recorder);
    }
    Ok(report)
}

/// `OrgnlGrpInfAndSts`: the original document and its status.
fn group(report: &mut StatusReport, node: &Node, recorder: &mut Recorder) {
    report_unknown(node, GROUP, "OrgnlGrpInfAndSts", recorder);
    report.original_message_id = node.value_at(&["OrgnlMsgId"]).map(str::to_owned);
    report.original_schema = node.value_at(&["OrgnlMsgNmId"]).and_then(Schema::parse);
    report.group_status =
        node.value_at(&["GrpSts"]).map(|code| status(code, node.line, "OrgnlGrpInfAndSts/GrpSts", recorder));
    report.group_reasons = reasons(node);
    report.numbers = Numbers::read(node, "OrgnlGrpInfAndSts", recorder);
}

/// `OrgnlPmtInfAndSts`: one block and the transactions in it. A transaction
/// without a status of its own has the status of its block or else of the
/// document. Returns how many transactions the block lists.
fn block(report: &mut StatusReport, node: &Node, recorder: &mut Recorder) -> Tally {
    report_unknown(node, BLOCK, "OrgnlPmtInfAndSts", recorder);
    let block_status =
        node.value_at(&["PmtInfSts"]).map(|code| status(code, node.line, "OrgnlPmtInfAndSts/PmtInfSts", recorder));
    let inherited = block_status.clone().or_else(|| report.group_status.clone());
    let id = node.value_at(&["OrgnlPmtInfId"]).map(str::to_owned);
    let mut listed = Tally::default();
    for transaction in node.children("TxInfAndSts") {
        listed.add(transaction.value_at(&["TxSts"]), 1);
        let mut status = self::transaction(transaction, inherited.as_ref(), recorder);
        status.payment_information_id = id.clone();
        report.transactions.push(status);
    }
    let mut numbers = Numbers::read(node, "OrgnlPmtInfAndSts", recorder);
    numbers.compare(std::slice::from_ref(&listed), node.line, "OrgnlPmtInfAndSts", recorder);
    let block = PaymentInformationStatus { id, status: block_status, reasons: reasons(node), numbers };
    report.payment_information.push(block);
    listed
}

/// `TxInfAndSts`.
fn transaction(node: &Node, inherited: Option<&Status>, recorder: &mut Recorder) -> TransactionStatus {
    report_unknown(node, TRANSACTION, "TxInfAndSts", recorder);
    let path = "TxInfAndSts/TxSts";
    let status = match (node.value_at(&["TxSts"]), inherited) {
        (Some(code), _) => status(code, node.line, path, recorder),
        (None, Some(inherited)) => inherited.clone(),
        (None, None) => {
            recorder.report(DiagnosticKind::MissingField, Some(node.line), path);
            Status::Other(String::new())
        }
    };
    let additional_information: Vec<String> = node
        .children("StsRsnInf")
        .flat_map(|reason| reason.children("AddtlInf"))
        .filter_map(Node::value)
        .map(str::to_owned)
        .collect();
    // [DK 2.2.6.6]: the name of a close match is in the first `AddtlInf`,
    // continued in the second where it is longer than 105 characters.
    let verified_name = (status == Status::PayeeCloseMatch && !additional_information.is_empty())
        .then(|| additional_information.concat());
    let reference = node.child("OrgnlTxRef");
    let creditor_name =
        reference.and_then(|reference| reference.value_at_any(&[&["Cdtr", "Pty", "Nm"], &["Cdtr", "Nm"]]));
    let creditor_iban =
        reference.and_then(|reference| reference.value_at(&["CdtrAcct", "Id", "IBAN"])).and_then(|iban| {
            Iban::parse(iban)
                .map_err(|_| recorder.report(DiagnosticKind::InvalidAccount, Some(node.line), "OrgnlTxRef/CdtrAcct"))
                .ok()
        });
    TransactionStatus {
        payment_information_id: None,
        instruction_id: node.value_at(&["OrgnlInstrId"]).map(str::to_owned),
        end_to_end_id: node.value_at(&["OrgnlEndToEndId"]).map(str::to_owned),
        status,
        reasons: reasons(node),
        additional_information,
        creditor_name: creditor_name.map(str::to_owned),
        creditor_iban,
        verified_name,
    }
}

/// A status code, classified; an unknown one is kept and reported.
pub(super) fn status(code: &str, line: u32, path: &str, recorder: &mut Recorder) -> Status {
    let status = Status::from_code(code);
    if matches!(status, Status::Other(_)) {
        recorder.report(DiagnosticKind::UnknownCode, Some(line), path);
    }
    status
}

/// The reason codes of every `StsRsnInf` (`Rsn/Cd`, or `Rsn/Prtry`).
fn reasons(node: &Node) -> Vec<String> {
    node.children("StsRsnInf")
        .filter_map(|reason| reason.value_at_any(&[&["Rsn", "Cd"], &["Rsn", "Prtry"]]))
        .map(str::to_owned)
        .collect()
}
