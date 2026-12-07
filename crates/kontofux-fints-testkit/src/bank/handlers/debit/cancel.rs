//! Cancelling a pending single debit (`HKDSL`, `HKBSL`) [Messages
//! C.10.2.5.4.7, C.10.2.6.2.6] or batch (`HKDML`, `HKBML`) [Messages
//! C.10.3.2.2.5, C.10.3.3.2.4]: the bank no longer holds it. No data
//! segment answers.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::debit::cancel::{
    CancelDebitParameters, HibmlsV1, HibslsV1, HidmlsV1, HidslsV1, HkbmlV1, HkbslV1, HkdmlV1, HkdslV1,
};
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{Head, head, record, refuse};
use super::{DebitTransaction, pending};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// `HKDSL`, `HKBSL`.
pub(super) struct Single;

impl DebitTransaction for Single {
    /// `HIDSLS`/`HIBSLS` 1: whether the order data must be sent, as the
    /// scenario says.
    fn parameters(b2b: bool, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = CancelDebitParameters { order_data_required: scenario.debits.cancel_needs_order_data };
        let at = Some(reference);
        Ok(vec![match b2b {
            false => deferred(HidslsV1 { max_orders, min_signatures, security_class, parameters }, at),
            true => deferred(HibslsV1 { max_orders, min_signatures, security_class, parameters }, at),
        }])
    }

    /// Removes the pending debit with the order id; one the bank does not
    /// hold, or lists as not deletable, is declined, and so is a request
    /// without the order data the bank requires.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let cancellation = match b2b {
            false => decode::<HkdslV1>(*request).map(|s| (s.document, s.order_id)),
            true => decode::<HkbslV1>(*request).map(|s| (s.document, s.order_id)),
        };
        let Ok((document, order_id)) = cancellation else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if cx.scenario.debits.cancel_needs_order_data && document.is_none() {
            refuse(cx, 9010, "Auftragsdaten fehlen.");
            return Ok(());
        }
        let Some(index) = pending(cx, b2b, order_id.as_str(), |debit| debit.deletable) else { return Ok(()) };
        let debit = cx.debits.pending.remove(index);
        let transaction = if b2b { Transaction::CancelB2bDirectDebit } else { Transaction::CancelDirectDebit };
        let document = document.map(|document| document.into_bytes()).unwrap_or_default();
        record(cx, transaction, debit.account, document, order_id.as_str());
        cx.answer.segment(cx.reference, 20, "Lastschrift gelöscht.");
        Ok(())
    }
}

/// `HKDML`, `HKBML`.
pub(super) struct Batch;

impl DebitTransaction for Batch {
    /// `HIDMLS`/`HIBMLS` 1: the three elements of every parameter segment.
    fn parameters(b2b: bool, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let at = Some(reference);
        Ok(vec![match b2b {
            false => deferred(HidmlsV1 { max_orders, min_signatures, security_class }, at),
            true => deferred(HibmlsV1 { max_orders, min_signatures, security_class }, at),
        }])
    }

    /// Removes the pending batch with the order id of the scheme; one the
    /// bank does not hold is declined.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let order_id = match b2b {
            false => decode::<HkdmlV1>(*request).map(|s| s.order_id),
            true => decode::<HkbmlV1>(*request).map(|s| s.order_id),
        };
        let Ok(order_id) = order_id else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let found = cx.debits.batches.iter().position(|batch| batch.b2b == b2b && batch.order_id == order_id.as_str());
        let Some(index) = found else {
            refuse(cx, 9210, "Sammellastschrift existiert nicht.");
            return Ok(());
        };
        let batch = cx.debits.batches.remove(index);
        let transaction = if b2b { Transaction::CancelB2bDebitBatch } else { Transaction::CancelDebitBatch };
        record(cx, transaction, batch.account, Vec::new(), order_id.as_str());
        cx.answer.segment(cx.reference, 20, "Sammellastschrift gelöscht.");
        Ok(())
    }
}
