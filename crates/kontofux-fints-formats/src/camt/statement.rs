//! The statement level of camt: identification, account, balances and
//! information of a `Stmt`, `Rpt` or `Ntfctn` ([DK 7.1.5], [DK 7.2.5],
//! [DK 7.3.5]).

use super::amounts::{self, boolean};
use super::parties;
use super::values::{self, BALANCE, STATEMENT, code_or_term, number, read};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{Balance, BalanceKind, CreditLine, MoreParty, Statement, Summary, Totals, boxed};
use crate::types::Currency;
use crate::xml::{Node, report_unknown};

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
        "CreDtTm" => {
            statement.more.created_at = values::date_time(node);
            if statement.more.created_at.is_none() {
                recorder.report(DiagnosticKind::InvalidDate, Some(node.line), format!("{path}/CreDtTm"));
            }
        }
        "FrToDt" => {
            statement.more.period = values::time_range(node);
            if statement.more.period.is_none() {
                recorder.report(DiagnosticKind::InvalidDate, Some(node.line), format!("{path}/FrToDt"));
            }
        }
        "Intrst" => {
            statement.more.interest.extend(amounts::interest_record(node, &format!("{path}/Intrst"), recorder));
        }
        "TxsSummry" => statement.more.summary = summary(node, &format!("{path}/TxsSummry"), recorder),
        name if STATEMENT.contains(&name) => {}
        name => recorder.report(DiagnosticKind::UnknownField, Some(node.line), format!("{path}/{name}")),
    }
}

/// `Acct`: IBAN or other identification, currency, owner, servicer.
fn account(statement: &mut Statement, node: &Node, path: &str, recorder: &mut Recorder) {
    let account = &mut statement.account;
    parties::identify(account, node, &format!("{path}/Acct"), recorder);
    if let Some(owner) = node.child("Ownr") {
        account.name = owner.value_at(&["Nm"]).map(str::to_owned);
        account.more = boxed(MoreParty { address: parties::address(owner), ..MoreParty::default() });
    }
    if let Some(servicer) = node.child("Svcr") {
        parties::bank(account, servicer, &format!("{path}/Acct/Svcr"), recorder);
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
    Some(Balance {
        kind: kind(node, recorder),
        amount,
        date,
        date_time: node.at(&["Dt", "DtTm"]).and_then(values::date_time),
        credit_lines: node.children("CdtLine").filter_map(|line| credit_line(line, recorder)).collect(),
    })
}

/// `CdtLine`; version 02 has only `Incl` and `Amt`. `None` where it says
/// nothing.
fn credit_line(node: &Node, recorder: &mut Recorder) -> Option<CreditLine> {
    let path = "Bal/CdtLine";
    let line = CreditLine {
        included: node.value_at(&["Incl"]).and_then(boolean).unwrap_or(false),
        kind: code_or_term(node, "Tp"),
        amount: read(node, "Amt", values::amount, (DiagnosticKind::InvalidAmount, path), recorder),
        date: read(node, "Dt", values::date_choice, (DiagnosticKind::InvalidDate, path), recorder),
    };
    let says_something = line.included || line.kind.is_some() || line.amount.is_some() || line.date.is_some();
    says_something.then_some(line)
}

/// `TxsSummry`: the totals of the entries, of the credits and of the
/// debits. The net sum is an element of its own in version 08, two
/// elements in version 02. The totals per transaction code follow from the
/// entries and are left out. `path` is that of the element.
fn summary(node: &Node, path: &str, recorder: &mut Recorder) -> Option<Summary> {
    let net = node.child("TtlNtries").and_then(|all| {
        let (element, indicated, name) = match all.child("TtlNetNtry") {
            Some(net) => (net.child("Amt")?, net, "TtlNetNtry"),
            None => (all.child("TtlNetNtryAmt")?, all, "TtlNetNtryAmt"),
        };
        let amount = number(element).zip(indicated.value_at(&["CdtDbtInd"]).and_then(values::debit));
        if amount.is_none() {
            recorder.report(DiagnosticKind::InvalidAmount, Some(element.line), format!("{path}/TtlNtries/{name}"));
        }
        amount.map(|(amount, debit)| if debit { amount.negated() } else { amount })
    });
    let mut totals = |name: &str| {
        let totals = node.child(name)?;
        let count = totals.value_at(&["NbOfNtries"]).and_then(|count| count.parse().ok());
        let at = (DiagnosticKind::InvalidAmount, &*format!("{path}/{name}"));
        let totals = Totals { count, sum: read(totals, "Sum", number, at, recorder) };
        (totals != Totals::default()).then_some(totals)
    };
    let summary =
        Summary { all: totals("TtlNtries"), credits: totals("TtlCdtNtries"), debits: totals("TtlDbtNtries"), net };
    (summary != Summary::default()).then_some(summary)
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
