//! One interface over both facades, so that every contract is checked
//! against `blocking::Bank` and `client::Bank` with one test body.
//!
//! Each method forwards to the method of the same name of the facade,
//! unchanged; for the async facade through the testkit's runtime-free
//! `block_on`. Nothing here adds behaviour.

use kontofux_fints_banking::ops::{
    Accounts, AddTrustedPayee, Balance, Balances, BatchDirectDebit, BatchTransfer, CancelDebitBatch, CancelDirectDebit,
    ChangeExemptionOrder, ChangePin, ChangeTrustedPayee, CreateExemptionOrder, CreateStandingOrder, CreditTransfer,
    DebitBatches, DebitScheme, DeleteExemptionOrder, DeleteScheduledTransfer, DeleteStandingOrder, DepotStatement,
    DepotTransactions, DirectDebit as DebitOrder, ElectronicStatements, ExemptionOrders, InstantPaymentStatus,
    InstantStatus, InternalTransfer, LockPin, Login, ModifyScheduledTransfer, ModifyStandingOrder, Operation,
    PendingTransactions, PendingTransfer, RecipientAccounts, RemoveTrustedPayee, ReturnDirectDebit, ReturnableDebits,
    ScheduledDebit, ScheduledDebitBatch, ScheduledDebits, ScheduledTransfer, ScheduledTransfers, SecuritiesOrderState,
    SecuritiesOrders, StandingOrder, StandingOrderSchedule, StandingOrders, Statement, StatementOverview,
    StatementSummary, SuspendStandingOrder, Suspension, Synchronize, TanMedia, TrustedPayees, UnlockPin,
};
use kontofux_fints_banking::{
    Account, AnyChallenge, BatchOptions, CancelToken, Capabilities, Credentials, Date, DebitCollection, DepotActivity,
    DirectDebit, Documents, Effective, Error, ExemptionOrder, ExemptionOrderDetails, Holdings, Intent, IntentId,
    Listed, OrderId, OrderReceipt, OrderRef, Period, Pin, PreparedOrder, RecipientAccount, Reply, Request, Resume,
    ReturnReason, ReturnableDebit, Speed, Step, SyncSummary, TanMedium, TanMethod, TanMethodId, Transactions, Transfer,
    TrustedPayee, TrustedPayeeDetails,
};
use kontofux_fints_testkit::executor::block_on;

/// The result of a call that may need the user.
pub type Stepped<T, O> = Result<Step<Reply<T>, O>, Error>;

