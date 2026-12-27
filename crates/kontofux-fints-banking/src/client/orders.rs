//! The async twin of [`crate::blocking`]'s orders: the same calls with `async`.

use kontofux_fints::client::{Store, Transport};
use kontofux_fints::env::Clock;
use kontofux_fints::op::{
    BatchDirectDebit, BatchTransfer, CreateStandingOrder, CreditTransfer, DirectDebit as DebitOrder, InternalTransfer,
    ModifyScheduledTransfer, ModifyStandingOrder, OrderReceipt, PendingTransfer, ScheduledTransfer, StandingOrder,
    StandingOrderSchedule,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::Date;

use super::{Bank, Stepped};
use crate::error::Error;
use crate::orders::{
    self, BatchOptions, DebitCollection, DirectDebit, Effective, PreparedOrder, Ready, Speed, Transfer, checks,
};
use crate::plan::Request;

impl<T, S> Bank<T, S> {
    /// What preparing an order needs: the state, today, a new document id
    /// and the record's figures.
    pub(super) fn ready(&mut self) -> Result<Ready<'_>, Error> {
        let id = checks::document_id(self.facade.clock.now(), |buffer| self.access.fill_random(buffer))?;
        let limit = self.access.setup().limits().max_order_records();
        let record = (self.access.accepted_orders().len(), self.access.orders_in_doubt().len(), limit);
        let (state, setup) = (self.access.state(), self.access.setup());
        Ok(Ready { state, setup, today: self.facade.today(), id, record })
    }

    /// The async twin of [`blocking::Bank::prepare_transfer`](crate::blocking::Bank::prepare_transfer).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_transfer(
        &mut self,
        account: &Account,
        transfer: &Transfer,
        speed: Speed,
    ) -> Result<PreparedOrder<CreditTransfer>, Error> {
        orders::transfer(&self.ready()?, account, transfer, speed)
    }

    /// The async twin of [`blocking::Bank::prepare_internal_transfer`](crate::blocking::Bank::prepare_internal_transfer).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_internal_transfer(
        &mut self,
        account: &Account,
        transfer: &Transfer,
    ) -> Result<PreparedOrder<InternalTransfer>, Error> {
        orders::internal(&self.ready()?, account, transfer)
    }

    /// The async twin of [`blocking::Bank::prepare_scheduled_transfer`](crate::blocking::Bank::prepare_scheduled_transfer).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_scheduled_transfer(
        &mut self,
        account: &Account,
        transfer: &Transfer,
        date: Date,
    ) -> Result<PreparedOrder<ScheduledTransfer>, Error> {
        orders::scheduled(&self.ready()?, account, transfer, date)
    }

    /// The async twin of [`blocking::Bank::prepare_change_scheduled`](crate::blocking::Bank::prepare_change_scheduled).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_change_scheduled(
        &mut self,
        pending: &PendingTransfer,
        transfer: &Transfer,
        date: Date,
    ) -> Result<PreparedOrder<ModifyScheduledTransfer>, Error> {
        orders::change_scheduled(&self.ready()?, pending, transfer, date)
    }

    /// The async twin of [`blocking::Bank::prepare_batch`](crate::blocking::Bank::prepare_batch).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_batch(
        &mut self,
        account: &Account,
        transfers: &[Transfer],
        options: BatchOptions,
    ) -> Result<PreparedOrder<BatchTransfer>, Error> {
        orders::batch(&self.ready()?, account, transfers, &options)
    }

    /// The async twin of [`blocking::Bank::prepare_standing_order`](crate::blocking::Bank::prepare_standing_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_standing_order(
        &mut self,
        account: &Account,
        transfer: &Transfer,
        schedule: StandingOrderSchedule,
    ) -> Result<PreparedOrder<CreateStandingOrder>, Error> {
        orders::standing_order(&self.ready()?, account, transfer, schedule)
    }

    /// The async twin of [`blocking::Bank::prepare_change_standing_order`](crate::blocking::Bank::prepare_change_standing_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_change_standing_order(
        &mut self,
        standing: &StandingOrder,
        transfer: &Transfer,
        schedule: StandingOrderSchedule,
        effective: Effective,
    ) -> Result<PreparedOrder<ModifyStandingOrder>, Error> {
        orders::change_standing_order(&self.ready()?, standing, transfer, schedule, effective)
    }

    /// The async twin of [`blocking::Bank::prepare_debit`](crate::blocking::Bank::prepare_debit).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_debit(
        &mut self,
        account: &Account,
        collection: &DebitCollection,
        debit: &DirectDebit,
    ) -> Result<PreparedOrder<DebitOrder>, Error> {
        orders::debit(&self.ready()?, account, collection, debit)
    }

    /// The async twin of [`blocking::Bank::prepare_debits`](crate::blocking::Bank::prepare_debits).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_debits(
        &mut self,
        account: &Account,
        collection: &DebitCollection,
        debits: &[DirectDebit],
    ) -> Result<PreparedOrder<BatchDirectDebit>, Error> {
        orders::debits(&self.ready()?, account, collection, debits)
    }
}

impl<T: Transport, S: Store> Bank<T, S> {
    /// The async twin of [`blocking::Bank::submit`](crate::blocking::Bank::submit).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn submit<O: Request<Value = OrderReceipt>>(
        &mut self,
        credentials: &Credentials,
        order: PreparedOrder<O>,
    ) -> Stepped<OrderReceipt, O> {
        let limit = self.access.setup().limits().max_order_records();
        let record = (self.access.accepted_orders().len(), self.access.orders_in_doubt().len(), limit);
        let start = orders::submit(
            self.access.setup().access(),
            self.access.state(),
            record,
            order,
            &self.facade,
            self.max_pages(),
        );
        self.drive(credentials, start).await
    }
}
