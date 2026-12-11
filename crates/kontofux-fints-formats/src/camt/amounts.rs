//! The amounts behind an amount: `AmtDtls` ([DK 7.1.7.2]), `Chrgs`
//! ([DK 7.1.8.3]) and `Intrst` ([DK 7.1.7.3], [DK 7.1.5]). An entry and a
//! transaction have the same elements.

use super::values::{self, code_or_term, number, read, text};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{
    AmountDetails, AmountKind, Charge, ChargeBearer, ExchangeRate, Interest, InterestRate, NamedAmount, Tax,
};
use crate::types::{Amount, Currency};
use crate::xml::Node;

/// `AmtDtls` of the element `parent`, which is at `path`.
pub(super) fn amount_details(parent: &Node, path: &str, recorder: &mut Recorder) -> Option<AmountDetails> {
    let node = parent.child("AmtDtls")?;
    let path = format!("{path}/AmtDtls");
    let mut details = AmountDetails::default();
    for (name, kind) in [
        ("InstdAmt", AmountKind::Instructed),
        ("TxAmt", AmountKind::Settlement),
        ("CntrValAmt", AmountKind::CounterValue),
        ("AnncdPstngAmt", AmountKind::Announced),
        ("PrtryAmt", AmountKind::Proprietary),
    ] {
        for element in node.children(name) {
            let amount = element.child("Amt").and_then(values::amount);
            details.exchange_rates.extend(exchange_rate(element, kind, &format!("{path}/{name}"), recorder));
            match kind {
                AmountKind::Instructed => details.instructed = amount,
                AmountKind::Settlement => details.settlement = amount,
                AmountKind::CounterValue => details.counter_value = amount,
                AmountKind::Announced => details.announced = amount,
                AmountKind::Proprietary => {
                    let name = text(element, &["Tp"]).unwrap_or_default();
                    details.proprietary.extend(amount.map(|amount| NamedAmount { name, amount }));
                }
            }
        }
    }
    Some(details)
}

/// `CcyXchg`: of use only with its source currency and its rate.
fn exchange_rate(parent: &Node, kind: AmountKind, path: &str, recorder: &mut Recorder) -> Option<ExchangeRate> {
    let node = parent.child("CcyXchg")?;
    let currency = |name: &str| node.value_at(&[name]).and_then(|code| Currency::new(code).ok());
    let rate = node.child("XchgRate").and_then(number).filter(|rate| !rate.is_negative());
    let Some((source, rate)) = currency("SrcCcy").zip(rate) else {
        recorder.report(DiagnosticKind::InvalidAmount, Some(node.line), format!("{path}/CcyXchg"));
        return None;
    };
    Some(ExchangeRate {
        kind,
        source,
        target: currency("TrgtCcy"),
        unit: currency("UnitCcy"),
        rate,
        contract: text(node, &["CtrctId"]),
        quoted: read(node, "QtnDt", values::date_time, (DiagnosticKind::InvalidDate, path), recorder),
    })
}

/// The charges of the element `parent`, which is at `path`: their total,
/// and the records. Version 08 has one `Chrgs` with a `Rcrd` each, version
/// 02 one `Chrgs` each, which is the record itself. The total is the one
/// stated (`TtlChrgsAndTaxAmt`) or else the sum of the records ([DK
/// 7.1.8.3]), if they have one currency and one direction.
pub(super) fn charges(parent: &Node, path: &str, recorder: &mut Recorder) -> (Option<Amount>, Vec<Charge>) {
    let path = format!("{path}/Chrgs");
    let stated = parent.children("Chrgs").find_map(|charges| charges.child("TtlChrgsAndTaxAmt"));
    let mut records = Vec::new();
    let mut complete = true;
    for charges in parent.children("Chrgs") {
        let itself = charges.child("Amt").is_some().then_some(charges);
        for record in charges.children("Rcrd").chain(itself) {
            match charge(record, &path, recorder) {
                Some(charge) => records.push(charge),
                None => {
                    recorder.report(DiagnosticKind::InvalidAmount, Some(record.line), format!("{path}/Amt"));
                    complete = false;
                }
            }
        }
    }
    let total = match stated {
        Some(stated) => values::amount(stated),
        None if complete => sum(&records),
        None => None,
    };
    (total, records)
}

