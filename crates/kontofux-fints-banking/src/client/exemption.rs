//! The async twin of [`crate::blocking`]'s exemption orders.

use kontofux_fints::client::{Store, Transport};
use kontofux_fints::op::{
    ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder, ExemptionOrder, ExemptionOrderDetails,
    ExemptionOrders,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::OrderRef;

use super::{Bank, Stepped};
use crate::calls;
use crate::error::Error;
use crate::orders::{self, PreparedOrder};

impl<T: Transport, S: Store> Bank<T, S> {
    /// The async twin of [`blocking::Bank::exemption_orders`](crate::blocking::Bank::exemption_orders).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn exemption_orders(
        &mut self,
        credentials: &Credentials,
        years: &[u16],
    ) -> Stepped<Vec<ExemptionOrder>, ExemptionOrders> {
        let start = calls::exemption_orders(years, self.max_pages());
        self.drive(credentials, start).await
    }
}

impl<T, S> Bank<T, S> {
    /// The async twin of [`blocking::Bank::prepare_exemption_order`](crate::blocking::Bank::prepare_exemption_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_exemption_order(
        &mut self,
        account: &Account,
        details: &ExemptionOrderDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<CreateExemptionOrder>, Error> {
        orders::create_exemption_order(&self.ready()?, account, details, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_change_exemption_order`](crate::blocking::Bank::prepare_change_exemption_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_change_exemption_order(
        &mut self,
        account: &Account,
        order: &ExemptionOrder,
        details: &ExemptionOrderDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<ChangeExemptionOrder>, Error> {
        orders::change_exemption_order(&self.ready()?, account, order, details, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_delete_exemption_order`](crate::blocking::Bank::prepare_delete_exemption_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_delete_exemption_order(
        &mut self,
        account: &Account,
        order: &ExemptionOrder,
        partner_consent: bool,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteExemptionOrder>, Error> {
        orders::delete_exemption_order(&self.ready()?, account, order, partner_consent, reference)
    }
}
