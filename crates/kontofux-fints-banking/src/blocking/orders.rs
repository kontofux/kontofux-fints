//! Orders in two steps: `prepare_*` (no I/O, every check, the document
//! written) and [`Bank::submit`].

use kontofux_fints::blocking::{Store, Transport};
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

    /// Prepares a SEPA credit transfer from `account`, standard or instant.
    /// Nothing is sent. Show [`PreparedOrder::summary`] and
    /// [`PreparedOrder::conversions`], then [`Bank::submit`] it.
    ///
    /// # Errors
    ///
    /// Nothing is sent in any case: [`Error::Setup`] before
    /// synchronisation; [`Error::NotOffered`] where the bank or the user
    /// parameter data rule it out, or the bank accepts no schema this
    /// library writes; [`Error::OrdersUnsettled`] while the record is full;
    /// [`Error::Field`] naming the field (a name outside the DK set, a
    /// purpose character without a replacement, an amount not in euro, an
    /// account without IBAN); [`Error::Document`] for what the writer
    /// refuses.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Iban, Speed, Transfer};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let payee = Iban::parse("DE89 3704 0044 0532 0130 00")?;
    /// let transfer = Transfer::new("Jürgen Müller", payee, Amount::eur("12.50")?).purpose("Rechnung 42 – Café");
    /// let order = bank.prepare_transfer(&account, &transfer, Speed::Standard)?;
    /// for conversion in order.conversions() {
    ///     println!("{} is sent as {}", conversion.original(), conversion.sent());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_transfer(
        &mut self,
        account: &Account,
        transfer: &Transfer,
        speed: Speed,
    ) -> Result<PreparedOrder<CreditTransfer>, Error> {
        orders::transfer(&self.ready()?, account, transfer, speed)
    }

    /// Prepares a transfer from `account` to one of the accounts the bank
    /// keeps as recipients for it ("SEPA-Übertrag", `HKCUM`), usually the
    /// user's own accounts at the same bank. Many banks need no TAN for it:
    /// [`Capabilities::service`](crate::Capabilities::service) for
    /// [`Service::InternalTransfer`](crate::Service::InternalTransfer) says
    /// so, and whether the bank offers it at all.
    ///
    /// Take the payee from [`Bank::recipient_accounts`]
    /// ([`Transfer::to_recipient`]). [`Bank::submit`] sends the transfer
    /// only if the bank lists the payee's IBAN (and BIC, where the transfer
    /// has one) in the same dialog: it uses the list the application read in
    /// it, or fetches the list itself first. The transfer has no execution
    /// date and is no instant payment; the payee's name is converted to the
    /// DK set where the bank's is outside it, and the conversion listed.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_transfer`]; [`Error::NotOffered`] also where the
    /// bank does not list the recipients; [`Error::Field`] for `account`
    /// itself as payee.
    ///
    /// [`Bank::submit`] adds, nothing sent: [`Error::Field`] with
    /// [`FieldProblem::NotListed`](crate::FieldProblem::NotListed) for a
    /// payee the bank does not list
    /// ([`ListIncomplete`](crate::FieldProblem::ListIncomplete) where its list
    /// had entries that could not be read); [`Error::NotOffered`] with
    /// [`NotOffered::AuthenticationRequired`](crate::NotOffered::AuthenticationRequired)
    /// where the bank gives the list only with a TAN: call
    /// [`Bank::recipient_accounts`], answer its challenge and submit again
    /// (check for it before [`Error::remedy`], which says to contact the
    /// bank for everything that is not offered).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockRecipientAccount, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Step, Transfer};
    /// # let (own, savings) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::SECOND_IBAN));
    /// # let recipient = MockRecipientAccount::new(own, savings, fixtures::HOLDER);
    /// # let mock = MockBank::new(Scenario::new().recipient_account(recipient));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(recipients) = bank.recipient_accounts(&credentials, &account)? {
    ///     let savings = &recipients.value()[0];
    ///     let transfer = Transfer::to_recipient(savings, Amount::eur("200")?)?.purpose("Rücklage");
    ///     let order = bank.prepare_internal_transfer(&account, &transfer)?;
    ///     let step = bank.submit(&credentials, order)?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_internal_transfer(
        &mut self,
        account: &Account,
        transfer: &Transfer,
    ) -> Result<PreparedOrder<InternalTransfer>, Error> {
        orders::internal(&self.ready()?, account, transfer)
    }

    /// Prepares a credit transfer executed on `date` (`HKCSE`). The date
    /// must lie within the bank's lead days ([`Error::DateOutOfRange`]
    /// names them); FinTS has no scheduled instant payment.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_transfer`], and [`Error::DateOutOfRange`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Iban, Transfer};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let transfer = Transfer::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("80")?);
    /// let order = bank.prepare_scheduled_transfer(&account, &transfer, fixtures::date(2, 1))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_scheduled_transfer(
        &mut self,
        account: &Account,
        transfer: &Transfer,
        date: Date,
    ) -> Result<PreparedOrder<ScheduledTransfer>, Error> {
        orders::scheduled(&self.ready()?, account, transfer, date)
    }

    /// Prepares the change of a scheduled transfer the bank listed
    /// ([`Bank::scheduled_transfers`]) to `transfer` on `date`, in the
    /// schema it was listed in.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_scheduled_transfer`].
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Amount, Iban, Step, Transfer};
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.scheduled_transfers(&credentials, &account)? {
    ///     if let Some(pending) = reply.value().first() {
    ///         let later = Transfer::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("90")?);
    ///         let change = bank.prepare_change_scheduled(pending.order(), &later, fixtures::date(2, 2))?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_change_scheduled(
        &mut self,
        pending: &PendingTransfer,
        transfer: &Transfer,
        date: Date,
    ) -> Result<PreparedOrder<ModifyScheduledTransfer>, Error> {
        orders::change_scheduled(&self.ready()?, pending, transfer, date)
    }

    /// Prepares several transfers from `account` as one batch (`HKCCM`, or
    /// `HKIPM` instant). End-to-end ids must be unique in the batch; the
    /// bank's maximum number of transactions is checked.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_transfer`]; a field error names the transaction
    /// ([`FieldError::transaction`](crate::FieldError::transaction)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, BatchOptions, Iban, Transfer};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let rent = Transfer::new("Hausverwaltung", Iban::parse("DE02120300000000202051")?, Amount::eur("750")?);
    /// let power = Transfer::new("Stadtwerke", Iban::parse("DE89370400440532013000")?, Amount::eur("60")?);
    /// let order = bank.prepare_batch(&account, &[rent, power], BatchOptions::new())?;
    /// assert_eq!(order.summary().payments().len(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_batch(
        &mut self,
        account: &Account,
        transfers: &[Transfer],
        options: BatchOptions,
    ) -> Result<PreparedOrder<BatchTransfer>, Error> {
        orders::batch(&self.ready()?, account, transfers, &options)
    }

    /// Prepares a new standing order from `account` paying `transfer` as
    /// `schedule` says; its first execution within the bank's lead days, its
    /// rhythm and day among those the bank allows (`HICDES` [Messages
    /// C.10.2.3.1]).
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_scheduled_transfer`]; [`Error::NotOffered`] for a
    /// rhythm or day the bank does not allow.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Iban, Transfer, ops::StandingOrderSchedule};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let rent = Transfer::new("Hausverwaltung", Iban::parse("DE02120300000000202051")?, Amount::eur("750")?);
    /// let monthly = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1)?;
    /// let order = bank.prepare_standing_order(&account, &rent, monthly)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_standing_order(
        &mut self,
        account: &Account,
        transfer: &Transfer,
        schedule: StandingOrderSchedule,
    ) -> Result<PreparedOrder<CreateStandingOrder>, Error> {
        orders::standing_order(&self.ready()?, account, transfer, schedule)
    }

    /// Prepares the change of a standing order the bank listed
    /// ([`Bank::standing_orders`]): payment and schedule replaced, in the
    /// schema of the listed order, from the next execution
    /// ([`Effective::Now`]) or, where the bank allows dated changes, from an
    /// execution date ([`Effective::From`]). What the bank lets change is
    /// [`Capabilities::standing_order_changes`](crate::Capabilities::standing_order_changes);
    /// what it does not allow (a part of the schedule, a rhythm or day, a
    /// dated change) is refused here. [`Listed::to_transfer`](crate::Listed::to_transfer)
    /// gives the listed payment to start from.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_standing_order`]; [`Error::NotOffered`] for what
    /// the bank does not allow to change; [`Error::DateOutOfRange`] for a
    /// date outside the bank's lead days for changes.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Amount, Effective, Iban, Step, Transfer};
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.standing_orders(&credentials, &account)? {
    ///     if let Some(standing) = reply.value().first() {
    ///         let more = Transfer::new("Hausverwaltung", Iban::parse("DE02120300000000202051")?, Amount::eur("780")?);
    ///         let (standing, schedule) = (standing.order(), standing.order().schedule().clone());
    ///         let change = bank.prepare_change_standing_order(standing, &more, schedule, Effective::Now)?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_change_standing_order(
        &mut self,
        standing: &StandingOrder,
        transfer: &Transfer,
        schedule: StandingOrderSchedule,
        effective: Effective,
    ) -> Result<PreparedOrder<ModifyStandingOrder>, Error> {
        orders::change_standing_order(&self.ready()?, standing, transfer, schedule, effective)
    }

    /// Prepares one SEPA direct debit collected for `account` as
    /// `collection` says (`HKDSE`, `HKBSE` for B2B). The creditor
    /// identifier is checked with its check digits.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_transfer`]; a collection date before tomorrow is
    /// [`Error::DateOutOfRange`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, DebitCollection, DirectDebit, Iban};
    /// # let scenario = Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008()]);
    /// # let mock = MockBank::new(scenario);
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let collection = DebitCollection::new("DE98ZZZ09999999999", fixtures::date(1, 20));
    /// let fee = DirectDebit::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("48")?, "MANDAT-1", fixtures::date(1, 1))
    ///     .purpose("Beitrag 2026");
    /// let order = bank.prepare_debit(&account, &collection, &fee)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn prepare_debit(
        &mut self,
        account: &Account,
        collection: &DebitCollection,
        debit: &DirectDebit,
    ) -> Result<PreparedOrder<DebitOrder>, Error> {
        orders::debit(&self.ready()?, account, collection, debit)
    }

    /// Prepares several direct debits as one batch (`HKDME`, `HKBME` for
    /// B2B), with the sum where the bank requires one.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_debit`]; a field error names the transaction.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, DebitCollection, DirectDebit, Iban};
    /// # let scenario = Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008()]);
    /// # let mock = MockBank::new(scenario);
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let collection = DebitCollection::new("DE98ZZZ09999999999", fixtures::date(1, 20));
    /// let signed = fixtures::date(1, 1);
    /// let fees = [
    ///     DirectDebit::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("48")?, "M-1", signed),
    ///     DirectDebit::new("Max Mustermann", Iban::parse("DE89370400440532013000")?, Amount::eur("48")?, "M-2", signed),
    /// ];
    /// let order = bank.prepare_debits(&account, &collection, &fees)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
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
    /// Submits a prepared order exactly as prepared.
    ///
    /// The usual result is a challenge: a Verification of Payee to confirm
    /// (show the bank's notice, [`PayeeCheck::notice`](crate::PayeeCheck::notice)),
    /// then a TAN or an approval on another device; answer each with
    /// [`Bank::resume`]. The receipt carries the bank's order id and, for
    /// a transfer, its processing reference. The order is listed in
    /// [`Bank::accepted_orders`] until the application acknowledges it
    /// ([`Reply::intent`](crate::Reply::intent)).
    ///
    /// **If the call or a resume fails with [`Error::InDoubt`], do not
    /// submit again**: the order may have been executed.
    ///
    /// # Errors
    ///
    /// [`Error::Stale`] for an order prepared under other parameter data;
    /// [`Error::OrdersUnsettled`], [`Error::NotLoggedIn`], [`Error::Busy`]:
    /// nothing sent. [`Error::Rejected`]: not executed. [`Error::InDoubt`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Challenge, Iban, Speed, Step, Transfer};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let transfer = Transfer::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("12.50")?);
    /// let order = bank.prepare_transfer(&account, &transfer, Speed::Standard)?;
    /// let mut step = bank.submit(&credentials, order)?;
    /// let receipt = loop {
    ///     match step {
    ///         Step::Done(reply) => break reply,
    ///         Step::Challenge(Challenge::Tan(challenge)) => {
    ///             step = bank.resume(&credentials, challenge.answer(fixtures::tan()))?;
    ///         }
    ///         Step::Challenge(other) => step = bank.resume(&credentials, other.cancel())?,
    ///     }
    /// };
    /// if let Some(id) = receipt.intent() {
    ///     bank.acknowledge(id)?; // after the application stored the receipt
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn submit<O: Request<Value = OrderReceipt>>(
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
        self.drive(credentials, start)
    }
}
