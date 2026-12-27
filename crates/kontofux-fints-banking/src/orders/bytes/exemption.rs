//! The fields of an order on the exemption orders: the one it changes or
//! deletes and what the user declares (nested under tag 16 of the inputs),
//! and the application's reference.

use kontofux_fints::op::{ExemptionOrder, ExemptionOrderDetails, MaritalStatus};
use kontofux_fints::state::StateError;
use kontofux_fints::types::{BankCode, Date, OrderId, OrderRef};

use super::recipe::{amount, number, optional, valid};
use super::{Reader, Writer};
use crate::orders::exemption::ExemptionChange;
use crate::orders::recipe::Inputs;

pub(super) const CREATE: &str = "create-exemption";
pub(super) const CHANGE: &str = "change-exemption";
pub(super) const DELETE: &str = "delete-exemption";

/// The marital statuses and what stands for each in the persistent form:
/// the codes of the standard [Messages D "Familienstand
/// Freistellungsauftrag"].
const STATUSES: [(MaritalStatus, &str); 6] = [
    (MaritalStatus::Single, "1"),
    (MaritalStatus::MarriedJointly, "2"),
    (MaritalStatus::MarriedSeparately, "3"),
    (MaritalStatus::Divorced, "4"),
    (MaritalStatus::Separated, "5"),
    (MaritalStatus::Widowed, "6"),
];

// Details: 1 the order as listed, 2 what the user declares, 3 (flag) the
// partner agrees to a deletion.
// The order: 1 id, 2 first day, 3 last day, 4 amount, 5 currency, 6 marital
// status, 7 submitted, 8 bank country, 9 bank code.
// What the user declares: 1 amount, 2 currency, 3 first day, 4 last day,
// 5 marital status, 6 (flag) the partner agrees.

/// Writes the inputs of an order on the exemption orders; nothing for
/// another kind.
pub(super) fn write_inputs(out: &mut Writer, inputs: &Inputs) {
    let Inputs::Exemption { order, reference } = inputs else { return };
    let (kind, listed, details, consent) = match order.as_ref() {
        ExemptionChange::Create(details) => (CREATE, None, Some(details), false),
        ExemptionChange::Change(listed, details) => (CHANGE, Some(listed), Some(details), false),
        ExemptionChange::Delete(listed, consent) => (DELETE, Some(listed), None, *consent),
    };
    out.text(1, kind).optional(12, reference.as_ref().map(OrderRef::as_str));
    out.nested(16, |out| {
        if let Some(listed) = listed {
            out.nested(1, |out| write_listed(out, listed));
        }
        if let Some(details) = details {
            out.nested(2, |out| write_details(out, details));
        }
        out.flag(3, consent);
    });
}

fn status_code(status: MaritalStatus) -> Option<&'static str> {
    STATUSES.iter().find(|(known, _)| *known == status).map(|(_, code)| *code)
}

fn read_status(text: &str) -> Result<MaritalStatus, StateError> {
    STATUSES.iter().find(|(_, code)| *code == text).map(|(status, _)| *status).ok_or(StateError::Corrupt)
}

fn write_listed(out: &mut Writer, order: &ExemptionOrder) {
    let day = |date: Option<Date>| date.map(|date| date.to_string());
    out.optional(1, order.id().map(OrderId::as_str))
        .text(2, &order.valid_from().to_string())
        .optional(3, day(order.valid_to()).as_deref())
        .optional(4, order.amount().map(|amount| amount.value.to_string()).as_deref())
        .optional(5, order.amount().map(|amount| amount.currency.as_str().to_owned()).as_deref())
        .optional(6, order.marital_status().and_then(status_code))
        .optional(7, day(order.submitted()).as_deref())
        .optional(8, order.bank().map(|bank| bank.country().to_string()).as_deref())
        .optional(9, order.bank().map(BankCode::code));
}

fn write_details(out: &mut Writer, details: &ExemptionOrderDetails) {
    out.text(1, &details.amount().value.to_string())
        .text(2, details.amount().currency.as_str())
        .text(3, &details.valid_from().to_string())
        .optional(4, details.valid_to().map(|date| date.to_string()).as_deref())
        .optional(5, status_code(details.marital_status()))
        .flag(6, details.partner_consent());
}

/// Reads the inputs of `kind`.
pub(super) fn read_inputs(kind: &str, fields: &Reader<'_>) -> Result<Inputs, StateError> {
    if [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15].iter().any(|tag| fields.bytes(*tag).is_some()) {
        return Err(StateError::Corrupt);
    }
    let reference = optional(fields, 12, |text| valid(OrderRef::new(text)))?;
    let parts = Reader::read(fields.required(16)?, &[1, 2, 3], &[])?;
    let listed = parts.bytes(1).map(read_listed).transpose()?;
    let details = parts.bytes(2).map(read_details).transpose()?;
    let order = match (kind, listed, details, parts.flag(3)?) {
        (CREATE, None, Some(details), false) => ExemptionChange::Create(details),
        (CHANGE, Some(listed), Some(details), false) => ExemptionChange::Change(listed, details),
        (DELETE, Some(listed), None, consent) => {
            // Only a joint order says something of a partner.
            if consent && !listed.marital_status().is_some_and(MaritalStatus::is_joint) {
                return Err(StateError::Corrupt);
            }
            ExemptionChange::Delete(listed, consent)
        }
        _ => return Err(StateError::Corrupt),
    };
    Ok(Inputs::Exemption { order: Box::new(order), reference })
}

fn read_listed(bytes: &[u8]) -> Result<ExemptionOrder, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6, 7, 8, 9], &[])?;
    let id = valid(OrderId::new(fields.required_text(1)?))?;
    let valid_from = valid(Date::parse(fields.required_text(2)?))?;
    let mut order = ExemptionOrder::new(id, valid_from, amount(&fields, 4, 5)?);
    let day = |tag| optional(&fields, tag, |text| valid(Date::parse(text)));
    if let Some(date) = day(3)? {
        order = order.with_valid_to(date);
    }
    if let Some(status) = optional(&fields, 6, read_status)? {
        order = order.with_marital_status(status);
    }
    if let Some(date) = day(7)? {
        order = order.with_submitted(date);
    }
    match (fields.text(8)?, fields.text(9)?) {
        (Some(country), Some(code)) => Ok(order.at_bank(valid(BankCode::new(number(country)?, code))?)),
        (None, None) => Ok(order),
        _ => Err(StateError::Corrupt),
    }
}

fn read_details(bytes: &[u8]) -> Result<ExemptionOrderDetails, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6], &[])?;
    let valid_from = valid(Date::parse(fields.required_text(3)?))?;
    let status = read_status(fields.required_text(5)?)?;
    let mut details = ExemptionOrderDetails::new(amount(&fields, 1, 2)?, valid_from, status);
    if let Some(date) = optional(&fields, 4, |text| valid(Date::parse(text)))? {
        details = details.until(date);
    }
    match (fields.flag(6)?, status.is_joint()) {
        (true, true) => Ok(details.with_partner_consent()),
        (true, false) => Err(StateError::Corrupt),
        (false, _) => Ok(details),
    }
}
