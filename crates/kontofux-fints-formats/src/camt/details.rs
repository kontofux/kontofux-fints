//! The lower level of an entry: one `NtryDtls/TxDtls` as
//! [`TransactionDetails`] ([DK 7.1.7]).

use super::values::{self, PARTIES, REFERENCES, REMITTANCE, TRANSACTION};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{NOT_PROVIDED, Party, References, Remittance, TransactionDetails};
use crate::types::{Amount, Bic, Iban};
use crate::xml::{Node, report_unknown};

/// Where the diagnostics of a transaction point.
const PATH: &str = "Ntry/NtryDtls/TxDtls";

/// What a transaction takes from its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Booking<'a> {
    /// Whether the entry is a debit (`CdtDbtInd` `DBIT`).
    pub debit: bool,
    /// Whether the entry is a reversal (`RvslInd`).
    pub reversal: bool,
    /// Whether the entry's bank transaction code says R-transaction.
    pub returned: bool,
    /// The account of the statement.
    pub own: Option<&'a Iban>,
}

/// Reads one `TxDtls` of an entry booked as `booking`.
pub(super) fn details(node: &Node, booking: Booking<'_>, recorder: &mut Recorder) -> TransactionDetails {
    report_unknown(node, TRANSACTION, PATH, recorder);
    let debit = node.value_at(&["CdtDbtInd"]).and_then(values::debit).unwrap_or(booking.debit);
    let code = values::transaction_code(node.child("BkTxCd"));
    // The counterparty is the other side of the original payment: "In the
    // case of R-transactions, these statements always refer to the original
    // transaction" (DFÜ agreement, appendix 3, 8.2.4, footnote 53; [DK
    // 7.1.7.4] "there is NO rotation"). A return is known by `RtrInf` or by
    // its bank transaction code, of the transaction or of the entry.
    let returned = node.child("RtrInf").is_some() || code.is_return() || booking.returned;
    let original_debit = debit != (booking.reversal || returned);
    let side = if original_debit { Side::CREDITOR } else { Side::DEBTOR };
    TransactionDetails {
        amount: amount(node, debit, recorder),
        code,
        references: references(node, recorder),
        counterparty: node
            .child("RltdPties")
            .and_then(|parties| counterparty(node, parties, side, booking.own, recorder)),
        remittance: remittance(node, recorder),
        return_reason: node.value_at_any(&[&["RtrInf", "Rsn", "Cd"], &["RtrInf", "Rsn", "Prtry"]]).map(str::to_owned),
        original_amount: node.at(&["AmtDtls", "InstdAmt", "Amt"]).and_then(values::amount),
        settlement_amount: node.at(&["AmtDtls", "TxAmt", "Amt"]).and_then(values::amount),
        charges: node.child("Chrgs").and_then(charges),
    }
}

/// The party of `side`, unless that is the account owner while the other
/// side names someone: a statement never presents the account it belongs
/// to as the counterparty, whatever a bank's coding of a return.
fn counterparty(node: &Node, parties: &Node, side: Side, own: Option<&Iban>, recorder: &mut Recorder) -> Option<Party> {
    report_unknown(parties, PARTIES, &format!("{PATH}/RltdPties"), recorder);
    let agents = node.child("RltdAgts");
    let chosen = party(parties, agents, side, node.line, recorder);
    let is_own = |party: &Party| own.is_some() && party.iban.as_ref() == own;
    if chosen.as_ref().is_some_and(is_own) {
        let other = party(parties, agents, side.other(), node.line, recorder);
        if other.is_some() {
            return other;
        }
    }
    chosen
}

/// The transaction's own amount in the account's currency, `TxDtls/Amt`
/// (version 08 only), signed by the transaction's indicator or else the
/// entry's. Not the settlement amount `AmtDtls/TxAmt` ([DK 3.9 7.1.7.2]:
/// "in settlement currency", "charges of the originator are already
/// deducted"), which is not the amount booked.
fn amount(node: &Node, debit: bool, recorder: &mut Recorder) -> Option<Amount> {
    let element = node.child("Amt")?;
    let amount = values::amount(element).and_then(|amount| values::signed(amount, debit));
    if amount.is_none() {
        recorder.report(DiagnosticKind::InvalidAmount, Some(element.line), format!("{PATH}/Amt"));
    }
    amount
}

fn references(node: &Node, recorder: &mut Recorder) -> References {
    let refs = node.child("Refs");
    if let Some(refs) = refs {
        report_unknown(refs, REFERENCES, &format!("{PATH}/Refs"), recorder);
    }
    let value = |name: &str| refs.and_then(|refs| refs.value_at(&[name])).map(str::to_owned);
    References {
        end_to_end_id: value("EndToEndId").filter(|id| id != NOT_PROVIDED),
        mandate_id: value("MndtId"),
        creditor_id: node.child("RltdPties").and_then(creditor_id),
        payment_information_id: value("PmtInfId"),
        instruction_id: value("InstrId"),
        customer: None,
        bank: value("AcctSvcrRef"),
    }
}

