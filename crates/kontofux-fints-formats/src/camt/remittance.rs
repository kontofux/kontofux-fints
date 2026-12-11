//! `RmtInf` and `Purp` ([DK 7.1.7.6]): the remittance information.

use super::amounts;
use super::details::PATH;
use super::values::{self, REMITTANCE, code_or_term, read, text, texts};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{
    DocumentAmount, DocumentAmountKind, MoreRemittance, ReferredDocument, Remittance, StructuredRemittance, boxed,
};
use crate::xml::{Node, report_unknown};

/// `RmtInf/Ustrd` and `RmtInf/Strd` (every one) and `Purp` of a
/// transaction.
pub(super) fn remittance(node: &Node, recorder: &mut Recorder) -> Remittance {
    let path = format!("{PATH}/RmtInf");
    let information = node.child("RmtInf");
    if let Some(information) = information {
        report_unknown(information, REMITTANCE, &path, recorder);
    }
    let structured: Vec<StructuredRemittance> = information
        .into_iter()
        .flat_map(|information| information.children("Strd"))
        .map(|block| structured(block, &format!("{path}/Strd"), recorder))
        .filter(|block| *block != StructuredRemittance::default())
        .collect();
    Remittance {
        unstructured: information.map(|information| texts(information, "Ustrd")).unwrap_or_default(),
        creditor_reference: structured.iter().find_map(|block| block.reference.clone()),
        purpose_code: text(node, &["Purp", "Cd"]),
        more: boxed(MoreRemittance { purpose_text: text(node, &["Purp", "Prtry"]), structured }),
    }
}

fn structured(node: &Node, path: &str, recorder: &mut Recorder) -> StructuredRemittance {
    let documents = node
        .children("RfrdDocInf")
        .map(|document| ReferredDocument {
            kind: document.child("Tp").and_then(|kind| code_or_term(kind, "CdOrPrtry")),
            number: text(document, &["Nb"]),
            date: read(document, "RltdDt", values::day, (DiagnosticKind::InvalidDate, path), recorder),
        })
        .filter(|document| *document != ReferredDocument::default())
        .collect();
    StructuredRemittance {
        reference: text(node, &["CdtrRefInf", "Ref"]),
        reference_type: node.at(&["CdtrRefInf", "Tp"]).and_then(|kind| code_or_term(kind, "CdOrPrtry")),
        documents,
        amounts: node.child("RfrdDocAmt").map(|amounts| document_amounts(amounts, path, recorder)).unwrap_or_default(),
        invoicer: text(node, &["Invcr", "Nm"]),
        invoicee: text(node, &["Invcee", "Nm"]),
        additional: texts(node, "AddtlRmtInf"),
    }
}

/// `RfrdDocAmt`. A discount and a tax are an amount in version 02, an
/// amount with its kind (`Tp`, `Amt`) in version 08.
fn document_amounts(node: &Node, path: &str, recorder: &mut Recorder) -> Vec<DocumentAmount> {
    let mut amounts = Vec::new();
    for (name, kind) in [
        ("DuePyblAmt", DocumentAmountKind::Due),
        ("DscntApldAmt", DocumentAmountKind::Discount),
        ("CdtNoteAmt", DocumentAmountKind::CreditNote),
        ("TaxAmt", DocumentAmountKind::Tax),
        ("AdjstmntAmtAndRsn", DocumentAmountKind::Adjustment),
        ("RmtdAmt", DocumentAmountKind::Remitted),
    ] {
        for element in node.children(name) {
            let Some(amount) = values::amount(element.child("Amt").unwrap_or(element)) else {
                let field = format!("{path}/RfrdDocAmt/{name}");
                recorder.report(DiagnosticKind::InvalidAmount, Some(element.line), field);
                continue;
            };
            let words = [text(element, &["Rsn"]), text(element, &["AddtlInf"])];
            let reason = words.into_iter().flatten().collect::<Vec<_>>().join(" ");
            amounts.push(DocumentAmount {
                kind,
                amount,
                credit: amounts::credit(element),
                reason: Some(reason).filter(|reason| !reason.is_empty()).or_else(|| code_or_term(element, "Tp")),
            });
        }
    }
    amounts
}
