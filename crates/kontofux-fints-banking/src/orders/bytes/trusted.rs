//! The fields of an order on the trusted payees: the entry as the bank
//! listed it and what it becomes (nested under tag 16 of the inputs), and
//! the application's reference.

use kontofux_fints::op::{TrustedPayee, TrustedPayeeDetails};
use kontofux_fints::state::StateError;
use kontofux_fints::types::{AccountRef, Bic, Iban, OrderId, OrderRef};

use super::recipe::{optional, valid};
use super::{Reader, Writer};
use crate::orders::recipe::Inputs;
use crate::orders::trusted::TrustedOrder;

pub(super) const ADD: &str = "add-trusted";
pub(super) const CHANGE: &str = "change-trusted";
pub(super) const REMOVE: &str = "remove-trusted";

// Details: 1 the entry as listed, 2 what it becomes.
// Entry: 1 id, 2 its name, 3 payee name, 4 IBAN, 5 BIC.
// What it becomes: 1 its name, 2 payee name, 3 IBAN, 4 BIC.

/// Writes the inputs of an order on the trusted payees; nothing for
/// another kind.
pub(super) fn write_inputs(out: &mut Writer, inputs: &Inputs) {
    let Inputs::Trusted { order, reference } = inputs else { return };
    let (kind, entry, details) = match order.as_ref() {
        TrustedOrder::Add(details) => (ADD, None, Some(details)),
        TrustedOrder::Change(entry, details) => (CHANGE, Some(entry), Some(details)),
        TrustedOrder::Remove(entry) => (REMOVE, Some(entry), None),
    };
    out.text(1, kind).optional(12, reference.as_ref().map(OrderRef::as_str));
    out.nested(16, |out| {
        if let Some(entry) = entry {
            out.nested(1, |out| write_entry(out, entry));
        }
        if let Some(details) = details {
            out.nested(2, |out| write_details(out, details));
        }
    });
}

fn write_entry(out: &mut Writer, entry: &TrustedPayee) {
    out.text(1, entry.id().as_str())
        .optional(2, entry.entry_name())
        .optional(3, entry.name())
        .optional(4, entry.account().and_then(AccountRef::iban).map(Iban::as_str))
        .optional(5, entry.account().and_then(AccountRef::bic).map(Bic::as_str));
}

fn write_details(out: &mut Writer, details: &TrustedPayeeDetails) {
    out.text(1, details.entry_name())
        .text(2, details.name())
        .text(3, details.iban().as_str())
        .optional(4, details.bic().map(Bic::as_str));
}

/// Reads the inputs of `kind`.
pub(super) fn read_inputs(kind: &str, fields: &Reader<'_>) -> Result<Inputs, StateError> {
    if [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15].iter().any(|tag| fields.bytes(*tag).is_some()) {
        return Err(StateError::Corrupt);
    }
    let reference = optional(fields, 12, |text| valid(OrderRef::new(text)))?;
    let parts = Reader::read(fields.required(16)?, &[1, 2], &[])?;
    let entry = parts.bytes(1).map(read_entry).transpose()?;
    let details = parts.bytes(2).map(read_details).transpose()?;
    let order = match (kind, entry, details) {
        (ADD, None, Some(details)) => TrustedOrder::Add(details),
        (CHANGE, Some(entry), Some(details)) => TrustedOrder::Change(entry, details),
        (REMOVE, Some(entry), None) => TrustedOrder::Remove(entry),
        _ => return Err(StateError::Corrupt),
    };
    Ok(Inputs::Trusted { order: Box::new(order), reference })
}

fn read_entry(bytes: &[u8]) -> Result<TrustedPayee, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5], &[])?;
    let mut entry = TrustedPayee::from_id(valid(OrderId::new(fields.required_text(1)?))?);
    if let Some(entry_name) = fields.text(2)? {
        entry = entry.with_entry_name(entry_name);
    }
    if let Some(name) = fields.text(3)? {
        entry = entry.with_name(name);
    }
    let iban = optional(&fields, 4, |text| valid(Iban::parse(text)))?;
    let bic = optional(&fields, 5, |text| valid(Bic::parse(text)))?;
    match (iban, bic) {
        (Some(iban), bic) => Ok(entry.with_account(AccountRef::sepa(iban, bic))),
        (None, None) => Ok(entry),
        (None, Some(_)) => Err(StateError::Corrupt),
    }
}

fn read_details(bytes: &[u8]) -> Result<TrustedPayeeDetails, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4], &[])?;
    let iban = valid(Iban::parse(fields.required_text(3)?))?;
    let details = TrustedPayeeDetails::new(fields.required_text(2)?, iban).called(fields.required_text(1)?);
    Ok(match optional(&fields, 4, |text| valid(Bic::parse(text)))? {
        Some(bic) => details.with_bic(bic),
        None => details,
    })
}
