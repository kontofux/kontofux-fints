//! Reading a pain.001 document into the writer's model ([`Initiation`]):
//! the group header, the one payment information block FinTS carries
//! ([Messages C.10.3]) and its credit transfer transactions ([DK 2.2.1]).
//!
//! What the model has no place for (counts and sums, the service level, a
//! postal address) is not kept. An element the schemas do not have on the
//! levels of the block and of a transaction is reported
//! ([`DiagnosticKind::UnknownField`]).

use super::model::{CreditTransfer, Initiation};
use crate::camt::values::{amount, iso_date};
use crate::diag::{DiagnosticKind, Location, ReadError, Recorder};
use crate::pain::{Account, Created, NOT_PROVIDED, Remittance};
use crate::types::{Bic, Currency, Date, Iban};
use crate::xml::{Node, Reader, report_unknown};

/// The date a document gives for "as soon as possible" [Messages C.10.2.1].
const AS_SOON_AS_POSSIBLE: &str = "1999-01-01";

/// The children of `PmtInf` (`PaymentInstruction9`, `…30`, the DK variants).
const BLOCK: &[&str] = &[
    "PmtInfId",
    "PmtMtd",
    "BtchBookg",
    "NbOfTxs",
    "CtrlSum",
    "PmtTpInf",
    "ReqdExctnDt",
    "PoolgAdjstmntDt",
    "Dbtr",
    "DbtrAcct",
    "DbtrAgt",
    "DbtrAgtAcct",
    "InstrForDbtrAgt",
    "UltmtDbtr",
    "ChrgBr",
    "ChrgsAcct",
    "ChrgsAcctAgt",
    "CdtTrfTxInf",
];

/// The children of `CdtTrfTxInf` (`CreditTransferTransactionInformation10`,
/// `…34`, the DK variants).
const TRANSACTION: &[&str] = &[
    "PmtId",
    "PmtTpInf",
    "Amt",
    "XchgRateInf",
    "ChrgBr",
    "ChqInstr",
    "UltmtDbtr",
    "IntrmyAgt1",
    "IntrmyAgt1Acct",
    "IntrmyAgt2",
    "IntrmyAgt2Acct",
    "IntrmyAgt3",
    "IntrmyAgt3Acct",
    "CdtrAgt",
    "CdtrAgtAcct",
    "Cdtr",
    "CdtrAcct",
    "UltmtCdtr",
    "InstrForCdtrAgt",
    "InstrForDbtrAgt",
    "Purp",
    "RgltryRptg",
    "Tax",
    "RltdRmtInf",
    "RmtInf",
    "SplmtryData",
];

/// Reads the children of `CstmrCdtTrfInitn`, the element after the root.
/// A second payment information block is left out and reported.
pub(super) fn initiation(xml: &mut Reader<'_>, recorder: &mut Recorder) -> Result<Initiation, ReadError> {
    let (mut header, mut block) = (None, None);
    while let Some(start) = xml.next_child()? {
        match start.name.as_str() {
            "GrpHdr" if header.is_none() => header = Some(xml.node(start)?),
            "PmtInf" if block.is_none() => block = Some(xml.node(start)?),
            "PmtInf" => {
                recorder.unreadable(DiagnosticKind::Structure, Some(start.line), "CstmrCdtTrfInitn/PmtInf");
                xml.skip(start)?;
            }
            "SplmtryData" => xml.skip(start)?,
            other => {
                recorder.report(DiagnosticKind::UnknownField, Some(start.line), format!("CstmrCdtTrfInitn/{other}"));
                xml.skip(start)?;
            }
        }
    }
    let header = header.ok_or_else(|| malformed(None, "CstmrCdtTrfInitn/GrpHdr"))?;
    let block = block.ok_or_else(|| malformed(None, "CstmrCdtTrfInitn/PmtInf"))?;
    let (message_id, created) = group_header(&header, recorder)?;
    payment_information(&block, message_id, created, recorder)
}

/// `GrpHdr`: the message identification and the creation time, which the
/// schema requires as `ISODateTime`.
fn group_header(node: &Node, recorder: &mut Recorder) -> Result<(String, Created), ReadError> {
    let message_id = required_text(node, &["MsgId"], "GrpHdr/MsgId", recorder);
    let created =
        node.value_at(&["CreDtTm"]).and_then(created).ok_or_else(|| malformed(Some(node.line), "GrpHdr/CreDtTm"))?;
    Ok((message_id, created))
}

