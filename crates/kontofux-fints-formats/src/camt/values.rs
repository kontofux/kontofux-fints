//! The values camt documents are made of: amounts with their currency and
//! indicator, dates, bank transaction codes, and the element names of the
//! schemas.

use crate::model::TransactionCode;
use crate::types::{Amount, Currency, Date, Decimal};
use crate::xml::Node;

/// The children of `Stmt` (camt.053), `Rpt` (camt.052) and `Ntfctn`
/// (camt.054) in versions 02 and 08 (`AccountStatement2`,
/// `AccountStatement9`, `AccountReport11`, `AccountReport25`,
/// `AccountNotification2`, `AccountNotification17`).
pub(super) const STATEMENT: &[&str] = &[
    "Id",
    "StmtPgntn",
    "RptPgntn",
    "NtfctnPgntn",
    "ElctrncSeqNb",
    "RptgSeq",
    "LglSeqNb",
    "CreDtTm",
    "FrToDt",
    "CpyDplctInd",
    "RptgSrc",
    "Acct",
    "RltdAcct",
    "Intrst",
    "Bal",
    "TxsSummry",
    "Ntry",
    "AddtlStmtInf",
    "AddtlRptInf",
    "AddtlNtfctnInf",
];

/// The children of `Bal` (`CashBalance3`, `CashBalance8`).
pub(super) const BALANCE: &[&str] = &["Tp", "CdtLine", "Amt", "CdtDbtInd", "Dt", "Avlbty"];

/// The children of `Ntry` (`ReportEntry2`, `ReportEntry10`).
pub(super) const ENTRY: &[&str] = &[
    "NtryRef",
    "Amt",
    "CdtDbtInd",
    "RvslInd",
    "Sts",
    "BookgDt",
    "ValDt",
    "AcctSvcrRef",
    "Avlbty",
    "BkTxCd",
    "ComssnWvrInd",
    "AddtlInfInd",
    "AmtDtls",
    "Chrgs",
    "TechInptChanl",
    "Intrst",
    "CardTx",
    "NtryDtls",
    "AddtlNtryInf",
];

/// The children of `NtryDtls` (`EntryDetails1`, `EntryDetails9`).
pub(super) const ENTRY_DETAILS: &[&str] = &["Btch", "TxDtls"];

/// The children of `TxDtls` (`EntryTransaction2`, `EntryTransaction10`).
pub(super) const TRANSACTION: &[&str] = &[
    "Refs",
    "Amt",
    "CdtDbtInd",
    "AmtDtls",
    "Avlbty",
    "BkTxCd",
    "Chrgs",
    "Intrst",
    "RltdPties",
    "RltdAgts",
    "LclInstrm",
    "Purp",
    "RltdRmtInf",
    "RmtInf",
    "RltdDts",
    "RltdPric",
    "RltdQties",
    "FinInstrmId",
    "Tax",
    "RtrInf",
    "CorpActn",
    "SfkpgAcct",
    "CshDpst",
    "CardTx",
    "AddtlTxInf",
    "SplmtryData",
];

/// The children of `Refs` (`TransactionReferences2`, `TransactionReferences6`).
pub(super) const REFERENCES: &[&str] = &[
    "MsgId",
    "AcctSvcrRef",
    "PmtInfId",
    "InstrId",
    "EndToEndId",
    "UETR",
    "TxId",
    "MndtId",
    "ChqNb",
    "ClrSysRef",
    "AcctOwnrTxId",
    "AcctSvcrTxId",
    "MktInfrstrctrTxId",
    "PrcgId",
    "Prtry",
];

/// The children of `RltdPties` (`TransactionParties2`, `TransactionParties6`).
pub(super) const PARTIES: &[&str] =
    &["InitgPty", "Dbtr", "DbtrAcct", "UltmtDbtr", "Cdtr", "CdtrAcct", "UltmtCdtr", "TradgPty", "Prtry"];

/// The children of `RmtInf` (`RemittanceInformation5`, `RemittanceInformation16`).
pub(super) const REMITTANCE: &[&str] = &["Ustrd", "Strd"];

/// Whether a credit/debit indicator says debit: `DBIT` or `CRDT`.
pub(super) fn debit(indicator: &str) -> Option<bool> {
    match indicator {
        "DBIT" => Some(true),
        "CRDT" => Some(false),
        _ => None,
    }
}

/// An amount element (`ActiveOrHistoricCurrencyAndAmount`): a decimal
/// number with a point, not negative, and its currency in the attribute
/// `Ccy`.
pub(crate) fn amount(node: &Node) -> Option<Amount> {
    let text = node.value()?;
    if !text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.') {
        return None;
    }
    let value = Decimal::parse(text).ok()?;
    let currency = Currency::new(node.attribute("Ccy")?).ok()?;
    Some(Amount { value, currency })
}

/// `amount` with the sign of a debit where `debit` says so.
pub(super) fn signed(amount: Amount, debit: bool) -> Option<Amount> {
    let value = if debit { amount.value.negated() } else { amount.value };
    Some(Amount { value, currency: amount.currency })
}

