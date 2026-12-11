//! The lower level of an entry: one `NtryDtls/TxDtls` as
//! [`TransactionDetails`] ([DK 7.1.7]).

use super::amounts;
use super::parties::{self, Side};
use super::remittance::remittance;
use super::values::{self, REFERENCES, TRANSACTION, code_or_term, read, text, texts};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{
    Card, MoreDetails, MoreReferences, NOT_PROVIDED, OtherReference, References, ReturnDetails, TransactionDates,
    TransactionDetails, boxed, cheque_number, mask,
};
use crate::types::{Amount, Iban};
use crate::xml::{Node, report_unknown};

/// Where the diagnostics of a transaction point.
pub(super) const PATH: &str = "Ntry/NtryDtls/TxDtls";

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
    let sides = parties::sides(node, side, booking.own, recorder);
    let amounts = amounts::amount_details(node, PATH, recorder);
    let (charges, charge_records) = amounts::charges(node, PATH, recorder);
    let (interest_total, interest) = amounts::interest(node, PATH, recorder);
    TransactionDetails {
        amount: amount(node, debit, recorder),
        code,
        references: references(node, recorder),
        counterparty: sides.counterparty,
        remittance: remittance(node, recorder),
        return_reason: node.child("RtrInf").and_then(|returned| code_or_term(returned, "Rsn")),
        original_amount: amounts.as_ref().and_then(|amounts| amounts.instructed),
        settlement_amount: amounts.as_ref().and_then(|amounts| amounts.settlement),
        charges,
        more: boxed(MoreDetails {
            amounts: amounts.filter(|amounts| amounts.exceeds_the_common_two()).map(Box::new),
            charge_records,
            interest,
            interest_total,
            dates: dates(node, recorder),
            card: card(node, PATH, recorder),
            returned: return_details(node),
            own_party: sides.own.map(Box::new),
            initiating_party: parties::initiating(node).map(Box::new),
            local_instrument: code_or_term(node, "LclInstrm"),
            additional_information: text(node, &["AddtlTxInf"]),
            other_fields: Vec::new(),
        }),
    }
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

/// `Refs` ([DK 7.1.7.1]), with the identifications of the parties that are
/// references in the model.
fn references(node: &Node, recorder: &mut Recorder) -> References {
    let refs = node.child("Refs");
    if let Some(refs) = refs {
        report_unknown(refs, REFERENCES, &format!("{PATH}/Refs"), recorder);
    }
    let value = |name: &str| refs.and_then(|refs| text(refs, &[name]));
    let parties = node.child("RltdPties");
    let end_to_end_id = value("EndToEndId").filter(|id| id != NOT_PROVIDED);
    let proprietary = refs.into_iter().flat_map(|refs| refs.children("Prtry")).filter_map(|reference| {
        let name = text(reference, &["Tp"]).unwrap_or_default();
        Some(OtherReference { name, value: text(reference, &["Ref"])? })
    });
    let securities = ["AcctOwnrTxId", "AcctSvcrTxId", "MktInfrstrctrTxId", "PrcgId"];
    let securities = securities.iter().filter_map(|name| {
        let value = value(name)?;
        Some(OtherReference { name: (*name).to_owned(), value })
    });
    let more = MoreReferences {
        message_id: value("MsgId").filter(|id| id != NOT_PROVIDED),
        transaction_id: value("TxId"),
        uetr: value("UETR"),
        cheque_number: value("ChqNb").or_else(|| end_to_end_id.as_deref().and_then(cheque_number).map(str::to_owned)),
        clearing_system: value("ClrSysRef"),
        originator_id: parties.and_then(|parties| identification(parties, "Dbtr", None)),
        others: proprietary.chain(securities).collect(),
    };
    References {
        end_to_end_id,
        mandate_id: value("MndtId"),
        creditor_id: parties.and_then(|parties| identification(parties, "Cdtr", Some("SEPA"))),
        payment_information_id: value("PmtInfId"),
        instruction_id: value("InstrId"),
        customer: None,
        bank: value("AcctSvcrRef"),
        more: boxed(more),
    }
}

/// The first identification of `party` (`Id/PrvtId/Othr` or
/// `Id/OrgId/Othr`), of the scheme `scheme` if given. The creditor
/// identifier is the creditor's of the scheme `SEPA` ([DK 7.1.7.4]).
fn identification(parties: &Node, party: &str, scheme: Option<&str>) -> Option<String> {
    let containers: [&[&str]; 4] = [
        &[party, "Pty", "Id", "PrvtId"],
        &[party, "Id", "PrvtId"],
        &[party, "Pty", "Id", "OrgId"],
        &[party, "Id", "OrgId"],
    ];
    containers.iter().filter_map(|path| parties.at(path)).flat_map(|id| id.children("Othr")).find_map(|other| {
        let named = other.value_at_any(&[&["SchmeNm", "Prtry"], &["SchmeNm", "Cd"]]);
        (scheme.is_none() || scheme == named).then(|| text(other, &["Id"])).flatten()
    })
}

/// `RltdDts` ([DK 7.1.7.7]).
fn dates(node: &Node, recorder: &mut Recorder) -> Option<Box<TransactionDates>> {
    let node = node.child("RltdDts")?;
    let path = format!("{PATH}/RltdDts");
    let at = (DiagnosticKind::InvalidDate, path.as_str());
    let dates = TransactionDates {
        transaction: read(node, "TxDtTm", values::date_time, at, recorder),
        accepted: read(node, "AccptncDtTm", values::date_time, at, recorder),
        interbank_settlement: read(node, "IntrBkSttlmDt", values::day, at, recorder),
        trade: read(node, "TradDt", values::day, at, recorder),
        contractual_settlement: read(node, "TradActvtyCtrctlSttlmDt", values::day, at, recorder),
        start: read(node, "StartDt", values::day, at, recorder),
        end: read(node, "EndDt", values::day, at, recorder),
    };
    boxed(dates)
}

/// `CardTx` of the element `parent`, which is at `path` ([DK 7.1.7.14]).
/// The number of the card is masked here, before it is kept anywhere.
pub(super) fn card(parent: &Node, path: &str, recorder: &mut Recorder) -> Option<Box<Card>> {
    let node = parent.child("CardTx")?;
    let payment = node.at(&["Tx", "Indv", "TxId"]);
    let at = format!("{path}/CardTx/Tx/Indv/TxId");
    let card = Card {
        number: node.value_at(&["Card", "PlainCardData", "PAN"]).map(mask),
        sequence_number: text(node, &["Card", "PlainCardData", "CardSeqNb"]),
        brand: text(node, &["Card", "CardBrnd", "Id"]),
        terminal_id: text(node, &["POI", "Id", "Id"]),
        terminal_name: node.value_at_any(&[&["POI", "Id", "ShrtNm"], &["POI", "SysNm"]]).map(str::to_owned),
        paid_at: payment
            .and_then(|id| read(id, "TxDtTm", values::date_time, (DiagnosticKind::InvalidDate, &at), recorder)),
        reference: payment.and_then(|id| text(id, &["TxRef"])),
    };
    boxed(card)
}

/// What `RtrInf` says besides the reason ([DK 7.1.7.12]).
fn return_details(node: &Node) -> Option<Box<ReturnDetails>> {
    let node = node.child("RtrInf")?;
    let details = ReturnDetails {
        information: texts(node, "AddtlInf"),
        original_code: node.child("OrgnlBkTxCd").map(|code| values::transaction_code(Some(code))),
        originator: text(node, &["Orgtr", "Nm"]),
    };
    boxed(details)
}
