//! What a bank returns for an accepted order.

use super::instant::PaymentStatus;
use crate::sca::PayeeCheck;
use crate::types::OrderId;

/// What a bank returns for an accepted order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderReceipt {
    order_id: Option<OrderId>,
    processing_reference: Option<String>,
    status: Option<PaymentStatus>,
    payee: Option<PayeeCheck>,
}

impl OrderReceipt {
    /// The receipt of an order the bank accepted under `order_id`, if it
    /// named one, with the processing reference of return code 3070, if
    /// the bank gave one.
    pub(crate) fn new(order_id: Option<OrderId>, processing_reference: Option<String>) -> Self {
        Self { order_id, processing_reference, status: None, payee: None }
    }

    /// The same receipt with the state of the payment the bank reported.
    #[must_use]
    pub(crate) fn with_status(mut self, status: Option<PaymentStatus>) -> Self {
        self.status = status;
        self
    }

    /// The same receipt with the Verification of Payee result of the order.
    #[must_use]
    pub(crate) fn with_payee(mut self, payee: Option<PayeeCheck>) -> Self {
        self.payee = payee;
        self
    }
}

impl OrderReceipt {
    /// The bank's identifier for the order ("Auftragsidentifikation"), where
    /// the transaction returns one (an instant, scheduled or batch
    /// transfer, a standing order, a direct debit): what a later status
    /// request, change or deletion of the order names. A single credit
    /// transfer (`HKCCS`) has none.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// The bank's processing reference: the parameter of return code 3070
    /// [Messages C.10.2.1], if the bank sent one. Show it to the user as
    /// the bank's reference of the order; no request takes it.
    pub fn processing_reference(&self) -> Option<&str> {
        self.processing_reference.as_deref()
    }

    /// The state of the payment, where the bank reports one with the
    /// receipt ("Status SEPA-Auftrag" of `HIIPZ` for an instant payment
    /// [Messages C.10.2.9.1]).
    pub fn status(&self) -> Option<PaymentStatus> {
        self.status
    }

    /// The Verification of Payee result that belonged to the order, if a
    /// check took place.
    pub fn payee(&self) -> Option<&PayeeCheck> {
        self.payee.as_ref()
    }
}
