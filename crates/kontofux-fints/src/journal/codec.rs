//! The byte layout of the record's challenge and intent sections (see the
//! module documentation of [`super`]).

use super::{Intent, IntentId, StoredChallenge};
use crate::dialog::{OperationKind, OrderIntent, OrderStage};
use crate::outcome::DoubtReason;
use crate::persist::take;
use crate::state::StateError;
use crate::text::{push_prefixed, take_prefixed};
use crate::types::{Date, DialogId, OrderRef, Time, Timestamp};

fn dialog_id(input: &mut &[u8]) -> Result<DialogId, StateError> {
    let text = std::str::from_utf8(prefixed(input)?).map_err(|_| StateError::Corrupt)?;
    DialogId::new(text).map_err(|_| StateError::Corrupt)
}

fn push_dialog_id(out: &mut Vec<u8>, dialog: &DialogId) {
    // At most 30 characters of ISO 8859-1: at most 60 bytes.
    push_prefixed(out, dialog.as_str().as_bytes());
}

fn reference(input: &mut &[u8]) -> Result<Option<OrderRef>, StateError> {
    let text = prefixed(input)?;
    if text.is_empty() {
        return Ok(None);
    }
    let text = std::str::from_utf8(text).map_err(|_| StateError::Corrupt)?;
    OrderRef::new(text).map(Some).map_err(|_| StateError::Corrupt)
}

fn push_reference(out: &mut Vec<u8>, reference: Option<&OrderRef>) {
    // At most 64 ASCII characters.
    push_prefixed(out, reference.map_or(&[][..], |reference| reference.as_str().as_bytes()));
}

/// A text with its length byte: one cut short is `Truncated`, one written
/// for a broken length bound `Corrupt` ([`push_prefixed`]).
fn prefixed<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], StateError> {
    let unrepresentable = input.first() == Some(&u8::MAX);
    take_prefixed(input).ok_or(if unrepresentable { StateError::Corrupt } else { StateError::Truncated })
}

fn byte(input: &mut &[u8]) -> Result<u8, StateError> {
    take(input, 1)?.first().copied().ok_or(StateError::Truncated)
}

fn number<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], StateError> {
    <[u8; N]>::try_from(take(input, N)?).map_err(|_| StateError::Truncated)
}

pub(super) fn encode_challenge(challenge: &StoredChallenge) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(challenge.dialog.as_str().len().saturating_add(challenge.bytes.len()).saturating_add(2));
    out.push(challenge.kind.code());
    push_dialog_id(&mut out, &challenge.dialog);
    out.extend_from_slice(&challenge.bytes);
    out
}

pub(super) fn decode_challenge(mut input: &[u8]) -> Result<StoredChallenge, StateError> {
    let kind = OperationKind::from_code(byte(&mut input)?).ok_or(StateError::Corrupt)?;
    let dialog = dialog_id(&mut input)?;
    Ok(StoredChallenge { kind, dialog, bytes: input.to_vec() })
}

pub(super) fn encode_intent(intent: &Intent) -> Vec<u8> {
    let (date, time) = (intent.recorded.date(), intent.recorded.time());
    let reference = intent.order.reference();
    let mut out = Vec::with_capacity(
        intent
            .order
            .dialog()
            .as_str()
            .len()
            .saturating_add(reference.map_or(0, |reference| reference.as_str().len()))
            .saturating_add(22),
    );
    out.extend_from_slice(&intent.id.0.to_be_bytes());
    out.push(intent.order.kind().code());
    out.push(intent.order.stage().code());
    out.extend_from_slice(&intent.order.message_number().to_be_bytes());
    out.extend_from_slice(&date.year().to_be_bytes());
    out.extend_from_slice(&[date.month(), date.day(), time.hour(), time.minute(), time.second()]);
    push_dialog_id(&mut out, intent.order.dialog());
    push_reference(&mut out, reference);
    out.push(intent.doubt.map_or(0, DoubtReason::code));
    out
}

/// An intent of the record: `in_doubt` for section 4, whose reason must
/// be one, and not for section 5, whose reason must be none.
pub(super) fn decode_intent(mut input: &[u8], in_doubt: bool) -> Result<Intent, StateError> {
    let id = IntentId(u64::from_be_bytes(number(&mut input)?));
    let kind = OperationKind::from_code(byte(&mut input)?).ok_or(StateError::Corrupt)?;
    let stage = OrderStage::from_code(byte(&mut input)?).ok_or(StateError::Corrupt)?;
    let message = u16::from_be_bytes(number(&mut input)?);
    let year = u16::from_be_bytes(number(&mut input)?);
    let [month, day, hour, minute, second] = number(&mut input)?;
    let date = Date::new(year, month, day).map_err(|_| StateError::Corrupt)?;
    let time = Time::new(hour, minute, second).map_err(|_| StateError::Corrupt)?;
    let dialog = dialog_id(&mut input)?;
    let reference = reference(&mut input)?;
    let doubt = match byte(&mut input)? {
        0 => None,
        code => Some(DoubtReason::from_code(code).ok_or(StateError::Corrupt)?),
    };
    if !input.is_empty() || doubt.is_some() != in_doubt {
        return Err(StateError::Corrupt);
    }
    let order = OrderIntent::new(kind, stage, dialog, message).with_reference(reference);
    Ok(Intent { id, order, recorded: Timestamp::new(date, time), doubt })
}
