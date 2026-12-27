//! The fields of the return of a direct debit: the debit as the order names
//! it (nested under tag 16 of the inputs), the reason, the price shown and
//! the application's reference.

use kontofux_fints::op::{ReturnReason, ReturnableDebit};
use kontofux_fints::state::StateError;
use kontofux_fints::types::{AccountRef, Bic, Date, Iban, OrderId, OrderRef, Time};

use super::recipe::{amount, optional, valid};
use super::{Reader, Writer};
use crate::orders::recipe::Inputs;

/// The reasons and what stands for each in the persistent form: the codes
/// of the standard [Messages D "Rückgabegrund"].
const REASONS: [(ReturnReason, &str); 2] = [(ReturnReason::NoMandate, "MD01"), (ReturnReason::Disputed, "MD06")];

/// Adds one text of the details to the debit.
type WithText = fn(ReturnableDebit, String) -> ReturnableDebit;

// Details: 1 booking date, 2 booking time, 3 amount, 4 currency, 5 creditor
// IBAN, 6 creditor BIC, 7 creditor name, 8 transaction code, 9 end-to-end id,
// 10 mandate, 11 creditor id, 12 purpose, 13 order id, 14 value date,
// 15 reason, 16 price, 17 its currency.

/// Writes the inputs of a return; nothing for another kind.
pub(super) fn write_inputs(out: &mut Writer, inputs: &Inputs) {
    let Inputs::ReturnDebit { debit, reason, price, reference } = inputs else { return };
    out.text(1, "return-debit").optional(12, reference.as_ref().map(OrderRef::as_str));
    out.nested(16, |out| {
        let creditor = debit.creditor_account();
        let reason = REASONS.iter().find(|(known, _)| Some(*known) == *reason).map(|(_, code)| *code);
        out.text(1, &debit.booked().to_string())
            .optional(2, debit.booked_time().map(|time| time.to_string()).as_deref())
            .text(3, &debit.amount().value.to_string())
            .text(4, debit.amount().currency.as_str())
            .optional(5, creditor.and_then(AccountRef::iban).map(Iban::as_str))
            .optional(6, creditor.and_then(AccountRef::bic).map(Bic::as_str))
            .optional(7, debit.creditor_name())
            .optional(8, debit.transaction_code())
            .optional(9, debit.end_to_end_id())
            .optional(10, debit.mandate_id())
            .optional(11, debit.creditor_id())
            .optional(12, debit.purpose())
            .optional(13, debit.order_id().map(OrderId::as_str))
            .optional(14, debit.value_date().map(|date| date.to_string()).as_deref())
            .optional(15, reason);
        if let Some(price) = price {
            out.text(16, &price.value.to_string()).text(17, price.currency.as_str());
        }
    });
}

/// Reads the inputs of a return; `account` is the debited account, which
/// the recipe keeps for every order.
pub(super) fn read_inputs(fields: &Reader<'_>, account: &AccountRef) -> Result<Inputs, StateError> {
    if [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15].iter().any(|tag| fields.bytes(*tag).is_some()) {
        return Err(StateError::Corrupt);
    }
    let reference = optional(fields, 12, |text| valid(OrderRef::new(text)))?;
    let known: Vec<u8> = (1..=17).collect();
    let details = Reader::read(fields.required(16)?, &known, &[])?;
    let booked = valid(Date::parse(details.required_text(1)?))?;
    let mut debit = ReturnableDebit::new(account.clone(), booked, amount(&details, 3, 4)?);
    if let Some(time) = optional(&details, 2, |text| valid(Time::parse(text)))? {
        debit = debit.with_booked_time(time);
    }
    let iban = optional(&details, 5, |text| valid(Iban::parse(text)))?;
    let bic = optional(&details, 6, |text| valid(Bic::parse(text)))?;
    debit = match (details.text(7)?, iban, bic) {
        (Some(name), iban, bic) if iban.is_some() || bic.is_none() => {
            debit.with_creditor(name, iban.map(|iban| AccountRef::sepa(iban, bic)))
        }
        (None, Some(iban), bic) => debit.with_creditor_account(AccountRef::sepa(iban, bic)),
        (None, None, None) => debit,
        _ => return Err(StateError::Corrupt),
    };
    let texts: [(u8, WithText); 5] = [
        (8, ReturnableDebit::with_transaction_code),
        (9, ReturnableDebit::with_end_to_end_id),
        (10, ReturnableDebit::with_mandate_id),
        (11, ReturnableDebit::with_creditor_id),
        (12, ReturnableDebit::with_purpose),
    ];
    for (tag, with) in texts {
        if let Some(text) = details.text(tag)? {
            debit = with(debit, text.to_owned());
        }
    }
    if let Some(id) = optional(&details, 13, |text| valid(OrderId::new(text)))? {
        debit = debit.with_order_id(id);
    }
    if let Some(date) = optional(&details, 14, |text| valid(Date::parse(text)))? {
        debit = debit.with_value_date(date);
    }
    let reason = optional(&details, 15, |text| {
        REASONS.iter().find(|(_, code)| *code == text).map(|(reason, _)| *reason).ok_or(StateError::Corrupt)
    })?;
    let price = match details.bytes(16).or(details.bytes(17)) {
        Some(_) => Some(amount(&details, 16, 17)?),
        None => None,
    };
    Ok(Inputs::ReturnDebit { debit: Box::new(debit), reason, price, reference })
}