/// The public API of a `Bank`, as both facades have it.
pub trait Facade {
    fn synchronize(&mut self, c: &Credentials) -> Stepped<SyncSummary, Synchronize>;
    fn tan_media(&mut self, c: &Credentials) -> Stepped<Vec<TanMedium>, TanMedia>;
    fn login(&mut self, c: &Credentials) -> Stepped<(), Login>;
    fn logout(&mut self, c: &Credentials) -> Result<Reply<()>, Error>;
    fn change_pin(&mut self, c: &Credentials, new_pin: Pin) -> Stepped<Credentials, ChangePin>;
    fn lock_pin(&mut self, c: &Credentials) -> Stepped<(), LockPin>;
    fn unlock_pin(&mut self, c: &Credentials) -> Stepped<(), UnlockPin>;
    fn accounts(&mut self, c: &Credentials) -> Stepped<Vec<Account>, Accounts>;
    fn balance(&mut self, c: &Credentials, account: &Account) -> Stepped<Balances, Balance>;
    fn recipient_accounts(&mut self, c: &Credentials, a: &Account)
    -> Stepped<Vec<RecipientAccount>, RecipientAccounts>;
    fn transactions(&mut self, c: &Credentials, account: &Account, period: Period) -> Stepped<Transactions, Statement>;
    fn transactions_with_pending(
        &mut self,
        c: &Credentials,
        a: &Account,
        p: Period,
    ) -> Stepped<Transactions, Statement>;
    fn pending_transactions(&mut self, c: &Credentials, a: &Account) -> Stepped<Transactions, PendingTransactions>;
    fn statement_overview(&mut self, c: &Credentials, a: &Account)
    -> Stepped<Vec<StatementSummary>, StatementOverview>;
    fn statement_documents(&mut self, c: &Credentials, account: &Account) -> Stepped<Documents, ElectronicStatements>;
    fn acknowledge_documents(&mut self, c: &Credentials, documents: &Documents) -> Result<Reply<()>, Error>;
    fn holdings(&mut self, c: &Credentials, depot: &Account) -> Stepped<Holdings, DepotStatement>;
    fn depot_transactions(
        &mut self,
        c: &Credentials,
        d: &Account,
        p: Period,
    ) -> Stepped<DepotActivity, DepotTransactions>;
    fn securities_orders(
        &mut self,
        c: &Credentials,
        d: &Account,
    ) -> Stepped<Vec<SecuritiesOrderState>, SecuritiesOrders>;
    fn instant_status(
        &mut self,
        c: &Credentials,
        a: &Account,
        id: &OrderId,
    ) -> Stepped<InstantPaymentStatus, InstantStatus>;
    fn instant_status_without_tan(
        &mut self,
        c: &Credentials,
        a: &Account,
        id: &OrderId,
    ) -> Result<Reply<InstantPaymentStatus>, Error>;
    fn scheduled_transfers(
        &mut self,
        c: &Credentials,
        a: &Account,
    ) -> Stepped<Vec<Listed<PendingTransfer>>, ScheduledTransfers>;
    fn scheduled_transfers_without_tan(
        &mut self,
        c: &Credentials,
        a: &Account,
    ) -> Result<Reply<Vec<Listed<PendingTransfer>>>, Error>;
    fn standing_orders(&mut self, c: &Credentials, a: &Account) -> Stepped<Vec<Listed<StandingOrder>>, StandingOrders>;
    fn standing_orders_without_tan(
        &mut self,
        c: &Credentials,
        a: &Account,
    ) -> Result<Reply<Vec<Listed<StandingOrder>>>, Error>;
    fn scheduled_debits(
        &mut self,
        c: &Credentials,
        a: &Account,
        scheme: DebitScheme,
        p: Period,
    ) -> Stepped<Vec<ScheduledDebit>, ScheduledDebits>;
    fn cancel_debit(&mut self, c: &Credentials, d: &ScheduledDebit) -> Stepped<OrderReceipt, CancelDirectDebit>;
    fn debit_batches(
        &mut self,
        c: &Credentials,
        a: &Account,
        scheme: DebitScheme,
        p: Period,
    ) -> Stepped<Vec<ScheduledDebitBatch>, DebitBatches>;
    fn cancel_debit_batch(
        &mut self,
        c: &Credentials,
        b: &ScheduledDebitBatch,
    ) -> Stepped<OrderReceipt, CancelDebitBatch>;
    fn returnable_debits(
        &mut self,
        c: &Credentials,
        a: &Account,
        p: Period,
    ) -> Stepped<Vec<ReturnableDebit>, ReturnableDebits>;
    fn prepare_debit_return(
        &mut self,
        d: &ReturnableDebit,
        why: Option<ReturnReason>,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<ReturnDirectDebit>, Error>;
    fn trusted_payees(&mut self, c: &Credentials, a: &Account) -> Stepped<Vec<TrustedPayee>, TrustedPayees>;
    fn prepare_add_trusted_payee(
        &mut self,
        a: &Account,
        d: &TrustedPayeeDetails,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<AddTrustedPayee>, Error>;
    fn prepare_change_trusted_payee(
        &mut self,
        a: &Account,
        e: &TrustedPayee,
        d: &TrustedPayeeDetails,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<ChangeTrustedPayee>, Error>;
    fn prepare_remove_trusted_payee(
        &mut self,
        a: &Account,
        e: &TrustedPayee,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<RemoveTrustedPayee>, Error>;
    fn exemption_orders(&mut self, c: &Credentials, years: &[u16]) -> Stepped<Vec<ExemptionOrder>, ExemptionOrders>;
    fn prepare_exemption_order(
        &mut self,
        a: &Account,
        d: &ExemptionOrderDetails,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<CreateExemptionOrder>, Error>;
    fn prepare_change_exemption_order(
        &mut self,
        a: &Account,
        o: &ExemptionOrder,
        d: &ExemptionOrderDetails,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<ChangeExemptionOrder>, Error>;
    fn prepare_delete_exemption_order(
        &mut self,
        a: &Account,
        o: &ExemptionOrder,
        partner: bool,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteExemptionOrder>, Error>;
    fn prepare_transfer(&mut self, a: &Account, t: &Transfer, s: Speed)
    -> Result<PreparedOrder<CreditTransfer>, Error>;
    fn prepare_internal_transfer(
        &mut self,
        a: &Account,
        t: &Transfer,
    ) -> Result<PreparedOrder<InternalTransfer>, Error>;
    fn prepare_scheduled_transfer(
        &mut self,
        a: &Account,
        t: &Transfer,
        date: Date,
    ) -> Result<PreparedOrder<ScheduledTransfer>, Error>;
    fn prepare_change_scheduled(
        &mut self,
        p: &PendingTransfer,
        t: &Transfer,
        date: Date,
    ) -> Result<PreparedOrder<ModifyScheduledTransfer>, Error>;
    fn prepare_batch(
        &mut self,
        a: &Account,
        t: &[Transfer],
        o: BatchOptions,
    ) -> Result<PreparedOrder<BatchTransfer>, Error>;
    fn prepare_standing_order(
        &mut self,
        a: &Account,
        t: &Transfer,
        s: StandingOrderSchedule,
    ) -> Result<PreparedOrder<CreateStandingOrder>, Error>;
    fn prepare_change_standing_order(
        &mut self,
        o: &StandingOrder,
        t: &Transfer,
        s: StandingOrderSchedule,
        e: Effective,
    ) -> Result<PreparedOrder<ModifyStandingOrder>, Error>;
    fn prepare_delete_scheduled(
        &mut self,
        p: &PendingTransfer,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteScheduledTransfer>, Error>;
    fn prepare_delete_standing_order(
        &mut self,
        o: &StandingOrder,
        e: Effective,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteStandingOrder>, Error>;
    fn prepare_suspend_standing_order(
        &mut self,
        o: &StandingOrder,
        s: Suspension,
        r: Option<OrderRef>,
    ) -> Result<PreparedOrder<SuspendStandingOrder>, Error>;
    fn prepare_debit(
        &mut self,
        a: &Account,
        c: &DebitCollection,
        d: &DirectDebit,
    ) -> Result<PreparedOrder<DebitOrder>, Error>;
    fn prepare_debits(
        &mut self,
        a: &Account,
        c: &DebitCollection,
        d: &[DirectDebit],
    ) -> Result<PreparedOrder<BatchDirectDebit>, Error>;
    fn submit<O: Request<Value = OrderReceipt>>(
        &mut self,
        c: &Credentials,
        o: PreparedOrder<O>,
    ) -> Stepped<OrderReceipt, O>;
    fn resume<O: Request>(&mut self, c: &Credentials, resume: Resume<O>) -> Stepped<O::Value, O>;
    fn execute<O: Operation>(&mut self, c: &Credentials, op: O) -> Stepped<O::Output, O>;
    fn resume_execute<O: Operation>(&mut self, c: &Credentials, resume: Resume<O>) -> Stepped<O::Output, O>;
    fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error>;
    fn resolve(&mut self, id: IntentId) -> Result<bool, Error>;
    fn discard_challenge(&mut self) -> Result<bool, Error>;
    fn accepted_orders(&self) -> &[Intent];
    fn orders_in_doubt(&self) -> &[Intent];
    fn capabilities(&self) -> Capabilities<'_>;
    fn pending_challenge(&self) -> Option<AnyChallenge>;
    fn is_logged_in(&self) -> bool;
    fn depots(&self) -> Vec<Account>;
    fn known_accounts(&self) -> &[Account];
    fn tan_methods(&self) -> &[TanMethod];
    fn tan_method_required(&self) -> bool;
    fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), Error>;
    fn state_bytes(&mut self) -> Vec<u8>;
    fn state_changed(&self) -> bool;
    fn set_cancel_token(&mut self, token: CancelToken);
}

/// Implements [`Facade`] for one facade; `$run` turns a call's result into
/// a value (identity for blocking, `block_on` for async).
macro_rules! facade {
    ($bank:ty, $store:path, $run:path) => {
        impl<S: $store> Facade for $bank {
            fn synchronize(&mut self, c: &Credentials) -> Stepped<SyncSummary, Synchronize> {
                $run(self.synchronize(c))
            }
            fn tan_media(&mut self, c: &Credentials) -> Stepped<Vec<TanMedium>, TanMedia> {
                $run(self.tan_media(c))
            }
            fn login(&mut self, c: &Credentials) -> Stepped<(), Login> {
                $run(self.login(c))
            }
            fn logout(&mut self, c: &Credentials) -> Result<Reply<()>, Error> {
                $run(self.logout(c))
            }
            fn change_pin(&mut self, c: &Credentials, new_pin: Pin) -> Stepped<Credentials, ChangePin> {
                $run(self.change_pin(c, new_pin))
            }
            fn lock_pin(&mut self, c: &Credentials) -> Stepped<(), LockPin> {
                $run(self.lock_pin(c))
            }
            fn unlock_pin(&mut self, c: &Credentials) -> Stepped<(), UnlockPin> {
                $run(self.unlock_pin(c))
            }
            fn accounts(&mut self, c: &Credentials) -> Stepped<Vec<Account>, Accounts> {
                $run(self.accounts(c))
            }
            fn balance(&mut self, c: &Credentials, account: &Account) -> Stepped<Balances, Balance> {
                $run(self.balance(c, account))
            }
            fn recipient_accounts(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Stepped<Vec<RecipientAccount>, RecipientAccounts> {
                $run(self.recipient_accounts(c, a))
            }
            fn transactions(&mut self, c: &Credentials, a: &Account, p: Period) -> Stepped<Transactions, Statement> {
                $run(self.transactions(c, a, p))
            }
            fn transactions_with_pending(
                &mut self,
                c: &Credentials,
                a: &Account,
                p: Period,
            ) -> Stepped<Transactions, Statement> {
                $run(self.transactions_with_pending(c, a, p))
            }
            fn pending_transactions(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Stepped<Transactions, PendingTransactions> {
                $run(self.pending_transactions(c, a))
            }
            fn statement_overview(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Stepped<Vec<StatementSummary>, StatementOverview> {
                $run(self.statement_overview(c, a))
            }
            fn statement_documents(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Stepped<Documents, ElectronicStatements> {
                $run(self.statement_documents(c, a))
            }
            fn acknowledge_documents(&mut self, c: &Credentials, d: &Documents) -> Result<Reply<()>, Error> {
                $run(self.acknowledge_documents(c, d))
            }
            fn holdings(&mut self, c: &Credentials, d: &Account) -> Stepped<Holdings, DepotStatement> {
                $run(self.holdings(c, d))
            }
            fn depot_transactions(
                &mut self,
                c: &Credentials,
                d: &Account,
                p: Period,
            ) -> Stepped<DepotActivity, DepotTransactions> {
                $run(self.depot_transactions(c, d, p))
            }
            fn securities_orders(
                &mut self,
                c: &Credentials,
                d: &Account,
            ) -> Stepped<Vec<SecuritiesOrderState>, SecuritiesOrders> {
                $run(self.securities_orders(c, d))
            }
            fn instant_status(
                &mut self,
                c: &Credentials,
                a: &Account,
                id: &OrderId,
            ) -> Stepped<InstantPaymentStatus, InstantStatus> {
                $run(self.instant_status(c, a, id))
            }
            fn instant_status_without_tan(
                &mut self,
                c: &Credentials,
                a: &Account,
                id: &OrderId,
            ) -> Result<Reply<InstantPaymentStatus>, Error> {
                $run(self.instant_status_without_tan(c, a, id))
            }
            fn scheduled_transfers(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Stepped<Vec<Listed<PendingTransfer>>, ScheduledTransfers> {
                $run(self.scheduled_transfers(c, a))
            }
            fn standing_orders(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Stepped<Vec<Listed<StandingOrder>>, StandingOrders> {
                $run(self.standing_orders(c, a))
            }
            fn scheduled_transfers_without_tan(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Result<Reply<Vec<Listed<PendingTransfer>>>, Error> {
                $run(self.scheduled_transfers_without_tan(c, a))
            }
            fn standing_orders_without_tan(
                &mut self,
                c: &Credentials,
                a: &Account,
            ) -> Result<Reply<Vec<Listed<StandingOrder>>>, Error> {
                $run(self.standing_orders_without_tan(c, a))
            }
            fn scheduled_debits(
                &mut self,
                c: &Credentials,
                a: &Account,
                scheme: DebitScheme,
                p: Period,
            ) -> Stepped<Vec<ScheduledDebit>, ScheduledDebits> {
                $run(self.scheduled_debits(c, a, scheme, p))
            }
            fn cancel_debit(
                &mut self,
                c: &Credentials,
                d: &ScheduledDebit,
            ) -> Stepped<OrderReceipt, CancelDirectDebit> {
                $run(self.cancel_debit(c, d))
            }
            fn debit_batches(
                &mut self,
                c: &Credentials,
                a: &Account,
                scheme: DebitScheme,
                p: Period,
            ) -> Stepped<Vec<ScheduledDebitBatch>, DebitBatches> {
                $run(self.debit_batches(c, a, scheme, p))
            }
            fn cancel_debit_batch(
                &mut self,
                c: &Credentials,
                b: &ScheduledDebitBatch,
            ) -> Stepped<OrderReceipt, CancelDebitBatch> {
                $run(self.cancel_debit_batch(c, b))
            }
            fn returnable_debits(
                &mut self,
                c: &Credentials,
                a: &Account,
                p: Period,
            ) -> Stepped<Vec<ReturnableDebit>, ReturnableDebits> {
                $run(self.returnable_debits(c, a, p))
            }
            fn prepare_debit_return(
                &mut self,
                d: &ReturnableDebit,
                why: Option<ReturnReason>,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<ReturnDirectDebit>, Error> {
                self.prepare_debit_return(d, why, r)
            }
            fn trusted_payees(&mut self, c: &Credentials, a: &Account) -> Stepped<Vec<TrustedPayee>, TrustedPayees> {
                $run(self.trusted_payees(c, a))
            }
            fn prepare_add_trusted_payee(
                &mut self,
                a: &Account,
                d: &TrustedPayeeDetails,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<AddTrustedPayee>, Error> {
                self.prepare_add_trusted_payee(a, d, r)
            }
            fn prepare_change_trusted_payee(
                &mut self,
                a: &Account,
                e: &TrustedPayee,
                d: &TrustedPayeeDetails,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<ChangeTrustedPayee>, Error> {
                self.prepare_change_trusted_payee(a, e, d, r)
            }
            fn prepare_remove_trusted_payee(
                &mut self,
                a: &Account,
                e: &TrustedPayee,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<RemoveTrustedPayee>, Error> {
                self.prepare_remove_trusted_payee(a, e, r)
            }
            fn exemption_orders(
                &mut self,
                c: &Credentials,
                years: &[u16],
            ) -> Stepped<Vec<ExemptionOrder>, ExemptionOrders> {
                $run(self.exemption_orders(c, years))
            }
            fn prepare_exemption_order(
                &mut self,
                a: &Account,
                d: &ExemptionOrderDetails,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<CreateExemptionOrder>, Error> {
                self.prepare_exemption_order(a, d, r)
            }
            fn prepare_change_exemption_order(
                &mut self,
                a: &Account,
                o: &ExemptionOrder,
                d: &ExemptionOrderDetails,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<ChangeExemptionOrder>, Error> {
                self.prepare_change_exemption_order(a, o, d, r)
            }
            fn prepare_delete_exemption_order(
                &mut self,
                a: &Account,
                o: &ExemptionOrder,
                partner: bool,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<DeleteExemptionOrder>, Error> {
                self.prepare_delete_exemption_order(a, o, partner, r)
            }
            fn prepare_transfer(
                &mut self,
                a: &Account,
                t: &Transfer,
                s: Speed,
            ) -> Result<PreparedOrder<CreditTransfer>, Error> {
                self.prepare_transfer(a, t, s)
            }
            fn prepare_internal_transfer(
                &mut self,
                a: &Account,
                t: &Transfer,
            ) -> Result<PreparedOrder<InternalTransfer>, Error> {
                self.prepare_internal_transfer(a, t)
            }
            fn prepare_scheduled_transfer(
                &mut self,
                a: &Account,
                t: &Transfer,
                date: Date,
            ) -> Result<PreparedOrder<ScheduledTransfer>, Error> {
                self.prepare_scheduled_transfer(a, t, date)
            }
            fn prepare_change_scheduled(
                &mut self,
                p: &PendingTransfer,
                t: &Transfer,
                date: Date,
            ) -> Result<PreparedOrder<ModifyScheduledTransfer>, Error> {
                self.prepare_change_scheduled(p, t, date)
            }
            fn prepare_batch(
                &mut self,
                a: &Account,
                t: &[Transfer],
                o: BatchOptions,
            ) -> Result<PreparedOrder<BatchTransfer>, Error> {
                self.prepare_batch(a, t, o)
            }
            fn prepare_standing_order(
                &mut self,
                a: &Account,
                t: &Transfer,
                s: StandingOrderSchedule,
            ) -> Result<PreparedOrder<CreateStandingOrder>, Error> {
                self.prepare_standing_order(a, t, s)
            }
            fn prepare_change_standing_order(
                &mut self,
                o: &StandingOrder,
                t: &Transfer,
                s: StandingOrderSchedule,
                e: Effective,
            ) -> Result<PreparedOrder<ModifyStandingOrder>, Error> {
                self.prepare_change_standing_order(o, t, s, e)
            }
            fn prepare_delete_scheduled(
                &mut self,
                p: &PendingTransfer,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<DeleteScheduledTransfer>, Error> {
                self.prepare_delete_scheduled(p, r)
            }
            fn prepare_delete_standing_order(
                &mut self,
                o: &StandingOrder,
                e: Effective,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<DeleteStandingOrder>, Error> {
                self.prepare_delete_standing_order(o, e, r)
            }
            fn prepare_suspend_standing_order(
                &mut self,
                o: &StandingOrder,
                s: Suspension,
                r: Option<OrderRef>,
            ) -> Result<PreparedOrder<SuspendStandingOrder>, Error> {
                self.prepare_suspend_standing_order(o, s, r)
            }
            fn prepare_debit(
                &mut self,
                a: &Account,
                c: &DebitCollection,
                d: &DirectDebit,
            ) -> Result<PreparedOrder<DebitOrder>, Error> {
                self.prepare_debit(a, c, d)
            }
            fn prepare_debits(
                &mut self,
                a: &Account,
                c: &DebitCollection,
                d: &[DirectDebit],
            ) -> Result<PreparedOrder<BatchDirectDebit>, Error> {
                self.prepare_debits(a, c, d)
            }
            fn submit<O: Request<Value = OrderReceipt>>(
                &mut self,
                c: &Credentials,
                o: PreparedOrder<O>,
            ) -> Stepped<OrderReceipt, O> {
                $run(self.submit(c, o))
            }
            fn resume<O: Request>(&mut self, c: &Credentials, resume: Resume<O>) -> Stepped<O::Value, O> {
                $run(self.resume(c, resume))
            }
            fn execute<O: Operation>(&mut self, c: &Credentials, op: O) -> Stepped<O::Output, O> {
                $run(self.execute(c, op))
            }
            fn resume_execute<O: Operation>(&mut self, c: &Credentials, resume: Resume<O>) -> Stepped<O::Output, O> {
                $run(self.resume_execute(c, resume))
            }
            fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
                $run(self.acknowledge(id))
            }
            fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
                $run(self.resolve(id))
            }
            fn discard_challenge(&mut self) -> Result<bool, Error> {
                $run(self.discard_challenge())
            }
            fn accepted_orders(&self) -> &[Intent] {
                self.accepted_orders()
            }
            fn capabilities(&self) -> Capabilities<'_> {
                self.capabilities()
            }
            fn orders_in_doubt(&self) -> &[Intent] {
                self.orders_in_doubt()
            }
            fn pending_challenge(&self) -> Option<AnyChallenge> {
                self.pending_challenge()
            }
            fn is_logged_in(&self) -> bool {
                self.is_logged_in()
            }
            fn depots(&self) -> Vec<Account> {
                self.depots()
            }
            fn known_accounts(&self) -> &[Account] {
                self.known_accounts()
            }
            fn tan_methods(&self) -> &[TanMethod] {
                self.tan_methods()
            }
            fn tan_method_required(&self) -> bool {
                self.tan_method_required()
            }
            fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), Error> {
                self.select_tan_method(id)
            }
            fn state_bytes(&mut self) -> Vec<u8> {
                self.state_bytes()
            }
            fn state_changed(&self) -> bool {
                self.state_changed()
            }
            fn set_cancel_token(&mut self, token: CancelToken) {
                self.set_cancel_token(token)
            }
        }
    };
}

/// A blocking call's result as it is.
fn now<T>(value: T) -> T {
    value
}

facade!(kontofux_fints_banking::blocking::Bank<kontofux_fints_testkit::bank::MockBank, S>, kontofux_fints::blocking::Store, now);
facade!(kontofux_fints_banking::client::Bank<kontofux_fints_testkit::bank::MockBank, S>, kontofux_fints::client::Store, block_on);
