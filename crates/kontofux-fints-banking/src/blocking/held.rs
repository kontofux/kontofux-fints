//! Orders the bank holds: scheduled transfers, standing orders, pending
//! direct debits and batches, listed, deleted, suspended, cancelled.
//! Deletions and suspensions of transfers and standing orders are orders
//! like any other: prepared here, submitted with `submit`.

use kontofux_fints::blocking::{Store, Transport};
use kontofux_fints::op::{
    CancelDebitBatch, CancelDirectDebit, DebitBatches, DebitScheme, DeleteScheduledTransfer, DeleteStandingOrder,
    OrderReceipt, PendingTransfer, ScheduledDebit, ScheduledDebitBatch, ScheduledDebits, ScheduledTransfers,
    StandingOrder, StandingOrders, SuspendStandingOrder, Suspension,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::OrderRef;

use super::{Bank, Stepped};
use crate::calls;
use crate::error::Error;
use crate::listed::Listed;
use crate::orders::{self, Effective, PreparedOrder};
use crate::period::Period;

impl<T: Transport, S: Store> Bank<T, S> {
    /// The pending scheduled transfers of `account` (`HKCSB`), all pages,
    /// each with what it pays and when, read from its document
    /// ([`Listed`]): to change one ([`Bank::prepare_change_scheduled`]) or
    /// delete it ([`Bank::prepare_delete_scheduled`]).
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`],
    /// nothing sent; [`Error::Incomplete`]; the bank's refusals. A
    /// document that cannot be read is no error: the transfer is listed
    /// with [`Listed::problem`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Iban, Step, Transfer};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.scheduled_transfers(&credentials, &account)? {
    ///     for pending in reply.value() {
    ///         if let Some(payment) = pending.payment() {
    ///             println!("{} to {} on {:?}", payment.amount(), payment.name(), pending.execution_date());
    ///         }
    ///         let later = Transfer::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("90")?);
    ///         let change = bank.prepare_change_scheduled(pending.order(), &later, fixtures::date(2, 2))?;
    ///         bank.submit(&credentials, change)?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn scheduled_transfers(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<Listed<PendingTransfer>>, ScheduledTransfers> {
        let start = calls::scheduled_transfers(account, self.max_pages());
        self.drive(credentials, start)
    }

    /// The standing orders of `account` (`HKCDB`), all pages, each with
    /// what it pays read from its document ([`Listed`]): to change
    /// ([`Bank::prepare_change_standing_order`]), suspend
    /// ([`Bank::prepare_suspend_standing_order`]) or delete one
    /// ([`Bank::prepare_delete_standing_order`]).
    ///
    /// # Errors
    ///
    /// As [`Bank::scheduled_transfers`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Effective, Step};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.standing_orders(&credentials, &account)? {
    ///     for standing in reply.value() {
    ///         if let Some(transfer) = standing.to_transfer() {
    ///             let schedule = standing.order().schedule().clone();
    ///             let change = bank.prepare_change_standing_order(standing.order(), &transfer, schedule, Effective::Now)?;
    ///         }
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn standing_orders(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<Listed<StandingOrder>>, StandingOrders> {
        let start = calls::standing_orders(account, self.max_pages());
        self.drive(credentials, start)
    }

    /// The pending single direct debits of `account` in `scheme`, collected
    /// within `period` (`HKDBS`, `HKBBS`), all pages. A limited period
    /// needs the bank's consent ("Zeitraum möglich"); `Period::all()`
    /// always works.
    ///
    /// # Errors
    ///
    /// As [`Bank::scheduled_transfers`]; [`Error::NotOffered`] for a period
    /// the bank does not allow.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Period, Step, ops::DebitScheme};
    /// # let scenario = Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008()]);
    /// # let mock = MockBank::new(scenario);
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.scheduled_debits(&credentials, &account, DebitScheme::Core, Period::all())? {
    ///     for debit in reply.value() {
    ///         bank.cancel_debit(&credentials, debit)?;
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn scheduled_debits(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        scheme: DebitScheme,
        period: Period,
    ) -> Stepped<Vec<ScheduledDebit>, ScheduledDebits> {
        let start = calls::scheduled_debits(account, scheme, period, self.max_pages());
        self.drive(credentials, start)
    }

    /// Cancels a pending direct debit the bank listed (`HKDSL`, `HKBSL`).
    ///
    /// # Errors
    ///
    /// As [`Bank::submit`](Bank::submit).
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Period, Step, ops::DebitScheme};
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008()]));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// if let Step::Done(reply) = bank.scheduled_debits(&credentials, &bank.known_accounts()[0].clone(), DebitScheme::Core, Period::all())? {
    ///     for debit in reply.value() {
    ///         bank.cancel_debit(&credentials, debit)?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn cancel_debit(
        &mut self,
        credentials: &Credentials,
        debit: &ScheduledDebit,
    ) -> Stepped<OrderReceipt, CancelDirectDebit> {
        self.drive(credentials, calls::one(CancelDirectDebit::new(debit)))
    }

    /// The pending batches of direct debits of `account` in `scheme`,
    /// collected within `period` (`HKDMB`, `HKBMB`).
    ///
    /// # Errors
    ///
    /// As [`Bank::scheduled_debits`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Period, Step, ops::DebitScheme};
    /// # let scenario = Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008()]);
    /// # let mock = MockBank::new(scenario);
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.debit_batches(&credentials, &account, DebitScheme::Core, Period::all())? {
    ///     for batch in reply.value() {
    ///         bank.cancel_debit_batch(&credentials, batch)?;
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn debit_batches(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        scheme: DebitScheme,
        period: Period,
    ) -> Stepped<Vec<ScheduledDebitBatch>, DebitBatches> {
        let start = calls::debit_batches(account, scheme, period, self.max_pages());
        self.drive(credentials, start)
    }

    /// Cancels a pending batch of direct debits the bank listed (`HKDML`,
    /// `HKBML`).
    ///
    /// # Errors
    ///
    /// As [`Bank::submit`](Bank::submit).
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Period, Step, ops::DebitScheme};
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008()]));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// if let Step::Done(reply) = bank.debit_batches(&credentials, &bank.known_accounts()[0].clone(), DebitScheme::Core, Period::all())? {
    ///     for batch in reply.value() {
    ///         bank.cancel_debit_batch(&credentials, batch)?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn cancel_debit_batch(
        &mut self,
        credentials: &Credentials,
        batch: &ScheduledDebitBatch,
    ) -> Stepped<OrderReceipt, CancelDebitBatch> {
        self.drive(credentials, calls::one(CancelDebitBatch::new(batch)))
    }
}

impl<T, S> Bank<T, S> {
    /// Prepares the deletion of a scheduled transfer (`HKCSL`
    /// [Messages C.10.2.2.4]): one the bank listed
    /// ([`Bank::scheduled_transfers`]), or one known by its id
    /// ([`PendingTransfer::from_order_id`], with the document it was listed
    /// with where the bank asks for the transfer's data). `reference` names
    /// the order in the record ([`Bank::accepted_orders`]). Nothing is sent:
    /// show [`PreparedOrder::summary`] (what the transfer pays, as listed),
    /// then [`Bank::submit`] it.
    ///
    /// # Errors
    ///
    /// Nothing is sent in any case: [`Error::Setup`] before synchronisation;
    /// [`Error::OrdersUnsettled`] while the record is full;
    /// [`Error::NotOffered`] where the bank does not offer the deletion, the
    /// transfer has no id, or the bank asks for a document the transfer
    /// does not have.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.scheduled_transfers(&credentials, &account)? {
    ///     for pending in reply.value() {
    ///         let deletion = bank.prepare_delete_scheduled(pending.order(), Some(fixtures::order_ref(1)))?;
    ///         bank.submit(&credentials, deletion)?;
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_delete_scheduled(
        &mut self,
        pending: &PendingTransfer,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteScheduledTransfer>, Error> {
        orders::delete_scheduled(&self.ready()?, pending, reference)
    }

    /// Prepares the deletion of a standing order (`HKCDL` [Messages
    /// C.10.2.3.6]): at once ([`Effective::Now`]) or, where the bank allows
    /// it, from an execution date on ([`Effective::From`]). The order is one
    /// the bank listed ([`Bank::standing_orders`]) or one known by its id,
    /// as for [`Bank::prepare_delete_scheduled`].
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_delete_scheduled`]; [`Error::NotOffered`] for a
    /// dated deletion the bank does not allow; [`Error::DateOutOfRange`]
    /// for a date outside its lead days for deletions.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Effective, Step};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.standing_orders(&credentials, &account)? {
    ///     for standing in reply.value() {
    ///         let deletion = bank.prepare_delete_standing_order(standing.order(), Effective::Now, None)?;
    ///         bank.submit(&credentials, deletion)?;
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_delete_standing_order(
        &mut self,
        standing: &StandingOrder,
        effective: Effective,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteStandingOrder>, Error> {
        orders::delete_standing_order(&self.ready()?, standing, effective, reference)
    }

    /// Prepares the suspension of a standing order the bank listed
    /// (`HKCDU` [Messages C.10.2.3.3]), where it says the order can be
    /// suspended ([`StandingOrder::suspendable`]); what `HICDUS` forbids
    /// (a dated or yearly suspension, another amount) is refused here.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_delete_scheduled`]; [`Error::NotOffered`] for an
    /// order without its listed document or a suspension the bank does not
    /// allow.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Step, ops::Suspension};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.standing_orders(&credentials, &account)? {
    ///     for standing in reply.value().iter().filter(|listed| listed.order().suspendable() == Some(true)) {
    ///         let suspension = bank.prepare_suspend_standing_order(standing.order(), Suspension::times(2)?, None)?;
    ///         bank.submit(&credentials, suspension)?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_suspend_standing_order(
        &mut self,
        standing: &StandingOrder,
        suspension: Suspension,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<SuspendStandingOrder>, Error> {
        orders::suspend_standing_order(&self.ready()?, standing, suspension, reference)
    }
}
