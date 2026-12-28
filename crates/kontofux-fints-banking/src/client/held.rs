//! The async twin of [`crate::blocking`]'s held: the same calls with `async`.

use kontofux_fints::client::{Store, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{
    CancelDebitBatch, CancelDirectDebit, DebitBatches, DebitScheme, DeleteScheduledTransfer, DeleteStandingOrder,
    OrderReceipt, PendingTransfer, ReturnDirectDebit, ReturnReason, ReturnableDebit, ReturnableDebits, ScheduledDebit,
    ScheduledDebitBatch, ScheduledDebits, ScheduledTransfers, StandingOrder, StandingOrders, SuspendStandingOrder,
    Suspension,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::{OrderRef, SegmentId};

use super::{Bank, Stepped};
use crate::calls;
use crate::error::Error;
use crate::listed::Listed;
use crate::orders::{self, Effective, PreparedOrder};
use crate::period::Period;
use crate::plan;

impl<T: Transport, S: Store> Bank<T, S> {
    /// The async twin of [`blocking::Bank::scheduled_transfers`](crate::blocking::Bank::scheduled_transfers).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn scheduled_transfers(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<Listed<PendingTransfer>>, ScheduledTransfers> {
        let start = calls::scheduled_transfers(ScheduledTransfers::of(account), self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::scheduled_transfers_without_tan`](crate::blocking::Bank::scheduled_transfers_without_tan).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn scheduled_transfers_without_tan(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Result<Reply<Vec<Listed<PendingTransfer>>>, Error> {
        let start = calls::scheduled_transfers(ScheduledTransfers::of(account).without_tan(), self.max_pages());
        plan::unattended(self.drive(credentials, start).await, SegmentId::from_static("HKCSB"))
    }

    /// The async twin of [`blocking::Bank::standing_orders`](crate::blocking::Bank::standing_orders).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn standing_orders(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<Listed<StandingOrder>>, StandingOrders> {
        let start = calls::standing_orders(StandingOrders::of(account), self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::standing_orders_without_tan`](crate::blocking::Bank::standing_orders_without_tan).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn standing_orders_without_tan(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Result<Reply<Vec<Listed<StandingOrder>>>, Error> {
        let start = calls::standing_orders(StandingOrders::of(account).without_tan(), self.max_pages());
        plan::unattended(self.drive(credentials, start).await, SegmentId::from_static("HKCDB"))
    }

    /// The async twin of [`blocking::Bank::scheduled_debits`](crate::blocking::Bank::scheduled_debits).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn scheduled_debits(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        scheme: DebitScheme,
        period: Period,
    ) -> Stepped<Vec<ScheduledDebit>, ScheduledDebits> {
        let start = calls::scheduled_debits(account, scheme, period, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::cancel_debit`](crate::blocking::Bank::cancel_debit).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn cancel_debit(
        &mut self,
        credentials: &Credentials,
        debit: &ScheduledDebit,
    ) -> Stepped<OrderReceipt, CancelDirectDebit> {
        self.drive(credentials, calls::one(CancelDirectDebit::new(debit))).await
    }

    /// The async twin of [`blocking::Bank::debit_batches`](crate::blocking::Bank::debit_batches).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn debit_batches(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        scheme: DebitScheme,
        period: Period,
    ) -> Stepped<Vec<ScheduledDebitBatch>, DebitBatches> {
        let start = calls::debit_batches(account, scheme, period, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::cancel_debit_batch`](crate::blocking::Bank::cancel_debit_batch).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn cancel_debit_batch(
        &mut self,
        credentials: &Credentials,
        batch: &ScheduledDebitBatch,
    ) -> Stepped<OrderReceipt, CancelDebitBatch> {
        self.drive(credentials, calls::one(CancelDebitBatch::new(batch))).await
    }

    /// The async twin of [`blocking::Bank::returnable_debits`](crate::blocking::Bank::returnable_debits).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn returnable_debits(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        period: Period,
    ) -> Stepped<Vec<ReturnableDebit>, ReturnableDebits> {
        let start = calls::returnable_debits(account, period, self.max_pages());
        self.drive(credentials, start).await
    }
}

impl<T, S> Bank<T, S> {
    /// The async twin of [`blocking::Bank::prepare_debit_return`](crate::blocking::Bank::prepare_debit_return).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_debit_return(
        &mut self,
        debit: &ReturnableDebit,
        reason: Option<ReturnReason>,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<ReturnDirectDebit>, Error> {
        orders::return_debit(&self.ready()?, debit, reason, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_delete_scheduled`](crate::blocking::Bank::prepare_delete_scheduled).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_delete_scheduled(
        &mut self,
        pending: &PendingTransfer,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteScheduledTransfer>, Error> {
        orders::delete_scheduled(&self.ready()?, pending, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_delete_standing_order`](crate::blocking::Bank::prepare_delete_standing_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_delete_standing_order(
        &mut self,
        standing: &StandingOrder,
        effective: Effective,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteStandingOrder>, Error> {
        orders::delete_standing_order(&self.ready()?, standing, effective, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_suspend_standing_order`](crate::blocking::Bank::prepare_suspend_standing_order).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_suspend_standing_order(
        &mut self,
        standing: &StandingOrder,
        suspension: Suspension,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<SuspendStandingOrder>, Error> {
        orders::suspend_standing_order(&self.ready()?, standing, suspension, reference)
    }
}
