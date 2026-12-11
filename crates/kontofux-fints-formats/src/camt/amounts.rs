//! The amounts behind an amount: `AmtDtls` ([DK 7.1.7.2]), `Chrgs`
//! ([DK 7.1.8.3]) and `Intrst` ([DK 7.1.7.3], [DK 7.1.5]). An entry and a
//! transaction have the same elements.

use super::values::{self, code_or_term, number, read, read_element, text};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{
    AmountDetails, AmountKind, Charge, ChargeBearer, ExchangeRate, Interest, InterestRate, NamedAmount, Tax, boxed,
};
use crate::types::{Amount, Currency, Decimal};
use crate::xml::Node;

/// What an amount or a rate that is not one is reported as.
const INVALID: DiagnosticKind = DiagnosticKind::InvalidAmount;

/// `AmtDtls` of the element `parent`, which is at `path`; `None` where it
/// says nothing.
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
            let path = format!("{path}/{name}");
            let amount = read(element, "Amt", values::amount, (INVALID, &path), recorder);
            details.exchange_rates.extend(exchange_rate(element, kind, &path, recorder));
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
    (details != AmountDetails::default()).then_some(details)
}

/// `CcyXchg`: of use only with its source currency and its rate.
fn exchange_rate(parent: &Node, kind: AmountKind, path: &str, recorder: &mut Recorder) -> Option<ExchangeRate> {
    let node = parent.child("CcyXchg")?;
    let currency = |node: &Node| Currency::new(node.value()?).ok();
    let rate = node.child("XchgRate").and_then(number).filter(|rate| !rate.is_negative());
    let Some((source, rate)) = node.child("SrcCcy").and_then(currency).zip(rate) else {
        recorder.report(INVALID, Some(node.line), format!("{path}/CcyXchg"));
        return None;
    };
    let at = (DiagnosticKind::UnknownCode, path);
    Some(ExchangeRate {
        kind,
        source,
        target: read(node, "TrgtCcy", currency, at, recorder),
        unit: read(node, "UnitCcy", currency, at, recorder),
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
                    recorder.report(INVALID, Some(record.line), format!("{path}/Amt"));
                    complete = false;
                }
            }
        }
    }
    let total = match stated {
        Some(stated) => read_element(stated, values::amount, (INVALID, &path), recorder),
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
        rate: read(node, "Rate", number, (INVALID, path), recorder),
        bearer,
        agent: agent.and_then(|agent| agent.value_at_any(&[&["Nm"], &["BICFI"], &["BIC"]])).map(str::to_owned),
        tax: tax(node, path, recorder),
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
fn tax(parent: &Node, path: &str, recorder: &mut Recorder) -> Option<Box<Tax>> {
    let node = parent.child("Tax")?;
    let path = format!("{path}/Tax");
    boxed(Tax {
        kind: text(node, &["Id"]),
        rate: read(node, "Rate", number, (INVALID, &path), recorder),
        amount: read(node, "Amt", values::amount, (INVALID, &path), recorder),
    })
}

/// The interest of an entry or a transaction: the total
/// (`TtlIntrstAndTaxAmt`, version 08), and the records (`Rcrd`; in version
/// 02 each `Intrst`).
pub(super) fn interest(parent: &Node, path: &str, recorder: &mut Recorder) -> (Option<Amount>, Vec<Interest>) {
    let path = format!("{path}/Intrst");
    let total = parent.children("Intrst").find_map(|interest| interest.child("TtlIntrstAndTaxAmt"));
    let total = total.and_then(|total| read_element(total, values::amount, (INVALID, &path), recorder));
    let records = parent
        .children("Intrst")
        .flat_map(|interest| interest.children("Rcrd").chain(interest.child("Amt").is_some().then_some(interest)))
        .filter_map(|record| interest_record(record, &path, recorder))
        .collect();
    (total, records)
}

/// One interest record; the interest of an account (`Stmt/Intrst`) is one
/// without an amount. `None` where it says nothing.
pub(super) fn interest_record(node: &Node, path: &str, recorder: &mut Recorder) -> Option<Interest> {
    let amount = read(node, "Amt", values::amount, (INVALID, path), recorder);
    let debit = node.value_at(&["CdtDbtInd"]).and_then(values::debit).unwrap_or(false);
    let interest = Interest {
        amount: amount.and_then(|amount| values::signed(amount, debit)),
        code: code_or_term(node, "Tp"),
        rates: node.children("Rate").filter_map(|rate| interest_rate(rate, path, recorder)).collect(),
        period: read(node, "FrToDt", values::time_range, (DiagnosticKind::InvalidDate, path), recorder),
        reason: text(node, &["Rsn"]),
        tax: tax(node, path, recorder),
    };
    (interest != Interest::default()).then_some(interest)
}

/// `Rate`: the rate and the range of balances it applies to
/// (`VldtyRg`: from, to, both, or exactly one amount). `None` where it says
/// nothing.
fn interest_rate(node: &Node, path: &str, recorder: &mut Recorder) -> Option<InterestRate> {
    let path = format!("{path}/Rate");
    let percent =
        node.child("Tp").and_then(|kind| read(kind, "Pctg", number, (INVALID, &format!("{path}/Tp")), recorder));
    let range = node.child("VldtyRg");
    let currency = range.and_then(|range| range.value_at(&["Ccy"])).and_then(|code| Currency::new(code).ok());
    let mut amount = |paths: &[&[&str]]| {
        let range = range?;
        let value = range.child("Amt")?.value_at_any(paths)?;
        let value = Decimal::parse(value).ok().filter(|value| !value.is_negative());
        let amount = value.zip(currency).map(|(value, currency)| Amount { value, currency });
        if amount.is_none() {
            recorder.report(INVALID, Some(range.line), format!("{path}/VldtyRg"));
        }
        amount
    };
    let rate = InterestRate {
        percent,
        text: text(node, &["Tp", "Othr"]),
        from: amount(&[&["FrAmt", "BdryAmt"], &["FrToAmt", "FrAmt", "BdryAmt"], &["EQAmt"]]),
        to: amount(&[&["ToAmt", "BdryAmt"], &["FrToAmt", "ToAmt", "BdryAmt"], &["EQAmt"]]),
        credit: range.and_then(credit),
    };
    (rate != InterestRate::default()).then_some(rate)
}
