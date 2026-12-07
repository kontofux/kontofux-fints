//! SEPA Instant Payment: the single payment `HKIPZ` [Messages
//! C.10.2.9.1.2], the batch `HKIPM` [Messages C.10.3.5.1.2], both in
//! version 2, and the status query `HKIPS` [Messages C.10.2.9.2].
//!
//! What becomes of a payment is the scenario's
//! [`InstantOutcome`](crate::bank::InstantOutcome): available at once
//! (status 7), not final yet (status 3 and 3045 until the scenario's
//! number of status queries), or not reachable, which a payment that
//! allows it turns into a standard credit transfer (3270) and any other
//! declines (9210).

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::instant::{
    HiipmV2, HiipmsV2, HiipsV1, HiipssV1, HiipzV2, HiipzsV2, HkipmV2, HkipsV1, HkipzV2, InstantBatchParametersV2,
    InstantPaymentParametersV2, InstantStatusParameters, SepaOrderStatus,
};
use kontofux_fints::v3::wire::RawSegment;

use super::common::{amend, execute, head, num, refuse, text};
use super::transfer::debtor;
use super::{Cx, Handler};
use crate::bank::instant::InstantOutcome;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct InstantTransfer;

impl Handler for InstantTransfer {
    fn transaction(&self) -> Transaction {
        Transaction::InstantTransfer
    }

    /// `HIIPZS` 2: the conversion as the scenario allows it, no schemas of
    /// its own (those of `HISPAS` apply).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hiipzs = HiipzsV2 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: InstantPaymentParametersV2 {
                conversion_allowed: scenario.instant_conversion,
                purpose_codes: None,
                formats: scenario.formats_of(Transaction::InstantTransfer),
            },
        };
        Ok(vec![deferred(hiipzs, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkipz) = decode::<HkipzV2>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(account) = debtor(cx.scenario, &hkipz.account) else {
            refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let reachable = cx.scenario.instant_outcome != InstantOutcome::NotReachable;
        if !reachable && hkipz.allow_conversion != Some(true) {
            refuse(cx, 9210, "Der Zahlungsdienstleister des Empfängers nimmt keine Instant Payments an.");
            return Ok(());
        }
        let order_id = execute(cx, Transaction::InstantTransfer, account, hkipz.document.into_bytes(), "INSTANT");
        amend(cx, |order| order.converted = !reachable);
        let status = settle(cx, reachable);
        let hiipz = HiipzV2 { order_id: text(&order_id)?, cancellation: None, status };
        cx.answer.data(deferred(hiipz, Some(cx.reference)));
        Ok(())
    }
}

/// The codes of an accepted instant payment, and its state.
fn settle(cx: &mut Cx<'_>, reachable: bool) -> Option<SepaOrderStatus> {
    if !reachable {
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        cx.answer.segment(cx.reference, 3270, "Auftrag wird als Standard-SEPA-Überweisung bearbeitet.");
        return None;
    }
    match cx.scenario.instant_outcome {
        InstantOutcome::Pending { .. } => {
            cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
            cx.answer.segment(cx.reference, 3045, "SEPA-Instant Payment Statusabfrage HKIPS veranlassen.");
            Some(SepaOrderStatus::InProgress)
        }
        _ => {
            cx.answer.segment(cx.reference, 20, "Geld für den Empfänger verfügbar.");
            Some(SepaOrderStatus::Executed)
        }
    }
}

pub(crate) struct InstantBatch;

impl Handler for InstantBatch {
    fn transaction(&self) -> Transaction {
        Transaction::InstantBatchTransfer
    }

    /// `HIIPMS` 2: no sum required, the conversion as the scenario allows.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hiipms = HiipmsV2 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: InstantBatchParametersV2 {
                max_transactions: num(1000)?,
                control_sum_required: false,
                conversion_allowed: scenario.instant_conversion,
                purpose_codes: None,
                formats: Vec::new(),
            },
        };
        Ok(vec![deferred(hiipms, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkipm) = decode::<HkipmV2>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(account) = debtor(cx.scenario, &hkipm.account) else {
            refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let transaction = Transaction::InstantBatchTransfer;
        let order_id = execute(cx, transaction, account, hkipm.document.into_bytes(), "INSTANT-BATCH");
        cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
        let hiipm = HiipmV2 { order_id: text(&order_id)?, cancellation: None };
        cx.answer.data(deferred(hiipm, Some(cx.reference)));
        Ok(())
    }
}

pub(crate) struct InstantStatus;

impl Handler for InstantStatus {
    fn transaction(&self) -> Transaction {
        Transaction::InstantStatus
    }

    /// `HIIPSS` 1: a minimum wait of one second, the schemas of `HISPAS`.
    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hiipss = HiipssV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: InstantStatusParameters { min_wait: num(1)?, formats: Vec::new() },
        };
        Ok(vec![deferred(hiipss, Some(reference))])
    }

    /// The state of an executed instant payment: in process (with 3045)
    /// for the scenario's number of queries, executed after them; 3010 for
    /// an order id the bank does not know.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkips) = decode::<HkipsV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        cx.ledger.instant_status_queries += 1;
        let known = cx.ledger.executed.iter().any(|order| {
            order.transaction == Transaction::InstantTransfer && order.order_id == hkips.order_id.as_str()
        });
        if !known {
            cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
            return Ok(());
        }
        let pending = match cx.scenario.instant_outcome {
            InstantOutcome::Pending { queries } => cx.ledger.instant_status_queries <= queries,
            _ => false,
        };
        let status = if pending {
            let again = Code::new(3045, "SEPA-Instant Payment Statusabfrage HKIPS erneut durchführen.");
            cx.answer.segment_code(cx.reference, again);
            SepaOrderStatus::InProgress
        } else {
            cx.answer.segment(cx.reference, 20, "Geld für den Empfänger verfügbar.");
            SepaOrderStatus::Executed
        };
        let hiips = HiipsV1 {
            account: hkips.account,
            descriptor: None,
            document: None,
            order_id: hkips.order_id,
            cancellation: None,
            status: Some(status),
        };
        cx.answer.data(deferred(hiips, Some(cx.reference)));
        Ok(())
    }
}
