//! SEPA-Dauerauftragsaussetzung, `HKCDU` 1 or 2 [Messages C.10.2.3.3,
//! CR0540 A.1.1.1.3]: the bank
//! records the suspension on the order, which its list shows from then on
//! (`HICDB` "Aussetzung"), and confirms with the order's id (`HICDU`).

use kontofux_fints::types::Amount;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::standing::{
    HicduV1, HicduV2, HicdusV1, HicdusV2, HkcduV1, HkcduV2, SuspendParameters, SuspendParametersV2, Suspension,
    SuspensionEnd,
};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Head, head, num, record, refuse, text};
use super::super::{Cx, Handler};
use super::find;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::standing::MockSuspension;
use crate::bank::transaction::Transaction;

pub(crate) struct Suspend;

impl Handler for Suspend {
    fn transaction(&self) -> Transaction {
        Transaction::SuspendStandingOrder
    }

    /// `HICDUS` 1, or 2 ([`Scenario::segment_versions`]): no dated
    /// suspensions, an end by date or count, yearly suspensions and
    /// different amounts allowed.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = SuspendParameters {
            max_scheduled_suspensions: num(0)?,
            min_lead_days: num(1)?,
            max_lead_days: num(360)?,
            end_input: num(3)?,
            yearly_allowed: true,
            different_amount_allowed: true,
        };
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::SuspendStandingOrder, &[1, 2]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                2 => {
                    let parameters = second(parameters);
                    deferred(HicdusV2 { max_orders, min_signatures, security_class, parameters }, at)
                }
                _ => deferred(HicdusV1 { max_orders, min_signatures, security_class, parameters }, at),
            })
            .collect())
    }

    /// Suspends the order with the order id; one the bank does not hold,
    /// or lists as not suspendable, is declined. `HICDU` answers in the
    /// version of the request.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let version = request.head().version;
        let decoded = match version {
            2 => decode::<HkcduV2>(*request).ok().map(|hkcdu| (hkcdu.order_id, hkcdu.suspension, hkcdu.document)),
            _ => decode::<HkcduV1>(*request).ok().map(|hkcdu| (hkcdu.order_id, hkcdu.suspension, hkcdu.document)),
        };
        let Some((order_id, suspension, document)) = decoded else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let order_id = order_id.as_ref().map(|id| id.as_str().to_owned());
        let Some(index) = find(cx, order_id.as_deref(), |order| order.suspendable) else { return Ok(()) };
        let Some(order) = cx.standing_orders.get_mut(index) else { return Ok(()) };
        order.suspension = Some(mock(&suspension));
        let (account, id) = (order.account.clone(), order.order_id.clone());
        record(cx, Transaction::SuspendStandingOrder, account, document.into_bytes(), &id);
        cx.answer.segment(cx.reference, 20, "SEPA-Dauerauftrag ausgesetzt.");
        let (order_id, at) = (text(&id)?, Some(cx.reference));
        cx.answer.data(match version {
            2 => deferred(HicduV2 { order_id, previous_order_id: None }, at),
            _ => deferred(HicduV1 { order_id, previous_order_id: None }, at),
        });
        Ok(())
    }
}

/// The parameters in group version 2: those of version 1, no purpose codes,
/// no formats of their own.
fn second(parameters: SuspendParameters) -> SuspendParametersV2 {
    SuspendParametersV2 {
        max_scheduled_suspensions: parameters.max_scheduled_suspensions,
        min_lead_days: parameters.min_lead_days,
        max_lead_days: parameters.max_lead_days,
        end_input: parameters.end_input,
        yearly_allowed: parameters.yearly_allowed,
        different_amount_allowed: parameters.different_amount_allowed,
        purpose_codes: None,
        formats: Vec::new(),
    }
}

/// The suspension as the bank keeps it.
fn mock(suspension: &Suspension) -> MockSuspension {
    let (until, count) = match suspension.end {
        SuspensionEnd::Until(date) => (Some(date), None),
        SuspensionEnd::Count(count) => (None, u8::try_from(count.get()).ok()),
    };
    MockSuspension {
        yearly: suspension.yearly,
        from: suspension.from,
        until,
        count,
        amount: suspension.different_amount.as_ref().map(|btg| Amount { value: btg.value, currency: btg.currency }),
    }
}
