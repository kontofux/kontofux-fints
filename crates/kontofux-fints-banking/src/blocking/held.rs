//! Orders the bank holds: scheduled transfers, standing orders, pending
//! direct debits and batches, listed, deleted, suspended, cancelled.
//! Deletions and suspensions of transfers and standing orders are orders
//! like any other: prepared here, submitted with `submit`.

use kontofux_fints::blocking::{Store, Transport};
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
        let start = calls::scheduled_transfers(ScheduledTransfers::of(account), self.max_pages());
        self.drive(credentials, start)
    }

    /// [`Bank::scheduled_transfers`] for a list the user did not ask for, as
    /// with a synchronisation in the background: never a challenge, so that
    /// no message and no approval reaches the user's phone. The reply holds
    /// what the bank said as well (3010: it has none).
    ///
    /// Where the bank's `HIPINS` demands a TAN for the list nothing is sent,
    /// even if this bank would have waived it: only the bank knows that. A
    /// bank that demands one against its `HIPINS` (9075) is not asked again
    /// with one, and from then on not at all by this call. An application
    /// keeps what it has of the list then, and reads it with
    /// [`Bank::scheduled_transfers`] when the user is there.
    ///
    /// # Errors
    ///
    /// [`Error::NotOffered`] with
    /// [`NotOffered::AuthenticationRequired`](crate::NotOffered::AuthenticationRequired):
    /// the bank gives the list only with a TAN or an approval; the dialog
    /// is as before. With another [`NotOffered`](crate::NotOffered): the
    /// bank does not offer the list, or not for this account.
    /// [`Error::Incomplete`]: what could be read is inside. Otherwise as
    /// [`Bank::scheduled_transfers`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Error, NotOffered};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// match bank.scheduled_transfers_without_tan(&credentials, &account) {
    ///     Ok(reply) => println!("{} scheduled", reply.value().len()),
    ///     Err(Error::NotOffered(NotOffered::AuthenticationRequired { .. })) => println!("only with the user there"),
    ///     Err(Error::NotOffered(_)) => println!("not at this bank or account"),
    ///     Err(error) => return Err(error.into()),
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn scheduled_transfers_without_tan(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Result<Reply<Vec<Listed<PendingTransfer>>>, Error> {
        let start = calls::scheduled_transfers(ScheduledTransfers::of(account).without_tan(), self.max_pages());
        plan::unattended(self.drive(credentials, start), SegmentId::from_static("HKCSB"))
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
        let start = calls::standing_orders(StandingOrders::of(account), self.max_pages());
        self.drive(credentials, start)
    }

    /// [`Bank::standing_orders`] for a list the user did not ask for: never
    /// a challenge, as [`Bank::scheduled_transfers_without_tan`].
    ///
    /// # Errors
    ///
    /// As [`Bank::scheduled_transfers_without_tan`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let standing = bank.standing_orders_without_tan(&credentials, &account)?.into_value();
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn standing_orders_without_tan(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Result<Reply<Vec<Listed<StandingOrder>>>, Error> {
        let start = calls::standing_orders(StandingOrders::of(account).without_tan(), self.max_pages());
        plan::unattended(self.drive(credentials, start), SegmentId::from_static("HKCDB"))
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

    /// The direct debits of `account` that its holder can return
    /// ("rückgabefähige Lastschriften", `HKDSB`), all pages, also those the
    /// bank announces before it books them: to return one with
    /// [`Bank::prepare_debit_return`]. A returned debit may stay in the list
    /// ([`ReturnableDebit::is_returned`]).
    ///
    /// `period` limits the booking dates where the bank allows it; how many
    /// days the list goes back is in
    /// [`Capabilities::debit_returns`](crate::Capabilities::debit_returns).
    /// [`Period::all`] is always possible.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`] (also
    /// for a period the bank does not allow), nothing sent;
    /// [`Error::Incomplete`]; the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Period, Step};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.returnable_debits(&credentials, &account, Period::all())? {
    ///     for debit in reply.value() {
    ///         println!("{} {} {:?}", debit.booked(), debit.amount(), debit.creditor_name());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn returnable_debits(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        period: Period,
    ) -> Stepped<Vec<ReturnableDebit>, ReturnableDebits> {
        let start = calls::returnable_debits(account, period, self.max_pages());
        self.drive(credentials, start)
    }
}

impl<T, S> Bank<T, S> {
    /// Prepares the return of a direct debit booked, or about to be booked,
    /// on the user's account ("Lastschriftwiderspruch", `HKDSW`): the amount
    /// comes back to the account.
    ///
    /// `debit` is one the bank listed ([`Bank::returnable_debits`]) or, where
    /// the bank identifies debits by their data
    /// ([`DebitReturns::order_data_required`](crate::DebitReturns::order_data_required)),
    /// one put together from a statement ([`ReturnableDebit::new`]). The
    /// `reason` is optional. The summary
    /// ([`OrderSummary::debit_return`](crate::OrderSummary::debit_return))
    /// shows the debit, the reason and the bank's price, if it names one;
    /// tell the user that the creditor usually pays a fee for a return.
    ///
    /// B2B debits cannot be returned, and the SEPA scheme ends the right to
    /// return a debit after a while. The parameter data name no such period:
    /// the bank refuses what is too late or cannot be returned
    /// ([`Error::Rejected`] of [`Bank::submit`], with its text).
    ///
    /// # Errors
    ///
    /// Nothing is sent: [`Error::Setup`], [`Error::OrdersUnsettled`];
    /// [`Error::NotOffered`] where the bank does not take back debits, or
    /// for a debit it lists as returned; [`Error::Field`] for an account
    /// without IBAN, and for a debit that lacks what the bank identifies it
    /// by: the creditor's name, IBAN or BIC, or the bank's id
    /// ([`Field::DebitId`](crate::Field::DebitId)); [`Error::Other`] for a
    /// text the order has no room for (purpose 140 characters, name 70,
    /// references 35), which is never cut.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockReturnableDebit, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Period, ReturnReason, Step};
    /// # let (own, creditor) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::PAYEE_IBAN));
    /// # let debit = MockReturnableDebit::new(own, "D-1", fixtures::date(1, 2), fixtures::euros(4_990), "Verein", creditor);
    /// # let mock = MockBank::new(Scenario::new().returnable_debit(debit));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.returnable_debits(&credentials, &account, Period::all())? {
    ///     let debit = &reply.value()[0];
    ///     let order = bank.prepare_debit_return(debit, Some(ReturnReason::Disputed), None)?;
    ///     let step = bank.submit(&credentials, order)?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_debit_return(
        &mut self,
        debit: &ReturnableDebit,
        reason: Option<ReturnReason>,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<ReturnDirectDebit>, Error> {
        orders::return_debit(&self.ready()?, debit, reason, reference)
    }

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
