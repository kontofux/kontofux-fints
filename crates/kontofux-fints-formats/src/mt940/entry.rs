//! One entry of an MT940 or MT942: field `:61:` with the `:86:` that
//! follows it, mapped onto the two levels of the model (one
//! [`TransactionDetails`] per entry).

use super::field61::{Field61, further_information};
use super::field86::{Field86, Structured};
use super::keywords::{Keyword, Segments, counterparty_initiated};
use super::values;
use crate::model::{
    Entry, EntryStatus, MoreDetails, MoreReferences, NOT_PROVIDED, Party, References, Remittance, TransactionCode,
    TransactionDetails, boxed, cheque_number,
};
use crate::types::{Amount, Currency, Date};

/// The entry of `field61` and its `field86`, in `currency`.
pub(super) fn entry(
    field61: Field61,
    field86: Option<Field86>,
    currency: Currency,
    status: EntryStatus,
    statement_date: Option<Date>,
) -> Entry {
    let mut code = TransactionCode { swift: field61.swift.clone(), ..TransactionCode::default() };
    let mut details = TransactionDetails {
        code: code.clone(),
        references: References { customer: field61.customer_reference.clone(), ..References::default() },
        original_amount: field61.original_amount,
        charges: field61.charges,
        ..TransactionDetails::default()
    };
    // The booking text describes the booking: the entry's code has it.
    code.swift = None;
    let mut more = MoreDetails { additional_information: field61.further.clone(), ..MoreDetails::default() };
    match field86 {
        Some(Field86::Structured(structured)) => {
            code.booking_text = structured.booking_text.clone();
            structure(&mut details, &mut more, *structured, &field61, currency);
        }
        Some(Field86::Unstructured(lines)) => details.remittance.unstructured = lines,
        None => {}
    }
    amounts_in_text(&mut details);
    details.more = boxed(more);
    Entry {
        status,
        booking_date: field61.booking_date,
        value_date: field61.value_date,
        amount: Amount { value: field61.amount, currency },
        reversal: field61.reversal,
        reference: None,
        bank_reference: field61.bank_reference,
        code,
        batch: None,
        statement_date,
        transactions: vec![details],
        more: None,
    }
}

/// `/OCMT/` and `/CHGS/` in the description fields of `:86:`, where banks
/// put them if they are not in `:61:` ([DK 8.2.4] footnote 51). The text
/// stays what it is.
fn amounts_in_text(details: &mut TransactionDetails) {
    for text in &details.remittance.unstructured {
        if text.starts_with("/OCMT/") || text.starts_with("/CHGS/") {
            let further = further_information(text);
            details.original_amount = details.original_amount.or(further.original);
            details.charges = details.charges.or(further.charges);
        }
    }
}

/// Fills `details` and `more` from a structured field `:86:` of an entry in
/// `currency`.
fn structure(
    details: &mut TransactionDetails,
    more: &mut MoreDetails,
    mut structured: Structured,
    field61: &Field61,
    currency: Currency,
) {
    // [DK 8.2.4]: the two amounts of a return stand here "optionally in
    // addition to" `:61:`, which has them as /OCMT/ and /CHGS/ ([DK
    // 8.2.2]).
    for (keyword, amount) in [(Keyword::Oamt, &mut details.original_amount), (Keyword::Coam, &mut details.charges)] {
        let Some(value) = structured.remittance.first(keyword).map(str::to_owned) else { continue };
        let stated = keyword_amount(&value, currency);
        *amount = amount.or(stated);
        let same = amount.zip(stated).is_some_and(|(amount, stated)| {
            amount.currency == stated.currency && amount.value.normalized() == stated.value.normalized()
        });
        if !same {
            structured.keep(keyword.name(), &value);
        }
    }
    let Structured { gvc, prima_nota, text_key_extension, mut counterparty, remittance, others, .. } = structured;
    more.other_fields = others;
    details.code.gvc = gvc;
    details.code.text_key_extension = text_key_extension;
    details.code.prima_nota = prima_nota;
    references(&mut details.references, &remittance);
    details.remittance = Remittance {
        unstructured: remittance
            .items
            .iter()
            .filter(|(keyword, _)| matches!(keyword, None | Some(Keyword::Svwz)))
            .map(|(_, text)| text.clone())
            .collect(),
        purpose_code: remittance.first(Keyword::Purp).map(str::to_owned),
        ..Remittance::default()
    };
    let direct_debit = remittance.first(Keyword::Mref).is_some() || remittance.first(Keyword::Cred).is_some();
    let credit = !field61.amount.is_negative();
    let (theirs, own) = if counterparty_initiated(credit, field61.reversal, gvc, direct_debit) {
        (Keyword::Abwa, Keyword::Abwe)
    } else {
        (Keyword::Abwe, Keyword::Abwa)
    };
    counterparty.ultimate_name = remittance.first(theirs).map(str::to_owned);
    let own = remittance.first(own).map(str::to_owned);
    more.own_party = own.map(|name| Box::new(Party { ultimate_name: Some(name), ..Party::default() }));
    details.counterparty = (counterparty != Party::default()).then_some(counterparty);
}

/// The value of `OAMT+` or `COAM+`: an amount with a decimal comma, in the
/// currency before it or else in `currency`, that of the account. The
/// agreement gives no format for it.
fn keyword_amount(text: &str, currency: Currency) -> Option<Amount> {
    if let Some(named) = text.get(..3).and_then(|code| Currency::new(code).ok()) {
        let value = text.get(3..)?.trim_start();
        return values::money(&format!("{}{value}", named.as_str()));
    }
    values::money(&format!("{}{text}", currency.as_str()))
}

/// The references the keywords carry.
fn references(references: &mut References, remittance: &Segments) {
    let value = |keyword| remittance.first(keyword).map(str::to_owned);
    references.end_to_end_id = value(Keyword::Eref).filter(|reference| reference != NOT_PROVIDED);
    references.payment_information_id = value(Keyword::Kref);
    references.mandate_id = value(Keyword::Mref);
    references.creditor_id = value(Keyword::Cred);
    references.more = boxed(MoreReferences {
        cheque_number: references.end_to_end_id.as_deref().and_then(cheque_number).map(str::to_owned),
        originator_id: value(Keyword::Debt),
        ..MoreReferences::default()
    });
}