fn charge(node: &Node, path: &str, recorder: &mut Recorder) -> Option<Charge> {
    let bearer = node.value_at(&["Br"]).map(|code| match code {
        "CRED" => ChargeBearer::Creditor,
        "DEBT" => ChargeBearer::Debtor,
        "SHAR" => ChargeBearer::Shared,
        "SLEV" => ChargeBearer::ServiceLevel,
        _ => {
            recorder.report(DiagnosticKind::UnknownCode, Some(node.line), format!("{path}/Br"));
            ChargeBearer::Other
        }
    });
    let agent = node.child("Agt").or_else(|| node.child("Pty")).and_then(|agent| agent.child("FinInstnId"));
    Some(Charge {
        amount: node.child("Amt").and_then(values::amount)?,
        credit: credit(node),
        included: node.value_at(&["ChrgInclInd"]).and_then(boolean),
        code: text(node, &["Tp", "Cd"]),
        name: text(node, &["Tp", "Prtry", "Id"]),
        rate: node.child("Rate").and_then(number),
        bearer,
        agent: agent.and_then(|agent| agent.value_at_any(&[&["Nm"], &["BICFI"], &["BIC"]])).map(str::to_owned),
        tax: tax(node),
    })
}

/// The sum of the charges; `None` without any, for different currencies,
/// for charges debited beside others credited, or on overflow.
fn sum(records: &[Charge]) -> Option<Amount> {
    let (first, others) = records.split_first()?;
    others.iter().try_fold(first.amount, |total, record| {
        (record.credit.unwrap_or(false) == first.credit.unwrap_or(false)).then_some(())?;
        total.checked_add(&record.amount)
    })
}

/// `CdtDbtInd` as "is it a credit".
pub(super) fn credit(node: &Node) -> Option<bool> {
    Some(!values::debit(node.value_at(&["CdtDbtInd"])?)?)
}

/// An XML boolean.
pub(super) fn boolean(text: &str) -> Option<bool> {
    match text {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// `Tax` (`TaxCharges2`).
fn tax(parent: &Node) -> Option<Box<Tax>> {
    let node = parent.child("Tax")?;
    Some(Box::new(Tax {
        kind: text(node, &["Id"]),
        rate: node.child("Rate").and_then(number),
        amount: node.child("Amt").and_then(values::amount),
    }))
}

/// The interest of an entry or a transaction: the total
/// (`TtlIntrstAndTaxAmt`, version 08), and the records (`Rcrd`; in version
/// 02 each `Intrst`).
pub(super) fn interest(parent: &Node, path: &str, recorder: &mut Recorder) -> (Option<Amount>, Vec<Interest>) {
    let total = parent.children("Intrst").find_map(|interest| interest.child("TtlIntrstAndTaxAmt"));
    let records = parent
        .children("Intrst")
        .flat_map(|interest| interest.children("Rcrd").chain(interest.child("Amt").is_some().then_some(interest)))
        .map(|record| interest_record(record, &format!("{path}/Intrst"), recorder))
        .collect();
    (total.and_then(values::amount), records)
}

/// One interest record; the interest of an account (`Stmt/Intrst`) is one
/// without an amount.
pub(super) fn interest_record(node: &Node, path: &str, recorder: &mut Recorder) -> Interest {
    let amount = read(node, "Amt", values::amount, (DiagnosticKind::InvalidAmount, path), recorder);
    let debit = node.value_at(&["CdtDbtInd"]).and_then(values::debit).unwrap_or(false);
    Interest {
        amount: amount.and_then(|amount| values::signed(amount, debit)),
        code: code_or_term(node, "Tp"),
        rates: node.children("Rate").map(interest_rate).collect(),
        period: read(node, "FrToDt", values::time_range, (DiagnosticKind::InvalidDate, path), recorder),
        reason: text(node, &["Rsn"]),
        tax: tax(node),
    }
}

/// `Rate`: the rate and the range of balances it applies to
/// (`VldtyRg`: from, to, both, or exactly one amount).
fn interest_rate(node: &Node) -> InterestRate {
    let range = node.child("VldtyRg");
    let currency = range.and_then(|range| range.value_at(&["Ccy"])).and_then(|code| Currency::new(code).ok());
    let amount = |paths: &[&[&str]]| {
        let value = range?.child("Amt")?.value_at_any(paths)?;
        let value = crate::types::Decimal::parse(value).ok().filter(|value| !value.is_negative())?;
        Some(Amount { value, currency: currency? })
    };
    InterestRate {
        percent: node.at(&["Tp", "Pctg"]).and_then(number),
        text: text(node, &["Tp", "Othr"]),
        from: amount(&[&["FrAmt", "BdryAmt"], &["FrToAmt", "FrAmt", "BdryAmt"], &["EQAmt"]]),
        to: amount(&[&["ToAmt", "BdryAmt"], &["FrToAmt", "ToAmt", "BdryAmt"], &["EQAmt"]]),
        credit: range.and_then(credit),
    }
}
