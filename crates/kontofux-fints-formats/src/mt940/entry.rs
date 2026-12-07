//! One entry of an MT940 or MT942: field `:61:` with the `:86:` that
//! follows it, mapped onto the two levels of the model (one
//! [`TransactionDetails`] per entry).

use super::field61::Field61;
use super::field86::{Field86, Structured};
use super::keywords::{Keyword, Segments, counterparty_initiated};
use crate::model::{Entry, EntryStatus, Party, References, Remittance, TransactionCode, TransactionDetails};
use crate::types::{Amount, Currency, Date};

use crate::model::NOT_PROVIDED;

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
    match field86 {
        Some(Field86::Structured(structured)) => {
            code.booking_text = structured.booking_text.clone();
            structure(&mut details, structured, &field61);
        }
        Some(Field86::Unstructured(lines)) => details.remittance.unstructured = lines,
        None => {}
    }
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
    }
}

/// Fills `details` from a structured field `:86:`.
fn structure(details: &mut TransactionDetails, structured: Structured, field61: &Field61) {
    let Structured { gvc, prima_nota, text_key_extension, mut counterparty, remittance, .. } = structured;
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
        creditor_reference: None,
        purpose_code: remittance.first(Keyword::Purp).map(str::to_owned),
    };
    let direct_debit = remittance.first(Keyword::Mref).is_some() || remittance.first(Keyword::Cred).is_some();
    let credit = !field61.amount.is_negative();
    let ultimate =
        if counterparty_initiated(credit, field61.reversal, gvc, direct_debit) { Keyword::Abwa } else { Keyword::Abwe };
    counterparty.ultimate_name = remittance.first(ultimate).map(str::to_owned);
    details.counterparty = (counterparty != Party::default()).then_some(counterparty);
}

/// The references the keywords carry.
fn references(references: &mut References, remittance: &Segments) {
    let value = |keyword| remittance.first(keyword).map(str::to_owned);
    references.end_to_end_id = value(Keyword::Eref).filter(|reference| reference != NOT_PROVIDED);
    references.payment_information_id = value(Keyword::Kref);
    references.mandate_id = value(Keyword::Mref);
    references.creditor_id = value(Keyword::Cred);
}