/// `PmtInf`: what all transfers share, and the transfers.
fn payment_information(
    node: &Node,
    message_id: String,
    created: Created,
    recorder: &mut Recorder,
) -> Result<Initiation, ReadError> {
    report_unknown(node, BLOCK, "PmtInf", recorder);
    let debtor_iban = node
        .value_at(&["DbtrAcct", "Id", "IBAN"])
        .and_then(|iban| Iban::parse(iban).ok())
        .ok_or_else(|| malformed(Some(node.line), "PmtInf/DbtrAcct"))?;
    let name = required_text(node, &["Dbtr", "Nm"], "PmtInf/Dbtr/Nm", recorder);
    let mut debtor = Account::new(name, debtor_iban);
    if let Some(bic) = bic(node, "DbtrAgt", recorder) {
        debtor = debtor.with_bic(bic);
    }
    let mut initiation = Initiation::new(message_id, created, debtor);
    if let Some(date) = execution_date(node, recorder) {
        initiation = initiation.with_execution_date(date);
    }
    initiation = payment_type(initiation, node, recorder);
    if let Some(name) = node.value_at(&["UltmtDbtr", "Nm"]) {
        initiation = initiation.with_ultimate_debtor(name);
    }
    for transaction in node.children("CdtTrfTxInf") {
        if let Some(transfer) = credit_transfer(transaction, recorder) {
            initiation = initiation.with_transfer(transfer);
        }
    }
    Ok(initiation)
}

/// `BtchBookg` and `PmtTpInf`: the batch booking request, the local
/// instrument `INST` of an instant transfer, the category purpose.
fn payment_type(mut initiation: Initiation, node: &Node, recorder: &mut Recorder) -> Initiation {
    match node.value_at(&["BtchBookg"]) {
        Some("true" | "1") => initiation = initiation.with_batch_booking(true),
        Some("false" | "0") => initiation = initiation.with_batch_booking(false),
        Some(_) => recorder.report(DiagnosticKind::UnknownCode, Some(node.line), "PmtInf/BtchBookg"),
        None => {}
    }
    if node.value_at(&["PmtTpInf", "LclInstrm", "Cd"]) == Some("INST") {
        initiation = initiation.with_instant();
    }
    match node.value_at(&["PmtTpInf", "CtgyPurp", "Cd"]) {
        Some(code) => initiation.with_category_purpose(code),
        None => initiation,
    }
}

/// `ReqdExctnDt`: a plain date up to version 03, a choice of `Dt` and
/// `DtTm` after; `None` for as soon as possible.
fn execution_date(node: &Node, recorder: &mut Recorder) -> Option<Date> {
    let element = node.child("ReqdExctnDt")?;
    let text = element.value_at_any(&[&["Dt"], &["DtTm"]]).or_else(|| element.value())?;
    if text == AS_SOON_AS_POSSIBLE {
        return None;
    }
    let date = iso_date(text);
    if date.is_none() {
        recorder.report(DiagnosticKind::InvalidDate, Some(element.line), "PmtInf/ReqdExctnDt");
    }
    date
}

/// `CdtTrfTxInf`: one transfer; left out and reported where the amount is
/// not one in euro or the payee's IBAN is not valid.
fn credit_transfer(node: &Node, recorder: &mut Recorder) -> Option<CreditTransfer> {
    report_unknown(node, TRANSACTION, "CdtTrfTxInf", recorder);
    let path = "PmtInf/CdtTrfTxInf";
    let Some(amount) = node.child("Amt").and_then(|amount| amount.child("InstdAmt")).and_then(amount) else {
        recorder.unreadable(DiagnosticKind::InvalidAmount, Some(node.line), path);
        return None;
    };
    if amount.currency != Currency::EUR {
        recorder.unreadable(DiagnosticKind::InvalidAmount, Some(node.line), path);
        return None;
    }
    let Some(iban) = node.value_at(&["CdtrAcct", "Id", "IBAN"]).and_then(|iban| Iban::parse(iban).ok()) else {
        recorder.unreadable(DiagnosticKind::InvalidAccount, Some(node.line), path);
        return None;
    };
    let mut creditor = Account::new(required_text(node, &["Cdtr", "Nm"], "CdtTrfTxInf/Cdtr/Nm", recorder), iban);
    if let Some(bic) = bic(node, "CdtrAgt", recorder) {
        creditor = creditor.with_bic(bic);
    }
    let mut transfer = CreditTransfer::new(creditor, amount.value).with_remittance(remittance(node));
    if let Some(id) = node.value_at(&["PmtId", "EndToEndId"]).filter(|id| *id != NOT_PROVIDED) {
        transfer = transfer.with_end_to_end_id(id);
    }
    if let Some(code) = node.value_at(&["Purp", "Cd"]) {
        transfer = transfer.with_purpose_code(code);
    }
    if let Some(name) = node.value_at(&["UltmtCdtr", "Nm"]) {
        transfer = transfer.with_ultimate_creditor(name);
    }
    Some(transfer)
}

