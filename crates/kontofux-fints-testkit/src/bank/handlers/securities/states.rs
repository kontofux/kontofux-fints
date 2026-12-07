//! What follows an order: its state (`HKWSO` [Messages C.4.2.2.3]), its
//! change (`HKWOA` [Messages C.4.1.3.2]) and its cancellation (`HKWPS`
//! [Messages C.4.1.4]).

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::OrderId;
use kontofux_fints::v3::segment::business::securities::cancel::{HiwpsV3, HkwpsV3};
use kontofux_fints::v3::segment::business::securities::change::{HiwoaV4, HkwoaV4};
use kontofux_fints::v3::segment::business::securities::status::{HiwsoV5, HkwsoV5};
use kontofux_fints::v3::segment::business::securities::{OrderDisplay, OrderStatus};
use kontofux_fints::v3::segment::group::Ktv;
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{binary, record, refuse, text};
use super::{depot_of, unreadable};
use crate::bank::securities::MockSecuritiesOrder;
use crate::bank::server::reply::deferred;
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// One `HIWSO` per order of the depot (of every depot with "Alle Depots"
/// `J`), narrowed to the order named; 3010 without any.
pub(super) fn status(cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
    let Ok(hkwso) = decode::<HkwsoV5>(*request) else { return unreadable(cx) };
    let Some(depot) = depot_of(cx, hkwso.depot.clone()) else { return Ok(()) };
    let (order_id, order_number) = (hkwso.order_id.as_ref(), hkwso.order_number.as_ref());
    let named = |order: &&MockSecuritiesOrder| {
        order_id.is_none_or(|id| id.as_str() == order.order_id)
            && order_number.is_none_or(|number| order.order_number.as_deref() == Some(number.as_str()))
    };
    let listed: Vec<MockSecuritiesOrder> = cx
        .securities
        .orders
        .iter()
        .filter(|order| hkwso.all_depots || order.depot == depot)
        .filter(named)
        .cloned()
        .collect();
    if listed.is_empty() {
        cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
        return Ok(());
    }
    cx.answer.segment(cx.reference, 20, "Der Auftrag wurde ausgeführt.");
    let copies = hkwso.details_wanted == Some(true);
    for order in &listed {
        let hiwso = state(order, hkwso.depot.clone(), copies)?;
        cx.answer.data(deferred(hiwso, Some(cx.reference)));
    }
    Ok(())
}

/// The state of `order`, with its copy (`:23G:NEWM/COPY`) where asked for
/// and the bank has its MT 502. The depot is named as the request named
/// it: the mock bank's depots all have the request's form.
fn state(order: &MockSecuritiesOrder, depot: Ktv, copies: bool) -> Result<HiwsoV5, EncodeError> {
    let display = match (&order.document, copies) {
        (Some(document), true) => Some(OrderDisplay { order: binary(&copy(document))?, date: None, time: None }),
        _ => None,
    };
    Ok(HiwsoV5 {
        depot,
        status: order.status,
        split: false,
        changeable: order.changeable,
        order_id: Some(text(&order.order_id)?),
        order_number: order.order_number.as_deref().map(text).transpose()?,
        recorded: None,
        valid_until: None,
        display,
        execution_notice: None,
        settlement: None,
    })
}

/// The copy of an order: its MT 502 with the function `NEWM/COPY`
/// [Messages C.4.2.2.3].
fn copy(document: &[u8]) -> Vec<u8> {
    const FUNCTION: &[u8] = b":23G:NEWM\r\n";
    match document.windows(FUNCTION.len()).position(|window| window == FUNCTION) {
        Some(at) => {
            let (before, after) = document.split_at(at.saturating_add(FUNCTION.len()).saturating_sub(2));
            [before, b"/COPY", after].concat()
        }
        None => document.to_vec(),
    }
}

/// Executes the change: the order keeps status 4, "Orderänderung
/// vorgemerkt".
pub(super) fn change(cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
    let Ok(hkwoa) = decode::<HkwoaV4>(*request) else { return unreadable(cx) };
    let Some(depot) = depot_of(cx, hkwoa.depot.clone()) else { return Ok(()) };
    let named = (hkwoa.order_id.as_ref(), hkwoa.order_number.as_ref());
    let Some(order_id) = act_on(cx, named, OrderStatus::ChangeRecorded) else { return Ok(()) };
    record(cx, Transaction::ChangeSecuritiesOrder, depot, Vec::new(), &order_id);
    cx.answer.segment(cx.reference, 10, "Orderänderung vorgemerkt.");
    let hiwoa = HiwoaV4 {
        resend_required: false,
        order_id: Some(text(&order_id)?),
        previous_order_id: None,
        order_number: None,
        previous_order_number: None,
        status: Some(OrderStatus::ChangeRecorded),
        information: None,
        important_information: Vec::new(),
    };
    cx.answer.data(deferred(hiwoa, Some(cx.reference)));
    Ok(())
}

/// Executes the cancellation: the order keeps status 5, "Orderstreichung
/// vorgemerkt", and can no longer be changed.
pub(super) fn cancel(cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
    let Ok(hkwps) = decode::<HkwpsV3>(*request) else { return unreadable(cx) };
    let Some(ktv) = hkwps.depot.clone() else { return unreadable(cx) };
    let Some(depot) = depot_of(cx, ktv) else { return Ok(()) };
    let named = (hkwps.order_id.as_ref(), hkwps.order_number.as_ref());
    let Some(order_id) = act_on(cx, named, OrderStatus::CancellationRecorded) else { return Ok(()) };
    if let Some(order) = cx.securities.find_mut(Some(&order_id), None) {
        order.changeable = false;
    }
    record(cx, Transaction::CancelSecuritiesOrder, depot, Vec::new(), &order_id);
    cx.answer.segment(cx.reference, 20, "Auftrag gestrichen.");
    let hiwps = HiwpsV3 {
        resend_required: false,
        order_id: Some(text(&order_id)?),
        order_number: None,
        status: Some(OrderStatus::CancellationRecorded),
        information: None,
        important_information: Vec::new(),
    };
    cx.answer.data(deferred(hiwps, Some(cx.reference)));
    Ok(())
}

/// Sets the order the request names to `status` and returns its id;
/// `None` after declining with 9010 an order the bank does not hold or
/// that is not changeable [Messages C.4.1.3.2, C.4.1.4].
fn act_on(cx: &mut Cx<'_>, named: (Option<&OrderId>, Option<&OrderId>), status: OrderStatus) -> Option<String> {
    let (order_id, order_number) = (named.0.map(|id| id.as_str()), named.1.map(|number| number.as_str()));
    let found = cx.securities.find_mut(order_id, order_number).filter(|order| order.changeable);
    let Some(order) = found else {
        refuse(cx, 9010, "Order ist nicht änderbar oder unbekannt.");
        return None;
    };
    order.status = status;
    Some(order.order_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_names_the_function_copy() {
        let order = b"\r\n:16R:GENL\r\n:20C::SEME//A\r\n:23G:NEWM\r\n:16S:GENL\r\n-";
        let expected = b"\r\n:16R:GENL\r\n:20C::SEME//A\r\n:23G:NEWM/COPY\r\n:16S:GENL\r\n-";
        assert_eq!(copy(order), expected);
    }
}
