//! `HKWPO` [Messages C.4.1.2.3]: the order executed at once, or held back
//! for the bank's important information until the customer confirms it
//! [Messages C.4 "Angemessenheit"].

use kontofux_fints::types::Iban;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::securities::order::{HiwpoV5, HkwpoV5};
use kontofux_fints::v3::segment::business::securities::{
    ImportantInformation, InformationKind, InformationReference, OrderStatus,
};
use kontofux_fints::v3::segment::element::Txt;
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{num, record, refuse, text};
use super::{depot_of, unreadable};
use crate::bank::securities::MockImportantInformation;
use crate::bank::server::reply::deferred;
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// Why the bank holds an order back, in "Auftragsbezogene Informationen".
const HELD_BACK: &str = "Bitte lesen und bestaetigen Sie die wichtigen Informationen.";

/// Executes the order, holds it back, or executes the confirmation of an
/// order held back.
pub(super) fn order(cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
    let Ok(hkwpo) = decode::<HkwpoV5>(*request) else { return unreadable(cx) };
    let Some(depot) = depot_of(cx, hkwpo.depot.clone()) else { return Ok(()) };
    if cx.scenario.securities.clearing_account_required && hkwpo.clearing_account.is_none() {
        refuse(cx, 9210, "Verrechnungskonto fehlt.");
        return Ok(());
    }
    let order = match &hkwpo.order_id {
        Some(order_id) => {
            let Some(held) = cx.securities.release(order_id.as_str()) else {
                refuse(cx, 9210, "Auftragsidentifikation unbekannt.");
                return Ok(());
            };
            // "Beim Wert „N“ kann das Feld bei der Bestätigung leer bleiben"
            // [Messages C.4.1.2.3]: without it, the order held back.
            let document = hkwpo.order.map_or(held.document, |order| order.into_bytes());
            Order { order_id: Some(held.order_id), depot, document }
        }
        None => {
            let Some(document) = hkwpo.order else { return unreadable(cx) };
            Order { order_id: None, depot, document: document.into_bytes() }
        }
    };
    match pending_information(cx, &hkwpo.information) {
        Some(information) => hold(cx, order, information),
        None => execute(cx, order),
    }
}

/// An order as the bank takes it: with the id it was held back under, if
/// it is a confirmation.
struct Order {
    order_id: Option<String>,
    depot: Iban,
    document: Vec<u8>,
}

/// The bank's important information, if it is mandatory and the order
/// does not name its version.
fn pending_information(cx: &Cx<'_>, named: &[InformationReference]) -> Option<MockImportantInformation> {
    let information = cx.scenario.securities.information.as_ref()?;
    let acknowledged = named.iter().any(|reference| {
        reference.kind == InformationKind::General
            && reference.date == information.date
            && reference.version.get() == u64::from(information.version)
    });
    (!acknowledged).then(|| information.clone())
}

/// 3060 and `HIWPO` with "Erneutes Senden erforderlich" `J`, the id the
/// confirmation names, the reason and the information; nothing executed.
fn hold(cx: &mut Cx<'_>, order: Order, information: MockImportantInformation) -> Result<(), EncodeError> {
    let order_id = cx.securities.hold(order.order_id, order.depot, order.document);
    let invalid = |_| EncodeError::Invalid { field: "information" };
    let notice = ImportantInformation {
        kind: InformationKind::General,
        category: None,
        date: information.date,
        version: num(u64::from(information.version))?,
        notice: Txt::new(&information.notice).map_err(invalid)?,
    };
    cx.answer.segment(
        cx.reference,
        3060,
        "Zunächst Wertpapierinformationen lesen und dann ggf. den Auftrag erneut senden.",
    );
    let hiwpo = HiwpoV5 {
        resend_required: true,
        information: Some(Txt::new(HELD_BACK).map_err(invalid)?),
        important_information: vec![notice],
        ..receipt(&order_id, None)?
    };
    cx.answer.data(deferred(hiwpo, Some(cx.reference)));
    Ok(())
}

/// Executes the order under its id (a new one for an order not held back):
/// the ledger records it, the bank holds it (status 1, "Auftrag zur
/// Ausführung vorgemerkt"), 0010 and `HIWPO` name it.
fn execute(cx: &mut Cx<'_>, order: Order) -> Result<(), EncodeError> {
    let Order { order_id, depot, document } = order;
    let order_id = order_id.unwrap_or_else(|| format!("WPO-{:04}", cx.ledger.executed.len().saturating_add(1)));
    record(cx, Transaction::SecuritiesOrder, depot.clone(), document.clone(), &order_id);
    cx.securities.add(depot, &order_id, document);
    cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
    cx.answer.data(deferred(receipt(&order_id, Some(OrderStatus::Recorded))?, Some(cx.reference)));
    Ok(())
}

/// `HIWPO` naming `order_id`, not held back.
fn receipt(order_id: &str, status: Option<OrderStatus>) -> Result<HiwpoV5, EncodeError> {
    Ok(HiwpoV5 {
        resend_required: false,
        order_id: Some(text::<99>(order_id)?),
        order_number: None,
        split_order_number: None,
        status,
        information: None,
        execution_notice: None,
        settlement: None,
        ex_ante_costs: None,
        target_market: None,
        important_information: Vec::new(),
    })
}
