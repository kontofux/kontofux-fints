//! SEPA-Sammelüberweisung, `HKCCM` [Messages C.10.3.1.1]: answered without
//! a data segment, with 0010 and the processing reference of 3070.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::batch::{BatchTransferParameters, HiccmsV1, HkccmV1};
use kontofux_fints::v3::wire::RawSegment;

use super::common::{execute, head, num, refuse};
use super::transfer::debtor;
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct BatchTransfer;

impl Handler for BatchTransfer {
    fn transaction(&self) -> Transaction {
        Transaction::BatchTransfer
    }

    /// `HICCMS` 1: up to 1000 transfers, no sum required, single bookings
    /// may be asked for unless the scenario says otherwise.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hiccms = HiccmsV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: BatchTransferParameters {
                max_transactions: num(1000)?,
                control_sum_required: false,
                single_booking_allowed: scenario.single_bookings,
            },
        };
        Ok(vec![deferred(hiccms, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkccm) = decode::<HkccmV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(account) = debtor(cx.scenario, &hkccm.account) else {
            refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let order_id = execute(cx, Transaction::BatchTransfer, account, hkccm.document.into_bytes(), "BATCH");
        cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
        let reference = Code::new(3070, "Auftrag wird unter Referenz verarbeitet.").parameters(vec![order_id]);
        cx.answer.segment_code(cx.reference, reference);
        Ok(())
    }
}