/// A date (`ISODate`, `YYYY-MM-DD`, with or without a zone) or the day of
/// a date and time (`ISODateTime`) as written, without converting it to
/// another zone.
pub(crate) fn iso_date(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    let shaped = bytes.get(4) == Some(&b'-')
        && bytes.get(7) == Some(&b'-')
        && matches!(bytes.get(10), None | Some(b'T' | b'Z' | b'+' | b'-'))
        && [0..4, 5..7, 8..10]
            .into_iter()
            .all(|range| bytes.get(range).is_some_and(|part| part.iter().all(u8::is_ascii_digit)));
    if !shaped {
        return None;
    }
    Date::new(text.get(..4)?.parse().ok()?, text.get(5..7)?.parse().ok()?, text.get(8..10)?.parse().ok()?).ok()
}

/// A date of the choice `DateAndDateTime2Choice`: `Dt` or `DtTm`.
pub(super) fn date_choice(node: &Node) -> Option<Date> {
    iso_date(node.value_at_any(&[&["Dt"], &["DtTm"]])?)
}

/// A bank transaction code (`BkTxCd`): the ISO code of `Domn`, and the
/// proprietary code with, where it has the German composite form, its
/// parts.
pub(super) fn transaction_code(node: Option<&Node>) -> TransactionCode {
    let mut code = TransactionCode::default();
    let Some(node) = node else { return code };
    code.domain = node.value_at(&["Domn", "Cd"]).map(str::to_owned);
    code.family = node.value_at(&["Domn", "Fmly", "Cd"]).map(str::to_owned);
    code.sub_family = node.value_at(&["Domn", "Fmly", "SubFmlyCd"]).map(str::to_owned);
    if let Some(proprietary) = node.value_at(&["Prtry", "Cd"]) {
        composite(proprietary, &mut code);
        code.proprietary = Some(proprietary.to_owned());
    }
    code
}

/// The composite proprietary code of German banks, "SWIFT transaction
/// code + GVC + prima nota + text key supplement" ([DK 7.1.8.5.2], for
/// example `NRTI+109+9002/405+901`): fills the SWIFT code, the business
/// transaction code, the prima nota and the text key extension of `code`.
/// A code of another form is left as the bank sent it.
fn composite(proprietary: &str, code: &mut TransactionCode) {
    let mut parts = proprietary.split('+');
    let swift = parts.next().filter(|swift| swift.len() == 4 && swift.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    let gvc = parts.next().filter(|gvc| gvc.len() == 3).and_then(|gvc| gvc.parse().ok());
    let (Some(swift), Some(gvc)) = (swift, gvc) else { return };
    code.swift = Some(swift.to_owned());
    code.gvc = Some(gvc);
    code.prima_nota = parts.next().filter(|part| !part.is_empty()).map(str::to_owned);
    code.text_key_extension = parts.next().filter(|key| key.len() == 3).and_then(|key| key.parse().ok());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount_node(text: &str, currency: Option<&str>) -> Node {
        let attributes = currency.map(|currency| ("Ccy".to_owned(), currency.to_owned())).into_iter().collect();
        Node { name: "Amt".to_owned(), text: text.to_owned(), attributes, ..Node::default() }
    }

    #[test]
    fn amounts_have_a_point_no_sign_and_a_currency() {
        let cents =
            |text: &str| amount(&amount_node(text, Some("EUR"))).and_then(|money| money.value.to_minor_units(2));
        assert_eq!((cents("155.34"), cents("3"), cents("0.5")), (Some(15_534), Some(300), Some(50)));
        for invalid in ["", "-1.00", "+1.00", "1,00", "1.0.0", "1e3"] {
            assert_eq!(amount(&amount_node(invalid, Some("EUR"))), None, "{invalid}");
        }
        assert_eq!(amount(&amount_node("1.00", None)), None);
        assert_eq!(amount(&amount_node("1.00", Some("eur"))), None);
    }

    #[test]
    fn dates_are_the_day_as_written() {
        let day = |year, month, day| Date::new(year, month, day).ok();
        assert_eq!(iso_date("2026-11-18"), day(2026, 11, 18));
        assert_eq!(iso_date("2026-11-18T00:30:00+01:00"), day(2026, 11, 18));
        assert_eq!(iso_date("2026-11-18+01:00"), day(2026, 11, 18));
        for invalid in ["2026-11-31", "2026-11-1", "26-11-18", "2026/11/18", "2026-11-18 ", "", "２０２６-11-18"] {
            assert_eq!(iso_date(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn the_composite_code_is_split_into_its_parts() {
        let mut code = TransactionCode::default();
        composite("NRTI+109+9002/405+901", &mut code);
        assert_eq!((code.swift.as_deref(), code.gvc, code.text_key_extension), (Some("NRTI"), Some(109), Some(901)));
        assert_eq!(code.prima_nota.as_deref(), Some("9002/405"));
        let mut code = TransactionCode::default();
        composite("NMSC+191", &mut code);
        assert_eq!((code.swift.as_deref(), code.gvc, code.prima_nota), (Some("NMSC"), Some(191), None));
        for other in ["Gutschrift", "NTRF+16", "NTRF", "N+166+1"] {
            let mut code = TransactionCode::default();
            composite(other, &mut code);
            assert_eq!(code, TransactionCode::default(), "{other}");
        }
    }
}