/// The creditor identifier: the creditor's private identification of the
/// scheme `SEPA` ([DK 7.1.7.4]).
fn creditor_id(parties: &Node) -> Option<String> {
    let containers: [&[&str]; 4] = [
        &["Cdtr", "Pty", "Id", "PrvtId"],
        &["Cdtr", "Id", "PrvtId"],
        &["Cdtr", "Pty", "Id", "OrgId"],
        &["Cdtr", "Id", "OrgId"],
    ];
    containers.iter().filter_map(|path| parties.at(path)).flat_map(|id| id.children("Othr")).find_map(|other| {
        let scheme = other.value_at_any(&[&["SchmeNm", "Prtry"], &["SchmeNm", "Cd"]]);
        (scheme == Some("SEPA")).then(|| other.value_at(&["Id"]).map(str::to_owned)).flatten()
    })
}

/// The elements of one side of a payment.
#[derive(Debug, Clone, Copy)]
struct Side {
    party: &'static str,
    account: &'static str,
    ultimate: &'static str,
    agent: &'static str,
}

impl Side {
    const DEBTOR: Self = Self { party: "Dbtr", account: "DbtrAcct", ultimate: "UltmtDbtr", agent: "DbtrAgt" };
    const CREDITOR: Self = Self { party: "Cdtr", account: "CdtrAcct", ultimate: "UltmtCdtr", agent: "CdtrAgt" };

    fn other(self) -> Self {
        if self.party == Self::DEBTOR.party { Self::CREDITOR } else { Self::DEBTOR }
    }
}

/// One side of the payment as a party: name (version 08 below `Pty`),
/// account, the BIC of its agent and the name of its ultimate party.
fn party(parties: &Node, agents: Option<&Node>, side: Side, line: u32, recorder: &mut Recorder) -> Option<Party> {
    let name = |element: &str| parties.value_at_any(&[&[element, "Pty", "Nm"], &[element, "Nm"]]).map(str::to_owned);
    let mut party = Party { name: name(side.party), ultimate_name: name(side.ultimate), ..Party::default() };
    if let Some(account) = parties.child(side.account) {
        if let Some(iban) = account.value_at(&["Id", "IBAN"]) {
            match Iban::parse(iban) {
                Ok(iban) => party.iban = Some(iban),
                Err(_) => recorder.report(
                    DiagnosticKind::InvalidAccount,
                    Some(line),
                    format!("{PATH}/RltdPties/{}", side.account),
                ),
            }
        }
        party.account_number = account.value_at(&["Id", "Othr", "Id"]).map(str::to_owned);
    }
    let bic = agents.and_then(|agents| {
        agents.value_at_any(&[&[side.agent, "FinInstnId", "BICFI"], &[side.agent, "FinInstnId", "BIC"]])
    });
    if let Some(bic) = bic {
        match Bic::parse(bic) {
            Ok(bic) => party.bic = Some(bic),
            Err(_) => {
                recorder.report(DiagnosticKind::InvalidAccount, Some(line), format!("{PATH}/RltdAgts/{}", side.agent))
            }
        }
    }
    (party != Party::default()).then_some(party)
}

/// `RmtInf/Ustrd` (every one), `RmtInf/Strd/CdtrRefInf/Ref` and `Purp/Cd`.
fn remittance(node: &Node, recorder: &mut Recorder) -> Remittance {
    let information = node.child("RmtInf");
    if let Some(information) = information {
        report_unknown(information, REMITTANCE, &format!("{PATH}/RmtInf"), recorder);
    }
    Remittance {
        unstructured: information
            .map(|information| information.children("Ustrd").filter_map(Node::value).map(str::to_owned).collect())
            .unwrap_or_default(),
        creditor_reference: information
            .and_then(|information| {
                information.children("Strd").find_map(|structured| structured.value_at(&["CdtrRefInf", "Ref"]))
            })
            .map(str::to_owned),
        purpose_code: node.value_at(&["Purp", "Cd"]).map(str::to_owned),
    }
}

/// The charges: their total (`TtlChrgsAndTaxAmt`), or the sum of their
/// records where the total is missing ([DK 7.1.8.3]). Positive.
fn charges(node: &Node) -> Option<Amount> {
    if let Some(total) = node.child("TtlChrgsAndTaxAmt") {
        return values::amount(total);
    }
    let mut records = node.children("Rcrd").filter_map(|record| record.child("Amt")).map(values::amount);
    let first = records.next()??;
    records.try_fold(first, |sum, amount| {
        let amount = amount?;
        (amount.currency == sum.currency).then_some(())?;
        Some(Amount { value: sum.value.checked_add(amount.value)?, currency: sum.currency })
    })
}
