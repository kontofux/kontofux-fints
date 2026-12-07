//! The statement level of camt: identification, account, balances and
//! information of a `Stmt`, `Rpt` or `Ntfctn` ([DK 7.1.5], [DK 7.2.5],
//! [DK 7.3.5]).

use super::values::{self, BALANCE, STATEMENT};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{Balance, BalanceKind, Party, Statement};
use crate::types::{Bic, Currency, Iban};
use crate::xml::{Node, report_unknown};

/// A statement without content, to be filled element by element.
pub(super) fn empty() -> Statement {
    Statement {
        id: None,
        sequence: None,
        account: Party::default(),
        currency: None,
        balances: Vec::new(),
        entries: Vec::new(),
        unreadable: Vec::new(),
        additional_information: None,
    }
}

/// Applies one child element of a `Stmt`, `Rpt` or `Ntfctn` (other than `Ntry`) to
/// `statement`. `path` is the name of the parent, for diagnostics.
pub(super) fn apply(statement: &mut Statement, node: &Node, path: &str, recorder: &mut Recorder) {
    let value = || node.value().map(str::to_owned);
    match node.name.as_str() {
        "Id" => statement.id = value(),
        "ElctrncSeqNb" => statement.sequence = value(),
        "LglSeqNb" => statement.sequence = statement.sequence.take().or_else(value),
        "Acct" => account(statement, node, path, recorder),
        "Bal" => statement.balances.extend(balance(node, recorder)),
        "AddtlStmtInf" | "AddtlRptInf" | "AddtlNtfctnInf" => {
            if let Some(text) = node.value() {
                let information = statement.additional_information.get_or_insert_with(String::new);
                if !information.is_empty() {
                    information.push('\n');
                }
                information.push_str(text);
            }
        }
        name if STATEMENT.contains(&name) => {}
        name => recorder.report(DiagnosticKind::UnknownField, Some(node.line), format!("{path}/{name}")),
    }
}

/// `Acct`: IBAN or other identification, currency, owner, servicer.
fn account(statement: &mut Statement, node: &Node, path: &str, recorder: &mut Recorder) {
    let account = &mut statement.account;
    if let Some(iban) = node.value_at(&["Id", "IBAN"]) {
        match Iban::parse(iban) {
            Ok(iban) => account.iban = Some(iban),
            Err(_) => recorder.report(DiagnosticKind::InvalidAccount, Some(node.line), format!("{path}/Acct/Id/IBAN")),
        }
    }
    account.account_number = node.value_at(&["Id", "Othr", "Id"]).map(str::to_owned);
    account.name = node.value_at(&["Ownr", "Nm"]).map(str::to_owned);
    if let Some(bic) = node.value_at_any(&[&["Svcr", "FinInstnId", "BICFI"], &["Svcr", "FinInstnId", "BIC"]]) {
        match Bic::parse(bic) {
            Ok(bic) => account.bic = Some(bic),
            Err(_) => recorder.report(DiagnosticKind::InvalidAccount, Some(node.line), format!("{path}/Acct/Svcr")),
        }
    }
    if let Some(currency) = node.value_at(&["Ccy"]) {
        match Currency::new(currency) {
            Ok(currency) => statement.currency = Some(currency),
            Err(_) => recorder.report(DiagnosticKind::UnknownCode, Some(node.line), format!("{path}/Acct/Ccy")),
        }
    }
}

/// `Bal`. A balance without a readable amount and indicator is dropped and
/// reported.
fn balance(node: &Node, recorder: &mut Recorder) -> Option<Balance> {
    report_unknown(node, BALANCE, "Bal", recorder);
    let debit = node.value_at(&["CdtDbtInd"]).and_then(values::debit);
    let amount = node.child("Amt").and_then(values::amount).zip(debit);
    let Some(amount) = amount.and_then(|(amount, debit)| values::signed(amount, debit)) else {
        recorder.report(DiagnosticKind::InvalidAmount, Some(node.line), "Bal/Amt");
        return None;
    };
    let date = node.child("Dt").and_then(|date| {
        let day = values::date_choice(date);
        if day.is_none() {
            recorder.report(DiagnosticKind::InvalidDate, Some(node.line), "Bal/Dt");
        }
        day
    });
    Some(Balance { kind: kind(node, recorder), amount, date })
}

/// The kind of a balance from its type code ([DK 7.1.5]: OPBD, CLBD, CLAV,
/// FWAV; PRCD, the opening balance of version 02; ITBD and XPCD of the ISO
/// code list) and its sub-type: `INTM` makes an opening or closing balance
/// that of a page ([DK 7.1.5] "Transgression of the segmentation size").
fn kind(node: &Node, recorder: &mut Recorder) -> BalanceKind {
    let interim = node.value_at(&["Tp", "SubTp", "Cd"]) == Some("INTM");
    let kind = match node.value_at(&["Tp", "CdOrPrtry", "Cd"]) {
        Some("OPBD" | "PRCD") if interim => Some(BalanceKind::InterimOpening),
        Some("CLBD") if interim => Some(BalanceKind::InterimClosing),
        Some("OPBD" | "PRCD") => Some(BalanceKind::Opening),
        Some("CLBD") => Some(BalanceKind::Closing),
        Some("ITBD") => Some(BalanceKind::Interim),
        Some("CLAV") => Some(BalanceKind::Available),
        Some("FWAV") => Some(BalanceKind::ForwardAvailable),
        Some("XPCD") => Some(BalanceKind::Expected),
        _ => None,
    };
    kind.unwrap_or_else(|| {
        recorder.report(DiagnosticKind::UnknownCode, Some(node.line), "Bal/Tp");
        BalanceKind::Other
    })
}