/// `RmtInf`: the unstructured lines joined, or else the structured
/// creditor reference.
fn remittance(node: &Node) -> Remittance {
    let Some(information) = node.child("RmtInf") else { return Remittance::None };
    let lines: String = information.children("Ustrd").map(|line| line.text.as_str()).collect();
    let lines = lines.trim();
    if !lines.is_empty() {
        return Remittance::Unstructured(lines.to_owned());
    }
    match information.value_at(&["Strd", "CdtrRefInf", "Ref"]) {
        Some(reference) => Remittance::CreditorReference(reference.to_owned()),
        None => Remittance::None,
    }
}

/// The BIC of the agent `element` (`BIC` up to version 03, `BICFI` after);
/// `None` for `NOTPROVIDED` or none, reported where it is not valid.
fn bic(node: &Node, element: &str, recorder: &mut Recorder) -> Option<Bic> {
    let agent = node.child(element)?;
    let text = agent.value_at_any(&[&["FinInstnId", "BICFI"], &["FinInstnId", "BIC"]])?;
    let bic = Bic::parse(text).ok();
    if bic.is_none() {
        recorder.report(DiagnosticKind::InvalidAccount, Some(agent.line), format!("{}/{element}", node.name));
    }
    bic
}

/// The text at `path` that the schema requires; empty and reported where
/// it is missing.
fn required_text(node: &Node, path: &[&str], field: &str, recorder: &mut Recorder) -> String {
    match node.value_at(path) {
        Some(text) => text.to_owned(),
        None => {
            recorder.report(DiagnosticKind::MissingField, Some(node.line), field);
            String::new()
        }
    }
}

/// An `ISODateTime` as the time of day written, without converting it to
/// another zone: `YYYY-MM-DDThh:mm:ss`, then optional fractions of a
/// second and a zone (`Z`, `+hh:mm`, `-hh:mm`).
fn created(text: &str) -> Option<Created> {
    let (date, time) = text.split_once('T')?;
    let date = Date::parse(date).ok()?;
    let clock = time.get(..8)?;
    let rest = time.get(8..)?;
    let rest =
        rest.strip_prefix('.').map_or(rest, |fraction| fraction.trim_start_matches(|c: char| c.is_ascii_digit()));
    if !(rest.is_empty() || rest == "Z" || zone(rest)) {
        return None;
    }
    let mut parts = clock.split(':');
    let mut next = |max: u8| -> Option<u8> {
        let part = parts.next().filter(|part| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit()))?;
        part.parse().ok().filter(|value| *value <= max)
    };
    let (hour, minute, second) = (next(23)?, next(59)?, next(59)?);
    Some(Created { date, hour, minute, second })
}

/// Whether `text` is a zone offset `+hh:mm` or `-hh:mm`.
fn zone(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 6
        && matches!(bytes.first(), Some(b'+' | b'-'))
        && bytes.get(3) == Some(&b':')
        && [1, 2, 4, 5].iter().all(|index| bytes.get(*index).is_some_and(u8::is_ascii_digit))
}

fn malformed(line: Option<u32>, field: &str) -> ReadError {
    ReadError::Malformed(Location::new(line, field))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_creation_time_is_read_as_written() {
        let time = |text| created(text).map(|created| (created.hour, created.minute, created.second));
        assert_eq!(time("2026-11-18T12:00:05"), Some((12, 0, 5)));
        assert_eq!(time("2026-11-18T23:59:59.999Z"), Some((23, 59, 59)));
        assert_eq!(time("2026-11-18T07:30:00-05:00"), Some((7, 30, 0)));
        for wrong in ["2026-11-18", "2026-11-18T24:00:00", "2026-11-18T12:00", "2026-11-18T12:00:00+1", "x"] {
            assert_eq!(time(wrong), None, "{wrong}");
        }
    }
}
