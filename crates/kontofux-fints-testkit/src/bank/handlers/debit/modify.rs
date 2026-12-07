//! Changing a pending single debit (`HKDSA`, `HKBSA`) [Messages
//! C.10.2.5.4.4, C.10.2.6.2.3]: the bank replaces its document and keeps
//! its order id.

use kontofux_fints::payload::SepaDocument;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::debit::modify::{HibsaV1, HibsasV1, HidsaV1, HidsasV1, HkbsaV1, HkdsaV1};
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{Head, head, record, refuse, text};
use super::{DebitTransaction, lead_times, pending};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// `HKDSA`, `HKBSA`.
pub(super) struct Modify;

impl DebitTransaction for Modify {
    /// `HIDSAS`/`HIBSAS` 1: the lead times of version 1.
    fn parameters(b2b: bool, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let (parameters, at) = (lead_times()?, Some(reference));
        Ok(vec![match b2b {
            false => deferred(HidsasV1 { max_orders, min_signatures, security_class, parameters }, at),
            true => deferred(HibsasV1 { max_orders, min_signatures, security_class, parameters }, at),
        }])
    }

    /// Replaces the document of the pending debit with the order id; one
    /// the bank does not hold, or lists as not changeable, is declined.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let change = match b2b {
            false => decode::<HkdsaV1>(*request).map(|s| (s.descriptor, s.document, s.order_id)),
            true => decode::<HkbsaV1>(*request).map(|s| (s.descriptor, s.document, s.order_id)),
        };
        let Ok((descriptor, document, order_id)) = change else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(index) = pending(cx, b2b, order_id.as_str(), |debit| debit.changeable) else { return Ok(()) };
        let document = document.into_bytes();
        let Some(debit) = cx.debits.pending.get_mut(index) else { return Ok(()) };
        debit.document = SepaDocument::new(descriptor, document.clone());
        let account = debit.account.clone();
        let transaction = if b2b { Transaction::ModifyB2bDirectDebit } else { Transaction::ModifyDirectDebit };
        record(cx, transaction, account, document, order_id.as_str());
        cx.answer.segment(cx.reference, 20, "Lastschrift geändert.");
        let (order_id, at) = (text(order_id.as_str())?, Some(cx.reference));
        cx.answer.data(match b2b {
            false => deferred(HidsaV1 { order_id, previous_order_id: None }, at),
            true => deferred(HibsaV1 { order_id, previous_order_id: None }, at),
        });
        Ok(())
    }
}
