//! The fields of the orders on held orders that write no document: the
//! held order as the order names it (id, schedule, execution time, the
//! document it was listed with), the suspension, the date and the
//! application's reference. Tags as in [`super::recipe`]'s inputs.

use kontofux_fints::op::{Payload, PayloadFormat, Suspension};
use kontofux_fints::state::StateError;
use kontofux_fints::types::{Date, OrderId, OrderRef, SepaDescriptor, Time};

use super::recipe::{amount, optional, read_schedule, valid, write_schedule};
use super::{Reader, Writer};
use crate::orders::recipe::{HeldOrder, Inputs};

/// Writes the inputs of a deletion or a suspension; nothing for another
/// kind.
pub(super) fn write_inputs(out: &mut Writer, inputs: &Inputs) {
    let (kind, held, reference) = match inputs {
        Inputs::DeleteScheduled { held, reference } => ("delete-scheduled", held, reference),
        Inputs::DeleteStanding { held, effective, reference } => {
            out.optional(11, effective.map(|date| date.to_string()).as_deref());
            ("delete-standing", held, reference)
        }
        Inputs::SuspendStanding { held, suspension, reference } => {
            out.nested(13, |out| write_suspension(out, suspension));
            ("suspend-standing", held, reference)
        }
        _ => return,
    };
    out.text(1, kind).text(5, held.order_id.as_str());
    if let Some(schedule) = &held.schedule {
        out.nested(6, |out| write_schedule(out, schedule));
    }
    if let Some(document) = held.document.as_ref().and_then(sepa) {
        out.nested(14, |out| {
            out.text(1, document.0.as_str()).bytes(2, document.1);
        });
    }
    out.optional(12, reference.as_ref().map(OrderRef::as_str))
        .optional(15, held.time.map(|time| time.to_string()).as_deref());
}

/// Reads the inputs of the deletion or suspension `kind`.
pub(super) fn read_inputs(kind: &str, fields: &Reader<'_>) -> Result<Inputs, StateError> {
    if [2, 3, 4, 7, 8, 9, 10].iter().any(|tag| fields.bytes(*tag).is_some()) {
        return Err(StateError::Corrupt);
    }
    let reference = optional(fields, 12, |text| valid(OrderRef::new(text)))?;
    let effective = optional(fields, 11, |text| valid(Date::parse(text)))?;
    let suspension = fields.bytes(13).map(read_suspension).transpose()?;
    let held = HeldOrder {
        order_id: valid(OrderId::new(fields.required_text(5)?))?,
        schedule: fields.bytes(6).map(read_schedule).transpose()?,
        time: optional(fields, 15, |text| valid(Time::parse(text)))?,
        document: fields.bytes(14).map(read_document).transpose()?,
    };
    let standing = held.schedule.is_some();
    match (kind, effective, suspension) {
        ("delete-scheduled", None, None) if !standing && held.time.is_none() => {
            Ok(Inputs::DeleteScheduled { held, reference })
        }
        ("delete-standing", effective, None) if standing => Ok(Inputs::DeleteStanding { held, effective, reference }),
        ("suspend-standing", None, Some(suspension)) if standing => {
            Ok(Inputs::SuspendStanding { held, suspension, reference })
        }
        _ => Err(StateError::Corrupt),
    }
}

/// The schema and bytes of a document listed as a SEPA document; a held
/// order is always listed with one.
fn sepa(document: &Payload) -> Option<(&SepaDescriptor, &[u8])> {
    match document.format() {
        PayloadFormat::Sepa(descriptor) => Some((descriptor, document.bytes())),
        _ => None,
    }
}

// Document: 1 schema, 2 bytes.
fn read_document(bytes: &[u8]) -> Result<Payload, StateError> {
    let fields = Reader::read(bytes, &[1, 2], &[])?;
    let descriptor = valid(SepaDescriptor::new(fields.required_text(1)?))?;
    Ok(Payload::new(PayloadFormat::Sepa(descriptor), fields.required(2)?.to_vec()))
}

// Suspension: 1 first date, 2 last date, 3 count, 4 yearly, 5 amount,
// 6 currency. Exactly one of last date and count.
fn write_suspension(out: &mut Writer, suspension: &Suspension) {
    out.optional(1, suspension.from().map(|date| date.to_string()).as_deref())
        .optional(2, suspension.until().map(|date| date.to_string()).as_deref())
        .optional(3, suspension.count().map(|count| count.to_string()).as_deref())
        .flag(4, suspension.is_yearly());
    if let Some(amount) = suspension.amount() {
        out.text(5, &amount.value.to_string()).text(6, amount.currency.as_str());
    }
}

fn read_suspension(bytes: &[u8]) -> Result<Suspension, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6], &[])?;
    let until = optional(&fields, 2, |text| valid(Date::parse(text)))?;
    let count = optional(&fields, 3, super::recipe::number::<u8>)?;
    let mut suspension = match (until, count) {
        (Some(until), None) => Suspension::up_to(until),
        (None, Some(count)) => valid(Suspension::times(count))?,
        _ => return Err(StateError::Corrupt),
    };
    if let Some(first) = optional(&fields, 1, |text| valid(Date::parse(text)))? {
        suspension = suspension.starting(first);
    }
    if fields.flag(4)? {
        suspension = suspension.every_year();
    }
    if fields.bytes(5).is_some() {
        suspension = suspension.paying(amount(&fields, 5, 6)?);
    }
    Ok(suspension)
}
