//! The securities orders the mock bank holds now: the scenario's, as the
//! orders executed since changed them, and the orders it holds back until
//! the customer confirms its important information.

use kontofux_fints::types::Iban;
use kontofux_fints::v3::segment::business::securities::OrderStatus;

use super::MockSecuritiesOrder;
use crate::bank::scenario::Scenario;

/// An order the bank holds back for its important information (3060): not
/// executed until the customer sends it again with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeldOrder {
    pub(crate) order_id: String,
    pub(crate) depot: Iban,
    pub(crate) document: Vec<u8>,
}

/// The bank's securities orders.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct SecuritiesBook {
    pub(crate) orders: Vec<MockSecuritiesOrder>,
    pub(crate) held: Vec<HeldOrder>,
}

impl SecuritiesBook {
    /// The orders of the scenario, none held back.
    pub(crate) fn of(scenario: &Scenario) -> Self {
        Self { orders: scenario.securities.orders.clone(), held: Vec::new() }
    }

    /// Holds `document` for `depot` back under `order_id`, or a new id;
    /// returns the id.
    pub(crate) fn hold(&mut self, order_id: Option<String>, depot: Iban, document: Vec<u8>) -> String {
        let order_id = order_id.unwrap_or_else(|| format!("WPO-HELD-{:04}", self.held.len().saturating_add(1)));
        self.held.push(HeldOrder { order_id: order_id.clone(), depot, document });
        order_id
    }

    /// Takes the order held back under `order_id`.
    pub(crate) fn release(&mut self, order_id: &str) -> Option<HeldOrder> {
        let index = self.held.iter().position(|held| held.order_id == order_id)?;
        Some(self.held.remove(index))
    }

    /// The order under `order_id` or `order_number`, as a change or a
    /// cancellation names it.
    pub(crate) fn find_mut(
        &mut self,
        order_id: Option<&str>,
        order_number: Option<&str>,
    ) -> Option<&mut MockSecuritiesOrder> {
        self.orders.iter_mut().find(|order| {
            order_id.is_some_and(|id| id == order.order_id)
                || (order_number.is_some() && order.order_number.as_deref() == order_number)
        })
    }

    /// Records an executed order: recorded for execution (status 1), its
    /// MT 502 kept for copies.
    pub(crate) fn add(&mut self, depot: Iban, order_id: &str, document: Vec<u8>) {
        let order = MockSecuritiesOrder::new(depot, order_id, OrderStatus::Recorded).document(document);
        self.orders.push(order);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depot() -> Iban {
        crate::fixtures::iban("DE97000000009900000001")
    }

    #[test]
    fn a_held_order_is_released_once() {
        let mut book = SecuritiesBook::default();
        let id = book.hold(None, depot(), b"MT502".to_vec());
        assert_eq!(book.release(&id).map(|held| held.document), Some(b"MT502".to_vec()));
        assert_eq!(book.release(&id), None);
    }

    #[test]
    fn an_order_is_found_by_id_or_number() {
        let mut book = SecuritiesBook::default();
        book.orders.push(MockSecuritiesOrder::new(depot(), "WPO-1", OrderStatus::Accepted).number("4711"));
        assert!(book.find_mut(Some("WPO-1"), None).is_some());
        assert!(book.find_mut(None, Some("4711")).is_some());
        assert!(book.find_mut(Some("WPO-2"), None).is_none());
        assert!(book.find_mut(None, None).is_none());
    }
}
